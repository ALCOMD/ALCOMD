//! Read-only location of the Core from its per-user installation registration.

use std::io;
use std::path::{Component, Path, PathBuf};

use crate::DataConfig;

const REGISTRATION_FILE: &str = "core-installation-v1";

/// Filename of the signed manifest for a complete installed product runtime.
pub const PRODUCT_PAYLOAD_MANIFEST_NAME: &str = "product-payload.json";
/// Ephemeral request held by the Inno uninstaller while awaiting Core shutdown.
pub const WINDOWS_INNO_UNINSTALL_REQUEST: &str = "uninstall-request-v1";
/// Upper DWORD of the read-only manifest lock range used for extension shutdown diagnostics.
/// Lower DWORD is the live process ID. Offset 1:0 is reserved for the product's own lease.
pub const WINDOWS_PENDING_BACKEND_RANGE: u32 = 2;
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
pub const PRODUCT_MCP_CLIENT_NAME: &str = concat!(env!("ALCOMD_CLI_NAME"), " mcp");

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
    WindowsDesktopInstallation, WindowsMaintenanceWatch, WindowsMsiShutdown,
    ensure_windows_installation_available, hold_windows_installation,
    report_windows_pending_backends, wait_for_windows_maintenance, windows_desktop_installation,
    windows_installation_core, windows_installation_directory_has_files,
    windows_installation_runtime, windows_installer_executable, windows_maintenance_watch,
    windows_managed_installation,
};

#[cfg(target_os = "linux")]
#[path = "linux_installation_registration.rs"]
mod linux_registration;
#[cfg(target_os = "linux")]
pub use linux_registration::{
    LINUX_DEB_PACKAGE_NAME, LINUX_GUI_EXECUTABLE_NAME, LINUX_UPDATER_EXECUTABLE_NAME,
    linux_appimage_integration_directory, linux_appimage_runtime_path, linux_deb_cache,
    linux_deb_core_executable, linux_deb_update_runtime, linux_installation_core,
    linux_installation_runtime, linux_mounted_appimage_runtime, linux_portable_update_updater,
    registered_linux_appimage, require_unprivileged_linux_installation,
};

#[cfg(target_os = "macos")]
#[path = "macos_installation_registration.rs"]
mod macos_registration;
#[cfg(target_os = "macos")]
pub use macos_registration::{
    MACOS_GUI_EXECUTABLE_NAME, macos_external_core_executable, macos_installation_core,
    macos_installation_runtime,
};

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
    fn isolated_lookup_leaves_data_untouched() {
        let data = std::env::temp_dir().join(format!("alcomd-unregistered-{}", timestamp()));
        let config = DataConfig::isolated(data.clone());
        assert_eq!(
            registered_core_executable(&config).expect("isolated discovery"),
            None
        );
        assert!(!data.exists());
    }

    #[cfg(unix)]
    #[test]
    fn native_installation_records_require_private_parents_and_plain_files() {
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
        let record = root.join("fixture-record");
        assert_eq!(
            open_owned_installation_record(&record)
                .expect_err("record absent")
                .kind(),
            io::ErrorKind::NotFound
        );
        fs::write(&record, "native fixture").expect("plain record");
        drop(open_owned_installation_record(&record).expect("trusted record"));

        fs::set_permissions(&root, fs::Permissions::from_mode(0o777)).expect("shared directory");
        assert!(open_owned_installation_record(&record).is_err());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).expect("private directory");
        let alias = root.join("alias");
        symlink(&record, &alias).expect("linked record");
        assert!(open_owned_installation_record(&alias).is_err());

        fs::remove_file(alias).expect("remove link");
        fs::remove_file(record).expect("remove record");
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
