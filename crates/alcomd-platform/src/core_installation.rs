//! Read-only location of the Core from its per-user installation registration.

use std::io;
use std::path::{Component, Path, PathBuf};

use crate::DataConfig;

const REGISTRATION_FILE: &str = "core-installation-v1";
#[cfg(all(test, unix))]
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
        || directory
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(invalid_registration());
    }
    Ok(directory.join(REGISTRATION_FILE))
}

/// Finds the Core registered with an ordinary Windows installer.
#[cfg(windows)]
pub fn registered_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    registration::registered_native_core(config)
}

/// Returns DEB's native Core path. An AppImage must be activated as an image instead.
#[cfg(target_os = "linux")]
pub fn registered_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    if config.data_directory().is_some() {
        return Ok(None);
    }
    linux_deb_core_executable()
}

/// Finds the copied macOS application through Launch Services.
#[cfg(target_os = "macos")]
pub fn registered_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    if config.data_directory().is_some() {
        return Ok(None);
    }
    macos_external_core_executable()
}
#[cfg(windows)]
#[path = "windows_installation_processes.rs"]
mod processes;
#[cfg(windows)]
#[path = "windows_installation_registration.rs"]
mod registration;
#[cfg(windows)]
pub use processes::{WindowsInstalledProcess, windows_installed_executables};
#[cfg(windows)]
pub use registration::{
    WINDOWS_CLI_EXECUTABLE_NAME, WINDOWS_GUI_EXECUTABLE_NAME, WINDOWS_UPDATER_EXECUTABLE_NAME,
    WindowsInnoInstallation, WindowsInnoUninstallWatch, ensure_windows_installation_available,
    hold_windows_installation, wait_for_windows_inno_shutdown, windows_inno_uninstall_watch,
    windows_installation_core, windows_installation_directory_has_files,
    windows_installation_runtime, windows_managed_installation, windows_native_inno_installation,
};

#[cfg(target_os = "linux")]
#[path = "linux_installation_registration.rs"]
mod linux_registration;
#[cfg(target_os = "linux")]
pub use linux_registration::{
    LINUX_GUI_EXECUTABLE_NAME, LINUX_UPDATER_EXECUTABLE_NAME, linux_appimage_integration_directory,
    linux_deb_core_executable, linux_installation_core, linux_installation_runtime,
    linux_mounted_appimage_runtime, linux_portable_update_updater, registered_linux_appimage,
    require_unprivileged_linux_installation,
};

#[cfg(target_os = "macos")]
#[path = "macos_installation_registration.rs"]
mod macos_registration;
#[cfg(target_os = "macos")]
pub use macos_registration::{
    MACOS_GUI_EXECUTABLE_NAME, macos_external_core_executable, macos_installation_core,
    macos_installation_runtime,
};

#[cfg(all(test, unix))]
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
pub(crate) use crate::windows::core_installation::open_registration;

#[cfg(unix)]
pub(crate) fn open_registration(path: &Path) -> io::Result<std::fs::File> {
    open_protected_file(path, false, false).map(std::fs::File::from)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn timestamp() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    }

    #[cfg(unix)]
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
}
