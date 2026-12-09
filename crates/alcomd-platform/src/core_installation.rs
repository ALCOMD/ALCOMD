//! Read-only location of the Core from its per-user installation registration.

use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use crate::DataConfig;

const REGISTRATION_FILE: &str = "core-installation-v1";
const MAX_RUNTIME_PATH_BYTES: usize = 4096;

/// Filename of the signed manifest for a complete installed product runtime.
pub const PRODUCT_PAYLOAD_MANIFEST_NAME: &str = "product-payload.json";
/// Ephemeral request held by the Inno uninstaller while awaiting Core shutdown.
pub const WINDOWS_INNO_UNINSTALL_REQUEST: &str = "uninstall-request-v1";
/// Required app-local runtime DLL on Windows.
pub const WINDOWS_CRT_FILE: &str = "vcruntime140.dll";
/// App-local DLL names permitted by the Windows product layout.
pub const WINDOWS_PRODUCT_SIDECARS: &[&str] =
    &[WINDOWS_CRT_FILE, "vcruntime140_1.dll", "WebView2Loader.dll"];

/// Native clients shipped by the complete product runtime, without executable suffixes.
pub const PRODUCT_CLIENT_NAMES: [&str; 3] = [
    env!("ALCOMD_GUI_NAME"),
    env!("ALCOMD_CLI_NAME"),
    PRODUCT_MCP_CLIENT_NAME,
];
pub const PRODUCT_MCP_CLIENT_NAME: &str = env!("ALCOMD_MCP_NAME");

/// Basename of the Core executable from the product manifest.
#[cfg(unix)]
pub const CORE_EXECUTABLE_NAME: &str = env!("ALCOMD_DAEMON_NAME");
/// Basename of the Core executable from the product manifest.
#[cfg(windows)]
pub const CORE_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_DAEMON_NAME"), ".exe");

/// Locates the registration beside the per-user state database without creating a directory.
pub fn core_installation_registration(config: &DataConfig) -> io::Result<PathBuf> {
    #[cfg(unix)]
    use crate::unix::data_directory_path;
    #[cfg(windows)]
    use crate::windows::data_directory_path;

    let directory = data_directory_path(config)?;
    if !directory.is_absolute()
        || directory.file_name().is_none()
        || directory
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(invalid_registration());
    }
    Ok(directory.join(REGISTRATION_FILE))
}

/// Returns the installed Core path after checking the registration and executable.
///
/// An absent registration returns `None`. A registration pointing to a missing
/// or unsafe executable fails instead of falling back to another executable.
pub fn registered_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(windows)]
    let runtime = match registration::read_windows_core_registration(&file)? {
        registration::WindowsRegistration::Runtime(runtime) => runtime,
        registration::WindowsRegistration::Store => {
            let runtime = crate::windows_store_installation::registered_store_runtime()?
                .ok_or_else(invalid_registration)?;
            let executable = runtime.join(CORE_EXECUTABLE_NAME);
            crate::open_plain_file(&executable)?;
            return Ok(Some(executable));
        }
    };
    #[cfg(not(windows))]
    let runtime = read_runtime_directory(&file)?;
    #[cfg(unix)]
    let runtime = crate::unix::validate_absolute_runtime_path(&runtime)?;
    #[cfg(target_os = "linux")]
    if linux_registration::is_portable_runtime_path(config, &runtime)? {
        crate::PortableOrigin::read(&runtime)?.revalidate()?;
    }
    let candidate = runtime.join(CORE_EXECUTABLE_NAME);
    #[cfg(target_os = "macos")]
    let candidate = macos_registration::resolve_registered_executable(&candidate)?;
    #[cfg(not(target_os = "macos"))]
    validate_core_executable(&candidate).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            invalid_registration()
        } else {
            error
        }
    })?;
    #[cfg(windows)]
    registration::check_registered_runtime_is_active(&runtime)?;
    Ok(Some(candidate))
}

fn read_runtime_directory(file: &std::fs::File) -> io::Result<PathBuf> {
    let mut data = Vec::new();
    file.take((MAX_RUNTIME_PATH_BYTES + 2) as u64)
        .read_to_end(&mut data)?;
    parse_runtime_directory(&data)
}

#[cfg(windows)]
#[path = "windows_installation_registration.rs"]
mod registration;
#[cfg(windows)]
pub(crate) use registration::require_installation_not_in_maintenance;
#[cfg(windows)]
pub use registration::{
    WINDOWS_ACTIVE_RUNTIME_RECORD, WINDOWS_CLI_EXECUTABLE_NAME, WINDOWS_GUI_EXECUTABLE_NAME,
    WINDOWS_INSTALLATION_ROOT_RECORD, WINDOWS_SCOPE_TRANSITION_RECORD,
    WINDOWS_UPDATE_INTENT_RECORD, WINDOWS_UPDATER_EXECUTABLE_NAME, WindowsInnoUninstallWatch,
    WindowsInstallationUpdate, WindowsScopeRegistrationTransfer, WindowsScopeTransitionSource,
    check_empty_windows_installation_directory, check_windows_core_registration,
    create_windows_machine_installation_directory, create_windows_machine_installation_record,
    hold_windows_installation, open_windows_machine_installation_record,
    publish_windows_core_registration, release_windows_installation_root,
    remove_windows_core_registration, reserve_windows_installation_root,
    validate_windows_installation_root, validate_windows_machine_installation_record_parent,
    wait_for_windows_inno_shutdown, windows_current_user_installation_root,
    windows_inno_core_executable, windows_inno_uninstall_watch, windows_installation_core,
    windows_installation_directory_has_files, windows_installation_runtime,
    windows_installation_updater, windows_installed_executables_in_use,
    windows_machine_installation_root, windows_machine_runtime_updater,
    windows_manage_installed_executables, windows_managed_installation,
    windows_msi_core_executable, windows_retired_machine_installation_core,
    windows_store_core_is_registered,
};
#[cfg(windows)]
pub use registration::{
    WINDOWS_SCOPE_DESTINATION_COMMIT_RECORD, WINDOWS_SCOPE_DESTINATION_RECORD,
    WindowsScopeTransitionDestination,
};

#[cfg(target_os = "linux")]
#[path = "linux_installation_registration.rs"]
mod linux_registration;
#[cfg(target_os = "linux")]
pub use linux_registration::{
    LINUX_GUI_EXECUTABLE_NAME, LINUX_UPDATER_EXECUTABLE_NAME, check_linux_core_registration,
    check_linux_portable_update_registration, linux_deb_core_executable,
    linux_deb_replacement_core, linux_installation_core, linux_installation_runtime,
    linux_portable_runtime, linux_portable_runtime_for_version, linux_portable_runtime_is_known,
    linux_portable_update_updater, publish_linux_core_registration,
    publish_linux_portable_update_registration, registered_linux_portable_runtime,
    require_unprivileged_linux_installation,
};

#[cfg(target_os = "macos")]
#[path = "macos_installation_registration.rs"]
mod macos_registration;
#[cfg(target_os = "macos")]
pub use macos_registration::{
    MACOS_GUI_EXECUTABLE_NAME, check_macos_core_registration, macos_external_core_executable,
    macos_installation_core, macos_installation_runtime, publish_macos_core_registration,
};

fn parse_runtime_directory(data: &[u8]) -> io::Result<PathBuf> {
    let line = data
        .strip_suffix(b"\n")
        .filter(|line| !line.is_empty() && line.len() <= MAX_RUNTIME_PATH_BYTES)
        .and_then(|line| std::str::from_utf8(line).ok())
        .ok_or_else(invalid_registration)?;
    let path = Path::new(line);
    if line.chars().any(char::is_control)
        || !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
        || path.components().collect::<PathBuf>().as_os_str() != path.as_os_str()
    {
        return Err(invalid_registration());
    }
    Ok(path.to_path_buf())
}

fn invalid_registration() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid Core installation registration",
    )
}

/// Checks that an installation record's parent can't be modified by other accounts.
pub fn validate_installation_record_parent(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return crate::windows::core_installation::validate_registration_parent(path);
    #[cfg(unix)]
    {
        use rustix::fs::fstat;
        use rustix::process::geteuid;
        let parent = path.parent().ok_or_else(invalid_registration)?;
        let parent = crate::unix::validate_absolute_runtime_path(parent)?;
        let directory = crate::unix::open_protected_directory_chain(&parent)?;
        let stat = fstat(&directory).map_err(io::Error::from)?;
        if stat.st_uid != geteuid().as_raw() || stat.st_mode & 0o077 != 0 {
            return Err(invalid_registration());
        }
        Ok(())
    }
}

/// Opens an existing protected local record without following a link.
pub fn open_owned_installation_record(path: &Path) -> io::Result<std::fs::File> {
    validate_installation_record_parent(path)?;
    open_registration(path)
}

#[cfg(windows)]
pub(crate) use crate::windows::core_installation::{open_registration, validate_core_executable};

#[cfg(unix)]
pub(crate) fn open_registration(path: &Path) -> io::Result<std::fs::File> {
    open_protected_file(path, false, false).map(std::fs::File::from)
}

#[cfg(unix)]
pub(crate) fn validate_core_executable(path: &Path) -> io::Result<()> {
    open_protected_file(path, true, true).map(drop)
}

#[cfg(unix)]
pub(crate) fn open_protected_file(
    path: &Path,
    executable: bool,
    root_owner_allowed: bool,
) -> io::Result<rustix::fd::OwnedFd> {
    open_file_with_protected_parent(
        path,
        executable,
        root_owner_allowed,
        crate::unix::open_protected_directory_chain,
    )
}

#[cfg(unix)]
fn open_file_with_protected_parent(
    path: &Path,
    executable: bool,
    root_owner_allowed: bool,
    open_parent: impl FnOnce(&Path) -> io::Result<rustix::fd::OwnedFd>,
) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{FileType, Mode, OFlags, fstat, openat};
    use rustix::process::geteuid;

    let directory = path.parent().ok_or_else(invalid_registration)?;
    let directory = crate::unix::validate_absolute_runtime_path(directory)?;
    let directory = open_parent(&directory)?;
    if fstat(&directory).map_err(io::Error::from)?.st_mode & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "untrusted Core installation directory",
        ));
    }
    let name = path.file_name().ok_or_else(invalid_registration)?;
    let file = openat(
        &directory,
        name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let stat = fstat(&file).map_err(io::Error::from)?;
    let uid = geteuid().as_raw();
    let owner_allowed = stat.st_uid == uid || root_owner_allowed && stat.st_uid == 0;
    let executable_mode = if stat.st_uid == uid { 0o100 } else { 0o001 };
    if !owner_allowed
        || FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_nlink != 1
        || stat.st_mode & 0o022 != 0
        || executable && (stat.st_mode & executable_mode == 0 || stat.st_mode & 0o6000 != 0)
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "untrusted Core installation file",
        ));
    }
    Ok(file)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_unix_registration(
    config: &DataConfig,
    runtime: &Path,
    rename_flags: impl FnOnce(
        &rustix::fd::OwnedFd,
        &std::ffi::OsStr,
    ) -> io::Result<rustix::fs::RenameFlags>,
) -> io::Result<()> {
    use std::fs::File;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rustix::fs::{AtFlags, Mode, OFlags, fstat, fsync, openat, renameat_with, unlinkat};
    use rustix::process::geteuid;

    let registration = core_installation_registration(config)?;
    let parent = registration.parent().ok_or_else(invalid_registration)?;
    let name = registration.file_name().ok_or_else(invalid_registration)?;
    let directory = crate::unix::open_protected_directory_chain(parent)?;
    let stat = fstat(&directory).map_err(io::Error::from)?;
    if stat.st_uid != geteuid().as_raw() || stat.st_mode & 0o777 != 0o700 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Core registration directory is not private",
        ));
    }
    let line = format!("{}\n", runtime.to_str().ok_or_else(invalid_registration)?);
    parse_runtime_directory(line.as_bytes())?;
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = format!(
        ".core-installation-{}-{stamp}-{}",
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
    );
    let mut file = File::from(
        openat(
            &directory,
            temporary.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(io::Error::from)?,
    );
    let result = (|| {
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        let flags = rename_flags(&directory, name)?;
        renameat_with(&directory, temporary.as_str(), &directory, name, flags)
            .map_err(io::Error::from)?;
        let sync = fsync(&directory);
        // Darwin does not support fsync on an open directory.
        #[cfg(target_os = "macos")]
        if sync == Err(rustix::io::Errno::INVAL) {
            return Ok(());
        }
        sync.map_err(io::Error::from)
    })();
    if result.is_err() {
        let _ = unlinkat(&directory, temporary.as_str(), AtFlags::empty());
    }
    result
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn require_same_unix_registration(
    registration: &Path,
    directory: &rustix::fd::OwnedFd,
    name: &std::ffi::OsStr,
    previous: &std::fs::File,
    previous_runtime: &Path,
) -> io::Result<()> {
    use rustix::fs::{AtFlags, fstat, statat};

    let current = open_registration(registration)?;
    let current_runtime = read_runtime_directory(&current)?;
    let previous = fstat(previous).map_err(io::Error::from)?;
    let current = fstat(&current).map_err(io::Error::from)?;
    let anchored = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
    if previous_runtime != current_runtime
        || (previous.st_dev, previous.st_ino) != (current.st_dev, current.st_ino)
        || (current.st_dev, current.st_ino) != (anchored.st_dev, anchored.st_ino)
    {
        return Err(invalid_registration());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timestamp() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    }

    #[test]
    fn registration_requires_exactly_one_bounded_absolute_path() {
        #[cfg(unix)]
        let fixture = "/tmp/ALCOMD-Test/runtime\n";
        #[cfg(windows)]
        let fixture = "C:\\ALCOMD-Test\\runtime\n";
        assert_eq!(
            parse_runtime_directory(fixture.as_bytes()).expect("valid registration"),
            Path::new(fixture.trim_end_matches('\n'))
        );
        for fixture in [
            "".as_bytes(),
            "relative\n".as_bytes(),
            fixture.trim_end_matches('\n').as_bytes(),
            b"\xff\n",
        ] {
            assert!(parse_runtime_directory(fixture).is_err());
        }
        assert!(parse_runtime_directory(format!("{fixture}/another\n").as_bytes()).is_err());
        assert!(parse_runtime_directory(format!("{fixture}\r\n").as_bytes()).is_err());
        let oversized = format!("/{}\n", "p".repeat(MAX_RUNTIME_PATH_BYTES));
        assert!(parse_runtime_directory(oversized.as_bytes()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn lookup_does_not_create_registration_and_rejects_writable_or_linked_runtime() {
        use std::fs;
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

        let root = std::env::temp_dir().join(format!(
            "alcomd-sdk-install-{}-{}",
            std::process::id(),
            timestamp()
        ));
        let root = crate::unix::validate_absolute_runtime_path(&root).expect("canonical temp root");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .expect("fixture");
        let data = root.join("data");
        let runtime = root.join("runtime");
        let config = DataConfig::isolated(data.clone());
        assert_eq!(
            registered_core_executable(&config).expect("absent data"),
            None
        );
        assert!(!data.exists());

        fs::create_dir(&data).expect("fixture data");
        fs::create_dir(&runtime).expect("fixture runtime");
        let registration = core_installation_registration(&config).expect("registration path");
        fs::write(&registration, format!("{}\n", runtime.display())).expect("stage registration");
        assert_eq!(
            registered_core_executable(&config)
                .expect_err("stale registration")
                .kind(),
            io::ErrorKind::InvalidData
        );
        let executable = runtime.join(CORE_EXECUTABLE_NAME);
        fs::write(&executable, "test").expect("stage executable");
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).expect("executable");
        assert_eq!(
            registered_core_executable(&config).expect("installed"),
            Some(executable.clone())
        );

        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o777)).expect("unsafe runtime");
        assert_eq!(
            registered_core_executable(&config)
                .expect_err("writable runtime")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).expect("safe runtime");
        let alias = root.join("alias");
        symlink(&runtime, &alias).expect("symlink fixture");
        fs::write(&registration, format!("{}\n", alias.display())).expect("stage link");
        assert!(registered_core_executable(&config).is_err());

        fs::remove_file(alias).expect("remove link");
        fs::remove_file(executable).expect("remove executable");
        fs::remove_dir(runtime).expect("remove runtime");
        fs::remove_file(registration).expect("remove registration");
        fs::remove_dir(data).expect("remove data");
        fs::remove_dir(root).expect("remove root");
    }

    #[cfg(windows)]
    #[test]
    fn staged_windows_registration_is_read_only_and_rejects_multiply_linked_files() {
        use std::fs;

        let root = crate::local_app_data_directory()
            .expect("native profile")
            .join(format!(
                "alcomd-sdk-install-{}-{}",
                std::process::id(),
                timestamp()
            ));
        let data = root.join("data");
        let runtime = root.join("runtime");
        let config = DataConfig::isolated(data.clone());
        assert_eq!(
            registered_core_executable(&config).expect("absent data"),
            None
        );
        assert!(!root.exists());
        fs::create_dir_all(&data).expect("stage user data");
        fs::create_dir(&runtime).expect("stage runtime");
        let registration = core_installation_registration(&config).expect("registration path");
        fs::write(&registration, format!("{}\n", runtime.display())).expect("stage registration");
        assert_eq!(
            registered_core_executable(&config)
                .expect_err("stale registration")
                .kind(),
            io::ErrorKind::InvalidData
        );
        let executable = runtime.join(CORE_EXECUTABLE_NAME);
        fs::write(&executable, "test").expect("stage candidate");
        assert_eq!(
            registered_core_executable(&config).expect("verified registration"),
            Some(executable.clone())
        );
        let link = runtime.join("link");
        fs::hard_link(&executable, &link).expect("test hard link");
        assert_eq!(
            registered_core_executable(&config)
                .expect_err("linked executable")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::remove_file(link).expect("remove hard link");
        fs::remove_file(executable).expect("remove fixture");
        fs::remove_dir(runtime).expect("remove runtime");
        fs::remove_file(registration).expect("remove registration");
        fs::remove_dir(data).expect("remove data");
        fs::remove_dir(root).expect("remove root");
    }

    #[cfg(windows)]
    #[test]
    fn windows_volume_root_check_distinguishes_an_ordinary_directory() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

        let profile = crate::local_app_data_directory().expect("test profile");
        let root = profile.ancestors().last().expect("volume root");
        let open = |path: &Path| {
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .expect("directory handle")
        };
        assert!(crate::windows::is_volume_root(&open(root)).expect("volume-relative path"));
        assert!(!crate::windows::is_volume_root(&open(&profile)).expect("volume-relative path"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_first_use_finds_core_and_updater_from_protected_entry_points() {
        use std::fs;

        let root = crate::local_app_data_directory()
            .expect("test profile")
            .join(format!(
                "alcomd-updater-{}-{}",
                std::process::id(),
                timestamp()
            ));
        let runtime = root.join("runtime").join(env!("CARGO_PKG_VERSION"));
        let bin = root.join("bin");
        let gui = runtime.join(concat!(env!("ALCOMD_GUI_NAME"), ".exe"));
        let cli = bin.join(concat!(env!("ALCOMD_CLI_NAME"), ".exe"));
        let helper = bin.join("sdk-helper.exe");
        let core = runtime.join(CORE_EXECUTABLE_NAME);
        let updater = runtime.join(concat!(env!("ALCOMD_UPDATER_NAME"), ".exe"));
        fs::create_dir_all(&bin).expect("test bin");
        assert_eq!(windows_installation_updater(&cli).expect("dev CLI"), None);
        fs::create_dir_all(&runtime).expect("test runtime");
        for file in [&gui, &cli, &helper, &runtime.join(CORE_EXECUTABLE_NAME)] {
            fs::write(file, b"fixture").expect("test executable");
        }
        assert!(windows_installation_updater(&cli).is_err());
        fs::write(&updater, b"fixture").expect("test updater");
        fs::write(
            root.join(WINDOWS_ACTIVE_RUNTIME_RECORD),
            concat!(env!("CARGO_PKG_VERSION"), "\n"),
        )
        .expect("test active runtime");
        let expected_core = core.canonicalize().expect("canonical Core");
        let expected_updater = updater.canonicalize().expect("canonical Updater");
        for entry in [&gui, &cli, &core] {
            assert_eq!(
                windows_installation_core(entry).expect("official entry"),
                Some(expected_core.clone())
            );
            assert_eq!(
                windows_installation_updater(entry).expect("official entry"),
                Some(expected_updater.clone())
            );
        }
        assert_eq!(windows_installation_core(&helper).expect("SDK"), None);
        assert_eq!(windows_installation_updater(&helper).expect("SDK"), None);
        let alias = runtime.join("updater-link");
        fs::hard_link(&updater, alias).expect("test hard link");
        assert_eq!(
            windows_installation_updater(&cli)
                .expect_err("linked updater")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            windows_installation_core(&cli).expect("direct Core path"),
            Some(expected_core)
        );
        let next = root.join("runtime").join("99.9.9-test");
        fs::create_dir_all(&next).expect("next runtime");
        let next_updater = next.join(WINDOWS_UPDATER_EXECUTABLE_NAME);
        for file in [&next_updater, &next.join(CORE_EXECUTABLE_NAME)] {
            fs::write(file, b"fixture").expect("next executable");
        }
        fs::write(root.join(WINDOWS_ACTIVE_RUNTIME_RECORD), "99.9.9-test\n")
            .expect("switch active runtime");
        assert_eq!(
            windows_installation_updater(&cli).expect("stable CLI"),
            Some(next_updater.canonicalize().expect("active updater"))
        );
        assert!(windows_installation_updater(&gui).is_err());
        assert!(windows_installation_core(&core).is_err());
        fs::remove_dir_all(root).expect("remove isolated fixture");
    }

    #[cfg(windows)]
    #[test]
    fn windows_install_registration_is_idempotent_and_preserves_other_owners_and_data() {
        use std::fs;

        let root = crate::local_app_data_directory()
            .expect("native profile")
            .join(format!(
                "alcomd-install-registration-{}-{}",
                std::process::id(),
                timestamp()
            ));
        let data = root.join("data");
        let pending = root.join("runtime").join(env!("CARGO_PKG_VERSION"));
        let other_runtime = root.join("other");
        for directory in [&data, &pending, &other_runtime] {
            fs::create_dir_all(directory).expect("isolated directory");
        }
        for runtime in [&pending, &other_runtime] {
            fs::write(runtime.join(CORE_EXECUTABLE_NAME), "test executable").expect("fixture");
        }
        let preserved = data.join("state.db");
        fs::write(&preserved, "synthetic state").expect("fixture");
        fs::write(
            root.join(WINDOWS_ACTIVE_RUNTIME_RECORD),
            concat!(env!("CARGO_PKG_VERSION"), "\n"),
        )
        .expect("test active runtime");
        let runtime = windows_installation_runtime(&pending.join(CORE_EXECUTABLE_NAME))
            .expect("trusted versioned runtime");
        let other_runtime = fs::canonicalize(other_runtime).expect("other canonical path");
        let config = DataConfig::isolated(data);
        let registration = core_installation_registration(&config).expect("registration path");

        assert!(!check_windows_core_registration(&config, &runtime).expect("absent pointer"));
        publish_windows_core_registration(&config, &runtime).expect("publish new pointer");
        let identity = crate::file_identity(&registration).expect("published file identity");
        publish_windows_core_registration(&config, &runtime).expect("repeat publication");
        assert_eq!(
            crate::file_identity(&registration).expect("same identity"),
            identity
        );
        assert_eq!(
            registered_core_executable(&config).expect("launchable registration"),
            Some(runtime.join(CORE_EXECUTABLE_NAME))
        );
        assert!(publish_windows_core_registration(&config, &other_runtime).is_err());
        assert!(remove_windows_core_registration(&config, &other_runtime).is_err());
        assert_eq!(
            crate::file_identity(&registration).expect("still present"),
            identity
        );
        let alias = root.join("registration-link");
        fs::hard_link(&registration, &alias).expect("linked registration");
        assert!(remove_windows_core_registration(&config, &runtime).is_err());
        assert!(registration.exists() && alias.exists());
        fs::remove_file(alias).expect("remove isolated fixture link");
        remove_windows_core_registration(&config, &runtime).expect("unregister matching pointer");
        remove_windows_core_registration(&config, &runtime).expect("repeat removal");
        assert!(!registration.exists());
        assert_eq!(
            fs::read_to_string(preserved).expect("data survives"),
            "synthetic state"
        );
        fs::remove_dir_all(root).expect("remove isolated fixture");
    }
}
