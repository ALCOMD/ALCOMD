use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use rustix::fd::AsFd;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags, fstat, openat, statat};
use rustix::io::Errno;
use rustix::process::geteuid;

use super::{
    CORE_EXECUTABLE_NAME, core_installation_registration, invalid_registration, open_registration,
    read_runtime_directory, require_same_unix_registration, validate_core_executable,
    validate_installation_record_parent, write_unix_registration,
};
use crate::{DataConfig, PortableImage, PortableOrigin};

pub const LINUX_UPDATER_EXECUTABLE_NAME: &str = env!("ALCOMD_UPDATER_NAME");
pub const LINUX_GUI_EXECUTABLE_NAME: &str = env!("ALCOMD_GUI_NAME");

fn package_runtime() -> PathBuf {
    package_runtime_root().join(env!("CARGO_PKG_VERSION"))
}

fn package_runtime_root() -> PathBuf {
    Path::new("/usr/lib")
        .join(CORE_EXECUTABLE_NAME)
        .join("runtime")
}

fn runtime_version<'a>(runtime: &'a Path, parent: &Path) -> Option<&'a OsStr> {
    if runtime.parent() != Some(parent) {
        return None;
    }
    let name = runtime.file_name()?;
    let version = name.to_str()?.parse::<semver::Version>().ok()?;
    (version.major == 4 && version.build.is_empty()).then_some(name)
}

fn runtime_version_is_absent(directory: impl AsFd, version: &OsStr) -> io::Result<bool> {
    match statat(directory, version, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Ok(true),
        Ok(_) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn retired_deb_runtime_is_absent(runtime: &Path) -> io::Result<bool> {
    let parent = package_runtime_root();
    let Some(version) = runtime_version(runtime, &parent) else {
        return Ok(false);
    };
    match crate::unix::open_system_directory_chain(&parent) {
        Ok(directory) => {
            // A missing executable alone does not establish that dpkg removed the runtime.
            runtime_version_is_absent(&directory, version)
        }
        // dpkg may remove the whole parent. The checked traversal refuses links and unsafe
        // directories, so ENOENT means an entry below a trusted system directory is absent.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn require_system_executable(path: &Path) -> io::Result<()> {
    open_system_file(path, true).map(drop)
}

fn open_system_file(path: &Path, executable: bool) -> io::Result<File> {
    let parent = path.parent().ok_or_else(invalid_registration)?;
    let directory = crate::unix::open_system_directory_chain(parent)?;
    let file = openat(
        &directory,
        path.file_name().ok_or_else(invalid_registration)?,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let stat = fstat(&file).map_err(io::Error::from)?;
    if stat.st_uid != 0
        || stat.st_nlink != 1
        || stat.st_mode & 0o6022 != 0
        || executable && stat.st_mode & 0o001 == 0
        || FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "untrusted system installation file",
        ));
    }
    Ok(File::from(file))
}

/// Locates the current user's versioned AppImage runtime without creating it.
pub fn linux_portable_runtime(config: &DataConfig) -> io::Result<PathBuf> {
    Ok(portable_runtime_parent(config)?.join(env!("CARGO_PKG_VERSION")))
}

/// Resolves a signed transaction's canonical v4 runtime name in the portable data root.
pub fn linux_portable_runtime_for_version(
    config: &DataConfig,
    version: &str,
) -> io::Result<PathBuf> {
    let version = version
        .parse::<semver::Version>()
        .map_err(|_| invalid_registration())?;
    if version.major != 4 || !version.build.is_empty() {
        return Err(invalid_registration());
    }
    Ok(portable_runtime_parent(config)?.join(version.to_string()))
}

pub(super) fn is_portable_runtime_path(config: &DataConfig, runtime: &Path) -> io::Result<bool> {
    Ok(runtime.parent() == Some(portable_runtime_parent(config)?.as_path()))
}

/// Keeps per-account migration out of the system package manager's root process.
pub fn require_unprivileged_linux_installation() -> io::Result<()> {
    if geteuid().as_raw() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "run the migration under the account that owns the data",
        ));
    }
    Ok(())
}

fn portable_runtime_parent(config: &DataConfig) -> io::Result<PathBuf> {
    Ok(crate::unix::data_directory_path(config)?.join("runtime"))
}

/// Checks whether an existing runtime tree belongs to a current portable installation.
pub fn linux_portable_runtime_is_known(config: &DataConfig, entry: &Path) -> io::Result<bool> {
    let runtime = linux_portable_runtime(config)?;
    if runtime.parent() != Some(entry) {
        return Ok(false);
    }
    let directory = crate::unix::open_protected_directory_chain(entry)?;
    let stat = fstat(&directory).map_err(io::Error::from)?;
    if stat.st_uid != geteuid().as_raw() || stat.st_mode & 0o777 != 0o700 {
        return Err(invalid_registration());
    }
    validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    PortableOrigin::read(&runtime)?;
    Ok(true)
}

/// Resolves the versioned runtime of a protected Linux package or AppImage installation.
pub fn linux_installation_runtime(executable: &Path, config: &DataConfig) -> io::Result<PathBuf> {
    let runtime = executable.parent().ok_or_else(invalid_registration)?;
    if runtime == package_runtime() {
        require_system_executable(executable)?;
        require_system_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    } else if runtime == linux_portable_runtime(config)? {
        validate_core_executable(executable)?;
        validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
        PortableOrigin::read(runtime)?.revalidate()?;
    } else {
        return Err(invalid_registration());
    }
    Ok(runtime.to_path_buf())
}

/// Finds Core for a protected Linux package or initialized AppImage entry point.
pub fn linux_installation_core(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    let data = DataConfig::default();
    let package = package_runtime();
    let runtime = if is_deb_entry_point(entry_point, &package)
        || entry_point == package.join(CORE_EXECUTABLE_NAME)
    {
        require_system_executable(entry_point)?;
        package
    } else if let Ok(portable) = linux_portable_runtime(&data)
        && (entry_point == portable.join(LINUX_GUI_EXECUTABLE_NAME)
            || entry_point == portable.join(CORE_EXECUTABLE_NAME))
    {
        validate_core_executable(entry_point)?;
        portable
    } else {
        return Ok(None);
    };
    let core = runtime.join(CORE_EXECUTABLE_NAME);
    linux_installation_runtime(&core, &data)?;
    Ok(Some(core))
}

/// Finds the update worker for an initialized AppImage's installed GUI, excluding system packages.
pub fn linux_portable_update_updater(
    entry_point: &Path,
    config: &DataConfig,
) -> io::Result<Option<PathBuf>> {
    let runtime = linux_portable_runtime(config)?;
    if entry_point != runtime.join(LINUX_GUI_EXECUTABLE_NAME)
        || !check_linux_core_registration(config, &runtime)?
    {
        return Ok(None);
    }
    let origin = PortableOrigin::read(&runtime)?;
    origin.revalidate()?;
    validate_core_executable(entry_point)?;
    let updater = runtime.join(LINUX_UPDATER_EXECUTABLE_NAME);
    validate_core_executable(&updater)?;
    match PortableImage::open_for_update(origin.image_path()) {
        Ok(_) => Ok(Some(updater)),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_deb_entry_point(entry_point: &Path, runtime: &Path) -> bool {
    entry_point == Path::new("/usr/bin").join(env!("ALCOMD_CLI_NAME"))
        || entry_point == runtime.join(LINUX_GUI_EXECUTABLE_NAME)
}

/// Locates the system package's active Core without prior account initialization.
pub fn linux_deb_core_executable() -> io::Result<Option<PathBuf>> {
    let cli = Path::new("/usr/bin").join(env!("ALCOMD_CLI_NAME"));
    match require_system_executable(&cli) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let desktop =
        Path::new("/usr/share/applications").join(concat!(env!("ALCOMD_BUNDLE_ID"), ".desktop"));
    const MAX_DESKTOP_BYTES: u64 = 16 * 1024;
    let mut metadata = String::new();
    open_system_file(&desktop, false)?
        .take(MAX_DESKTOP_BYTES + 1)
        .read_to_string(&mut metadata)?;
    if metadata.len() as u64 > MAX_DESKTOP_BYTES {
        return Err(invalid_registration());
    }
    let gui = deb_desktop_executable(&metadata)?;
    let runtime = gui.parent().ok_or_else(invalid_registration)?;
    let core = runtime.join(CORE_EXECUTABLE_NAME);
    require_system_executable(&gui)?;
    require_system_executable(&core)?;
    Ok(Some(core))
}

fn deb_desktop_executable(metadata: &str) -> io::Result<PathBuf> {
    let mut commands = metadata
        .lines()
        .filter_map(|line| line.strip_prefix("Exec="));
    let executable = commands
        .next()
        .and_then(|command| command.strip_suffix(" %u"))
        .ok_or_else(invalid_registration)?;
    let gui = Path::new(executable);
    let parent = package_runtime_root();
    let version = gui
        .parent()
        .and_then(|runtime| runtime_version(runtime, &parent))
        .ok_or_else(invalid_registration)?;
    let expected = parent.join(version).join(LINUX_GUI_EXECUTABLE_NAME);
    if expected.as_os_str() != executable || commands.next().is_some() {
        return Err(invalid_registration());
    }
    Ok(expected)
}

/// Finds the current verified DEB after the previously registered installation retired.
pub fn linux_deb_replacement_core(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let registered = read_runtime_directory(&file)?;
    if !retired_deb_runtime_is_absent(&registered)?
        && !retired_portable_image_is_absent(config, &registered)?
    {
        return Ok(None);
    }
    validate_installation_record_parent(&registration)?;
    linux_deb_core_executable()
}

enum RegistrationState {
    Missing,
    Current,
    Retired { file: File, runtime: PathBuf },
}

fn inspect_registration(config: &DataConfig, runtime: &Path) -> io::Result<RegistrationState> {
    let registration = core_installation_registration(config)?;
    match open_registration(&registration) {
        Ok(file) => {
            let registered = read_runtime_directory(&file)?;
            if registered == runtime {
                validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
                return Ok(RegistrationState::Current);
            }
            if can_replace_retired_runtime(config, runtime, &registered)? {
                validate_installation_record_parent(&registration)?;
                return Ok(RegistrationState::Retired {
                    file,
                    runtime: registered,
                });
            }
            Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Core registration belongs to another installed runtime",
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            require_deb_retired_for_portable(config, runtime)?;
            Ok(RegistrationState::Missing)
        }
        Err(error) => Err(error),
    }
}

fn retired_portable_image_is_absent(config: &DataConfig, runtime: &Path) -> io::Result<bool> {
    if runtime_version(runtime, &portable_runtime_parent(config)?).is_none() {
        return Ok(false);
    }
    validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    PortableOrigin::read(runtime)?.owned_image_is_absent()
}

fn can_replace_retired_runtime(
    config: &DataConfig,
    target: &Path,
    prior: &Path,
) -> io::Result<bool> {
    if retired_deb_runtime_is_absent(prior)? {
        require_deb_retired_for_portable(config, target)?;
        return Ok(true);
    }
    if target == package_runtime() {
        return retired_portable_image_is_absent(config, prior);
    }
    Ok(false)
}

fn require_deb_retired_for_portable(config: &DataConfig, runtime: &Path) -> io::Result<()> {
    if is_portable_runtime_path(config, runtime)? && linux_deb_core_executable()?.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "remove the installed DEB using your package manager before starting AppImage",
        ));
    }
    Ok(())
}

/// Checks whether this runtime already owns the registration before Core initializes.
pub fn check_linux_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<bool> {
    Ok(matches!(
        inspect_registration(config, runtime)?,
        RegistrationState::Current
    ))
}

/// Reads the portable registration for an explicitly launched AppImage. The previous
/// image can already have been replaced, so only its retained runtime is located here.
pub fn registered_linux_portable_runtime(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let runtime = read_runtime_directory(&file)?;
    if !is_portable_runtime_path(config, &runtime)? {
        return Ok(None);
    }
    runtime_version(&runtime, &portable_runtime_parent(config)?)
        .ok_or_else(invalid_registration)?;
    validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    Ok(Some(runtime))
}

/// Publishes the checked runtime after Core initializes under its instance lock.
pub fn publish_linux_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<()> {
    linux_installation_runtime(&runtime.join(CORE_EXECUTABLE_NAME), config)?;
    let state = inspect_registration(config, runtime)?;
    if matches!(state, RegistrationState::Current) {
        return Ok(());
    }
    let previous = match state {
        RegistrationState::Retired { file, runtime } => Some((file, runtime)),
        _ => None,
    };
    publish_registration(config, runtime, previous)
}

fn portable_update_registration(
    config: &DataConfig,
    previous: &Path,
    selected: &Path,
) -> io::Result<(File, PathBuf)> {
    let parent = portable_runtime_parent(config)?;
    let version_at = |runtime: &Path| -> io::Result<semver::Version> {
        let name = runtime_version(runtime, &parent).ok_or_else(invalid_registration)?;
        let name = name.to_str().ok_or_else(invalid_registration)?;
        name.parse().map_err(|_| invalid_registration())
    };
    if !version_at(selected)?
        .cmp_precedence(&version_at(previous)?)
        .is_gt()
    {
        return Err(invalid_registration());
    }
    let registration = core_installation_registration(config)?;
    validate_installation_record_parent(&registration)?;
    let file = open_registration(&registration)?;
    let runtime = read_runtime_directory(&file)?;
    if runtime != previous && runtime != selected {
        return Err(invalid_registration());
    }
    validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    Ok((file, runtime))
}

/// Ensures an interrupted update can only operate on its exact portable registration.
pub fn check_linux_portable_update_registration(
    config: &DataConfig,
    previous: &Path,
    selected: &Path,
) -> io::Result<bool> {
    portable_update_registration(config, previous, selected).map(|(_, runtime)| runtime == selected)
}

/// Activates a fully verified portable runtime while Updater holds the Core instance lock.
pub fn publish_linux_portable_update_registration(
    config: &DataConfig,
    previous: &Path,
    selected: &Path,
) -> io::Result<()> {
    let (file, runtime) = portable_update_registration(config, previous, selected)?;
    let old_origin = PortableOrigin::read(previous)?;
    let new_origin = PortableOrigin::read(selected)?;
    if old_origin.image_path() != new_origin.image_path() {
        return Err(invalid_registration());
    }
    new_origin.revalidate()?;
    validate_core_executable(&selected.join(CORE_EXECUTABLE_NAME))?;
    if runtime == selected {
        return Ok(());
    }
    publish_registration(config, selected, Some((file, runtime)))
}

fn publish_registration(
    config: &DataConfig,
    runtime: &Path,
    previous: Option<(File, PathBuf)>,
) -> io::Result<()> {
    let registration = core_installation_registration(config)?;
    write_unix_registration(config, runtime, |directory, name| {
        if let Some((previous, previous_runtime)) = previous {
            if (runtime == package_runtime()
                || runtime_version(&previous_runtime, &package_runtime_root()).is_some())
                && !can_replace_retired_runtime(config, runtime, &previous_runtime)?
            {
                return Err(invalid_registration());
            }
            require_same_unix_registration(
                &registration,
                directory,
                name,
                &previous,
                &previous_runtime,
            )?;
            Ok(RenameFlags::empty())
        } else {
            require_deb_retired_for_portable(config, runtime)?;
            Ok(RenameFlags::NOREPLACE)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn recognizes_only_siblings_named_for_a_canonical_v4_release() {
        let parent = package_runtime_root();
        for name in ["4.0.0-alpha.0", "4.0.0-alpha.1", "4.10.1"] {
            assert_eq!(
                runtime_version(&parent.join(name), &parent),
                Some(OsStr::new(name))
            );
        }
        for name in ["local", "04.0.0", "3.4.0", "4.0.0+local", "4.0.1/elsewhere"] {
            assert_eq!(runtime_version(&parent.join(name), &parent), None);
        }
        assert_eq!(
            runtime_version(Path::new("/home/app/runtime/4.0.0-alpha.1"), &parent),
            None
        );
    }

    #[test]
    fn system_desktop_entry_selects_only_the_packaged_runtime() -> io::Result<()> {
        let runtime = package_runtime_root().join("4.18.2");
        let gui = runtime.join(LINUX_GUI_EXECUTABLE_NAME);
        let entry = format!(
            "[Desktop Entry]\nType=Application\nExec={} %u\n",
            gui.display()
        );
        assert_eq!(deb_desktop_executable(&entry)?, gui);
        for command in [
            format!("Exec={} --extra %u\n", gui.display()),
            format!("Exec={} %u\nExec=/tmp/alcomd-gui %u\n", gui.display()),
            format!(
                "Exec={}/../4.18.2/{} %u\n",
                runtime.display(),
                LINUX_GUI_EXECUTABLE_NAME
            ),
            format!("Exec=/tmp/4.18.2/{LINUX_GUI_EXECUTABLE_NAME} %u\n"),
            format!("Exec={}/unrelated %u\n", runtime.display()),
        ] {
            assert!(deb_desktop_executable(&command).is_err());
        }
        Ok(())
    }

    #[test]
    fn only_a_missing_directory_entry_can_be_retired() {
        let root =
            std::env::temp_dir().join(format!("alcomd-deb-retirement-{}", std::process::id()));
        fs::create_dir(&root).expect("private test tree");
        let directory = File::open(&root).expect("fixture directory");
        let version = OsStr::new("4.0.0-alpha.1");
        assert!(runtime_version_is_absent(&directory, version).expect("missing"));
        fs::create_dir(root.join(version)).expect("remaining runtime directory");
        let directory_was_absent =
            runtime_version_is_absent(&directory, version).expect("directory");
        fs::remove_dir(root.join(version)).expect("clear fixture directory");
        symlink("missing-target", root.join(version)).expect("dangling runtime link");
        let link_was_absent =
            runtime_version_is_absent(&directory, version).expect("no-follow stat");
        fs::remove_file(root.join(version)).expect("remove fixture link");
        fs::remove_dir(root).expect("remove fixture tree");
        assert!(!directory_was_absent);
        assert!(!link_was_absent);
    }
}
