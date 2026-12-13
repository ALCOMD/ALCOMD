//! Local maintenance only. Clients cannot supply deletion paths.
#[cfg(unix)]
use crate::unix::cleanup_guard;
#[cfg(windows)]
use crate::windows::cleanup_guard;
use crate::{BindError, DaemonInstance, DataConfig, IpcConfig, resolve_plain_storage_directory};
use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const BUNDLE: &str = env!("ALCOMD_BUNDLE_ID");

pub fn requested() -> bool {
    matches!(cleanup_guard(), Err(BindError::AlreadyRunning))
}

struct Profile {
    core: PathBuf,
    gui: Vec<PathBuf>,
}

#[cfg(windows)]
pub(crate) fn windows_profile(
    local: PathBuf,
    roaming: PathBuf,
) -> io::Result<(PathBuf, Vec<PathBuf>)> {
    if !local.is_absolute() || !roaming.is_absolute() {
        return Err(io::Error::other("Invalid account folders"));
    }
    Ok((
        local.join(env!("ALCOMD_PRODUCT_DIRECTORY")).join("data"),
        vec![roaming.join(BUNDLE), local.join(BUNDLE)],
    ))
}

#[cfg(target_os = "linux")]
fn xdg(key: &str, default: &str) -> io::Result<PathBuf> {
    match std::env::var_os(key).map(PathBuf::from) {
        Some(path) if path.is_absolute() => Ok(path),
        _ => Ok(crate::unix::home_directory()?.join(default)),
    }
}

impl Profile {
    fn current(data: &DataConfig) -> io::Result<Self> {
        let db = crate::state_database_location(data)?;
        let core = db
            .parent()
            .ok_or_else(|| io::Error::other("Invalid data root"))?
            .to_owned();
        #[cfg(windows)]
        let gui = windows_profile(
            crate::windows::local_app_data_directory()?,
            crate::windows::gui_config_base()?,
        )?
        .1;
        #[cfg(target_os = "linux")]
        let gui = vec![
            xdg("XDG_CONFIG_HOME", ".config")?.join(BUNDLE),
            xdg("XDG_DATA_HOME", ".local/share")?.join(BUNDLE),
            xdg("XDG_CACHE_HOME", ".cache")?.join(BUNDLE),
        ];
        #[cfg(target_os = "macos")]
        let gui = {
            let library = crate::unix::home_directory()?.join("Library");
            ["Application Support", "Caches", "WebKit", "HTTPStorages"]
                .into_iter()
                .map(|folder| library.join(folder).join(BUNDLE))
                .collect()
        };
        Ok(Self { core, gui })
    }

    fn roots(&self) -> impl Iterator<Item = &Path> {
        self.gui.iter().chain([&self.core]).map(PathBuf::as_path)
    }

    fn check_location(&self, selected: &Path) -> io::Result<()> {
        let selected = resolve_existing_prefix(selected)?;
        for root in self.roots() {
            let reserved = resolve_existing_prefix(root)?;
            if reserved.starts_with(&selected) || selected.starts_with(&reserved) {
                return Err(conflict());
            }
        }
        Ok(())
    }

    fn preflight(&self) -> io::Result<()> {
        for root in self.roots() {
            if exists(root)? {
                resolve_plain_storage_directory(root)?;
                #[cfg(unix)]
                verify_filesystem(root)?;
            }
        }
        // BackupEngine can use this directory when there is no configured provider.
        let backups = self.core.join("backups");
        if exists(&backups)? {
            resolve_plain_storage_directory(&backups)?;
            if fs::read_dir(&backups)?.next().transpose()?.is_some() {
                return Err(conflict());
            }
        }
        let config = self.core.join("config");
        if exists(&config)? {
            resolve_plain_storage_directory(&config)?;
            for file in ["settings.toml", "settings.toml.bak", "settings.toml.new"] {
                let path = config.join(file);
                if !exists(&path)? {
                    continue;
                }
                let (file, _) = crate::open_plain_file(&path)?;
                let mut text = String::new();
                file.take(1024 * 1024 + 1).read_to_string(&mut text)?;
                if text.len() > 1024 * 1024 {
                    return Err(conflict());
                }
                let settings = toml::from_str::<Settings>(&text).map_err(|_| conflict())?;
                for path in [
                    settings.paths.project_directory,
                    settings.paths.backup_directory,
                ]
                .into_iter()
                .flatten()
                {
                    self.check_location(&path)?;
                }
            }
        }
        Ok(())
    }

    fn clear(&self, release: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.preflight()?;
        release()?;
        // Close browser handles before deleting GUI data. Keep Core state until
        // all GUI directories have been retired, so a busy browser is retryable.
        for root in self.roots() {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                if !exists(root)? {
                    break;
                }
                resolve_plain_storage_directory(root)?;
                match fs::remove_dir_all(root) {
                    Ok(()) => break,
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::PermissionDenied | io::ErrorKind::DirectoryNotEmpty
                        ) && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(150))
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }
}

#[derive(serde::Deserialize)]
struct Settings {
    #[serde(default)]
    paths: Paths,
}
#[derive(Default, serde::Deserialize)]
struct Paths {
    project_directory: Option<PathBuf>,
    backup_directory: Option<PathBuf>,
}

// A mounted filesystem is not part of the profile even when it appears
// under one of its directories. Never traverse symbolic links during this check.
#[cfg(unix)]
fn verify_filesystem(root: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let device = fs::symlink_metadata(root)?.dev();
    if let Some(parent) = root.parent()
        && fs::symlink_metadata(parent)?.dev() != device
    {
        return Err(conflict());
    }
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if entry.metadata()?.dev() != device {
                    return Err(conflict());
                }
                pending.push(entry.path());
            }
        }
    }
    Ok(())
}

fn conflict() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Cannot verify separation of application data, projects and backups",
    )
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn resolve_existing_prefix(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute()
        || path.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(conflict());
    }
    for ancestor in path.ancestors() {
        if exists(ancestor)? {
            let base = fs::canonicalize(ancestor)?;
            let rest = path.strip_prefix(ancestor).map_err(|_| conflict())?;
            return Ok(if rest.as_os_str().is_empty() {
                base
            } else {
                base.join(rest)
            });
        }
    }
    Err(conflict())
}

pub fn validate_storage_location(selected: &Path, data: &DataConfig) -> io::Result<()> {
    Profile::current(data)?.check_location(selected)
}

pub fn clear_current_user() -> io::Result<()> {
    clear_after_disconnect(|| Ok(()))
}

pub fn clear_after_disconnect(release: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let _request = cleanup_guard().map_err(bind_error)?;
    let _exclusive = wait_for_core(|| DaemonInstance::acquire(&IpcConfig::default()))?;
    Profile::current(&DataConfig::default())?.clear(release)
}

pub(crate) fn wait_for_core<T>(acquire: impl Fn() -> Result<T, BindError>) -> io::Result<T> {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match acquire() {
            Ok(guard) => return Ok(guard),
            Err(BindError::AlreadyRunning) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(bind_error(e)),
        }
    }
}

#[cfg(windows)]
pub(crate) fn clear_windows_folders(local: PathBuf, roaming: PathBuf) -> io::Result<()> {
    let (core, gui) = windows_profile(local, roaming)?;
    Profile { core, gui }.clear(|| Ok(()))
}

pub(crate) fn bind_error(error: BindError) -> io::Error {
    match error {
        BindError::AlreadyRunning => io::Error::new(
            io::ErrorKind::WouldBlock,
            "Close other clients and wait for tasks to finish",
        ),
        BindError::Io(error) => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_removal_is_scoped_and_repeatable() -> io::Result<()> {
        let temp = std::env::temp_dir().join(format!(
            "cleanup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir(&temp)?;
        #[cfg(unix)]
        let temp = temp.canonicalize()?;
        let root = temp.join("data");
        let config = temp.join("gui");
        let browser = temp.join("webview");
        let profile = Profile {
            core: root.clone(),
            gui: vec![config.clone(), browser.clone()],
        };
        let data = DataConfig::isolated(root.clone());
        let sibling = temp.join("data-other");
        let targets = [
            "state.db",
            "state.db-wal",
            "package-cache/sha256/00/renamed",
            "extensions/packages/orphan/program",
            "extensions/data/disabled/sub/private",
            "extensions/staging/content",
            "extensions/backups/b",
            "extensions/source-cache/renamed",
            "templates/user",
            "templates/imported/renamed",
            "unity-migration-recovery/unity-migration/task/backup/original",
            "user-package-staging/part",
            "unknown",
            "client-catalog-v1.json",
            "core-installation-v1",
            "extensions/custom/file",
            "package-cache/sha256/00/0000000000000000000000000000000000000000000000000000000000000000.zip",
            "extensions/data/second/cache/nested/私有数据.bin",
            "extensions/packages/second/resources/nested/asset",
            "package-cache/sha256/00/old.manifest.json",
            "package-cache/incoming/arbitrary",
        ];
        for file in targets {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("parent"))?;
            fs::write(path, b"modified")?;
        }
        for dir in [&sibling, &config, &browser] {
            fs::create_dir_all(dir)?;
            fs::write(dir.join("unknown"), b"fixture")?;
        }
        fs::write(config.join("onboarding.json"), b"fixture")?;
        fs::write(browser.join("History"), b"fixture")?;
        fs::create_dir_all(browser.join("Default/Cache/Cache_Data"))?;
        fs::write(
            browser.join("Default/Cache/Cache_Data/notes.txt"),
            b"fixture",
        )?;
        for selected in [&temp, &root, &root.join("templates")] {
            assert_eq!(
                validate_storage_location(selected, &data)
                    .expect_err("overlap")
                    .kind(),
                io::ErrorKind::InvalidInput
            );
        }
        validate_storage_location(&sibling, &data)?;
        let protected = [
            "projects/a",
            "exports/user.alcomdtemplate",
            "backups/project.zip",
        ];
        for name in protected {
            let path = temp.join(name);
            fs::create_dir_all(path.parent().expect("parent"))?;
            fs::write(path, b"keep")?;
        }
        let settings = root.join("config/settings.toml");
        fs::create_dir_all(root.join("config"))?;
        for (key, dir) in [("project_directory", &root), ("backup_directory", &config)] {
            fs::write(&settings, format!("[paths]\n{key} = '{}'\n", dir.display()))?;
            assert!(profile.clear(|| panic!("blocked before release")).is_err());
            assert!(config.join("unknown").exists() && root.join("state.db").exists());
        }
        fs::write(
            &settings,
            format!(
                "[paths]\nbackup_directory = '{}'\n",
                temp.join("backups").display()
            ),
        )?;
        fs::create_dir(root.join("backups"))?;
        fs::write(root.join("backups/protected.zip"), b"save")?;
        assert!(profile.clear(|| Ok(())).is_err());
        fs::remove_file(root.join("backups/protected.zip"))?;
        #[cfg(unix)]
        {
            let alias = temp.join("alias");
            std::os::unix::fs::symlink(root.join("templates"), &alias)?;
            assert!(profile.check_location(&alias).is_err());
            std::os::unix::fs::symlink(&sibling, root.join("extensions/data/link"))?;
        }
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd.exe")
                .current_dir(&temp)
                .args([
                    "/d",
                    "/c",
                    "mklink",
                    "/J",
                    r"data\extensions\data\link",
                    "data-other",
                ])
                .status()?;
            assert!(status.success());
        }
        assert!(profile.clear(|| Err(io::Error::other("busy"))).is_err());
        assert!(root.join("state.db").exists());
        for _ in 0..2 {
            profile.clear(|| Ok(()))?;
            assert!(!root.exists() && !config.exists() && !browser.exists());
            for name in protected {
                assert_eq!(fs::read(temp.join(name))?, b"keep");
            }
            assert_eq!(fs::read(sibling.join("unknown"))?, b"fixture");
        }
        fs::remove_dir_all(temp)
    }
}
