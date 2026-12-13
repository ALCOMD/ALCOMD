//! Windows installation discovery backed by Windows Installer, Inno and the package manager.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use super::{CORE_EXECUTABLE_NAME, PRODUCT_PAYLOAD_MANIFEST_NAME, WINDOWS_INNO_UNINSTALL_REQUEST};
use crate::windows::core_installation::{open_maintenance_manifest, open_uninstall_request};
use crate::windows::lock_file_byte;
use crate::{
    DataConfig, WindowsInstallChannel, resolve_plain_storage_directory,
    windows_current_store_runtime, windows_msi_installs, windows_require_clear_installation,
};

// Both Inno and the product coordinate using the same file byte, outside the signed bytes.
const MANIFEST_LEASE_OFFSET: u64 = 1 << 32;

pub const WINDOWS_UPDATER_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_UPDATER_NAME"), ".exe");
pub const WINDOWS_CLI_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_CLI_NAME"), ".exe");
pub const WINDOWS_GUI_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_GUI_NAME"), ".exe");

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsInnoInstallation {
    /// The original directory spelling saved by the native installer.
    pub registered_root: PathBuf,
    pub all_users: bool,
}

#[derive(Clone, Debug)]
struct NativeInstallation {
    channel: WindowsInstallChannel,
    all_users: bool,
    location: PathBuf,
}

impl NativeInstallation {
    fn runtime(&self) -> io::Result<PathBuf> {
        Ok(fs::canonicalize(&self.location)?.join("runtime"))
    }

    fn shutdown_watch(&self) -> io::Result<WindowsInnoUninstallWatch> {
        Ok(WindowsInnoUninstallWatch {
            request: fs::canonicalize(&self.location)?.join(WINDOWS_INNO_UNINSTALL_REQUEST),
        })
    }

    fn core_executable(&self) -> io::Result<PathBuf> {
        // An ordinary program directory provides its binaries, never authority
        // to execute arbitrary app-local code with an administrator's token.
        if crate::windows_process_is_elevated()? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "start the installed product in a standard user process",
            ));
        }
        let executable = self.runtime()?.join(CORE_EXECUTABLE_NAME);
        crate::open_plain_file(&executable)?;
        if self.shutdown_watch()?.requested()? {
            return Err(installation_not_ready());
        }
        Ok(executable)
    }
}

fn native_inventory() -> io::Result<Vec<NativeInstallation>> {
    let mut installations = Vec::new();
    for all_users in [false, true] {
        if let Some(location) = crate::windows_install_conflicts::inno_install_location(all_users)?
        {
            installations.push(NativeInstallation {
                channel: WindowsInstallChannel::Inno,
                all_users,
                location,
            });
        }
    }
    installations.extend(
        windows_msi_installs()?
            .into_iter()
            .map(|item| NativeInstallation {
                channel: WindowsInstallChannel::Msi,
                all_users: item.machine,
                location: item.install_location,
            }),
    );
    Ok(installations)
}

fn match_registration(
    root: &Path,
    entries: Vec<NativeInstallation>,
) -> io::Result<Option<NativeInstallation>> {
    let root = fs::canonicalize(root)?;
    let mut selected = None;
    for entry in entries {
        match fs::canonicalize(&entry.location) {
            Ok(registered) if registered == root => {
                if selected.replace(entry).is_some() {
                    return Err(conflicting_installations());
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(selected)
}

fn native_entry_registration(executable: &Path) -> io::Result<Option<NativeInstallation>> {
    let Some(root) = entry_root(executable) else {
        return Ok(None);
    };
    match_registration(root, native_inventory()?)
}

fn entry_root(entry: &Path) -> Option<&Path> {
    let directory = entry.parent()?;
    if has_name(directory, "runtime")
        || (has_name(directory, "bin") && has_name(entry, WINDOWS_CLI_EXECUTABLE_NAME))
    {
        return directory.parent();
    }
    None
}

fn has_name(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|value| value.eq_ignore_ascii_case(name))
}

/// Finds the selected Inno installation by its native registration, not by a copy of its location.
pub fn windows_native_inno_installation(
    executable: &Path,
) -> io::Result<Option<WindowsInnoInstallation>> {
    Ok(native_entry_registration(executable)?
        .filter(|entry| entry.channel == WindowsInstallChannel::Inno)
        .map(|entry| WindowsInnoInstallation {
            registered_root: entry.location,
            all_users: entry.all_users,
        }))
}

/// Identifies formats that Windows Installer or Microsoft Store updates on behalf of the product.
pub fn windows_managed_installation(
    executable: &Path,
) -> io::Result<Option<(WindowsInstallChannel, Option<bool>)>> {
    if windows_current_store_runtime(executable)?.is_some() {
        return Ok(Some((WindowsInstallChannel::Msix, None)));
    }
    Ok(native_entry_registration(executable)?
        .filter(|entry| entry.channel == WindowsInstallChannel::Msi)
        .map(|entry| (entry.channel, Some(entry.all_users))))
}

pub fn windows_installation_runtime(executable: &Path) -> io::Result<PathBuf> {
    if let Some(runtime) = windows_current_store_runtime(executable)? {
        return Ok(runtime);
    }
    native_entry_registration(executable)?
        .ok_or_else(super::invalid_registration)?
        .runtime()
}

pub fn windows_installation_core(executable: &Path) -> io::Result<Option<PathBuf>> {
    if let Some(runtime) = windows_current_store_runtime(executable)? {
        let path = runtime.join(CORE_EXECUTABLE_NAME);
        crate::open_plain_file(&path)?;
        return Ok(Some(path));
    }
    native_entry_registration(executable)?
        .map(|entry| entry.core_executable())
        .transpose()
}

/// Cold-start discovery for all external Windows clients. The Store process is
/// activated by package identity rather than launched as an ordinary executable.
pub(super) fn registered_native_core(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    if config.data_directory().is_some() {
        super::core_installation_registration(config)?;
        return Ok(None);
    }
    let entries = native_inventory()?;
    let current = match entries.as_slice() {
        [] => return Ok(None),
        [current] => current,
        _ => return Err(conflicting_installations()),
    };
    windows_require_clear_installation(current.channel, Some(current.all_users), false)?;
    current.core_executable().map(Some)
}

/// Protects the on-disk manifest and prevents restart while native maintenance holds the marker.
pub fn hold_windows_installation(executable: &Path) -> io::Result<Option<File>> {
    let Some(entry) = native_entry_registration(executable)? else {
        return Ok(None);
    };
    let file = open_maintenance_manifest(&entry.runtime()?.join(PRODUCT_PAYLOAD_MANIFEST_NAME))?;
    lock_file_byte(&file, MANIFEST_LEASE_OFFSET, false)?;
    if entry.shutdown_watch()?.requested()? {
        return Err(installation_not_ready());
    }
    Ok(Some(file))
}

/// Report live extension processes without writing to the installation or exposing
/// user paths to an elevated installer. Keep the returned file until the set changes.
/// Dropping it, including on a crash, withdraws this Core's report. The installer
/// can release its separate shutdown marker at any time to cancel maintenance.
pub fn report_windows_pending_backends(
    executable: &Path,
    process_ids: &[u32],
) -> io::Result<Option<File>> {
    if process_ids.is_empty() {
        return Ok(None);
    }
    let Some(entry) = native_entry_registration(executable)? else {
        return Ok(None);
    };
    if !entry.shutdown_watch()?.requested()? {
        return Ok(None);
    }
    let manifest = entry.runtime()?.join(PRODUCT_PAYLOAD_MANIFEST_NAME);
    report_pending_backends(&manifest, process_ids).map(Some)
}

fn report_pending_backends(manifest: &Path, process_ids: &[u32]) -> io::Result<File> {
    let file = open_maintenance_manifest(manifest)?;
    for &pid in process_ids {
        let offset = (u64::from(super::WINDOWS_PENDING_BACKEND_RANGE) << 32) | u64::from(pid);
        lock_file_byte(&file, offset, false)?;
    }
    Ok(file)
}

pub struct WindowsInnoUninstallWatch {
    request: PathBuf,
}

impl WindowsInnoUninstallWatch {
    pub fn requested(&self) -> io::Result<bool> {
        let file = match open_uninstall_request(&self.request) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        match lock_file_byte(&file, 0, false) {
            Ok(()) => Ok(false),
            Err(error)
                if error.raw_os_error()
                    == Some(windows_sys::Win32::Foundation::ERROR_LOCK_VIOLATION as i32) =>
            {
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }
}

pub fn windows_inno_uninstall_watch(
    executable: &Path,
) -> io::Result<Option<WindowsInnoUninstallWatch>> {
    native_entry_registration(executable)?
        .map(|entry| entry.shutdown_watch())
        .transpose()
}

/// Prevents a new local operation while the registered native installer is draining it.
pub fn ensure_windows_installation_available() -> io::Result<()> {
    if let Some(watch) = windows_inno_uninstall_watch(&std::env::current_exe()?)?
        && watch.requested()?
    {
        return Err(installation_not_ready());
    }
    Ok(())
}

pub async fn wait_for_windows_inno_shutdown() {
    let watch =
        std::env::current_exe().and_then(|executable| windows_inno_uninstall_watch(&executable));
    let Ok(Some(watch)) = watch else {
        return std::future::pending().await;
    };
    while !matches!(watch.requested(), Ok(true)) {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

fn installation_not_ready() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "ALCOMD installation maintenance is in progress",
    )
}

fn conflicting_installations() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "more than one ALCOMD installation was found",
    )
}

/// Reports actual contents for the installation notice without requiring maintenance access.
pub fn windows_installation_directory_has_files(path: &Path) -> io::Result<bool> {
    walk_installation_directory(path, |path| {
        resolve_plain_storage_directory(path).map(|(directory, _)| directory)
    })
}

fn walk_installation_directory(
    path: &Path,
    mut resolve: impl FnMut(&Path) -> io::Result<PathBuf>,
) -> io::Result<bool> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    let mut directories = vec![fs::read_dir(resolve(path)?)?];
    while let Some(entries) = directories.last_mut() {
        let Some(entry) = entries.next().transpose()? else {
            directories.pop();
            continue;
        };
        let metadata = fs::symlink_metadata(entry.path())?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(true);
        }
        directories.push(fs::read_dir(resolve(&entry.path())?)?);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_installation::windows_installed_executables;

    #[test]
    fn windows_native_layout_has_a_shared_root_for_cli_and_runtime() {
        let root = Path::new(r"D:\中文 安装目录\ALCOMD");
        for name in [
            CORE_EXECUTABLE_NAME,
            WINDOWS_GUI_EXECUTABLE_NAME,
            WINDOWS_UPDATER_EXECUTABLE_NAME,
        ] {
            assert_eq!(entry_root(&root.join("runtime").join(name)), Some(root));
        }
        assert_eq!(
            entry_root(&root.join("bin").join(WINDOWS_CLI_EXECUTABLE_NAME)),
            Some(root)
        );
        assert_eq!(entry_root(&root.join("bin").join("other.exe")), None);
        assert_eq!(
            entry_root(&root.join("runtime/4.0.0").join(CORE_EXECUTABLE_NAME)),
            None
        );
    }

    #[test]
    fn windows_native_discovery_requires_one_owner_but_not_a_locator_file() -> io::Result<()> {
        let root = fs::canonicalize(std::env::temp_dir())?;
        let machine = NativeInstallation {
            channel: WindowsInstallChannel::Msi,
            all_users: true,
            location: root.clone(),
        };
        assert!(match_registration(&root, vec![])?.is_none());
        assert_eq!(
            match_registration(&root, vec![machine.clone()])?.map(|entry| entry.channel),
            Some(WindowsInstallChannel::Msi)
        );
        assert_eq!(
            match_registration(&root, vec![machine.clone(), machine])
                .expect_err("ambiguous ownership")
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        Ok(())
    }

    #[test]
    fn windows_native_process_inventory_matches_image_path() -> io::Result<()> {
        use std::process::{Command, Stdio};

        let shell = PathBuf::from(std::env::var_os("COMSPEC").expect("Windows command processor"));
        let mut child = Command::new(&shell)
            .args(["/d", "/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let processes = windows_installed_executables(&[shell, std::env::current_exe()?]);
        let child_id = child.id();
        // Closing the child's standard input lets its own pause command exit.
        drop(child.stdin.take());
        child.wait()?;
        let processes = processes?;
        assert!(
            processes
                .iter()
                .any(|process| process.process_id == child_id)
        );
        assert!(
            !processes
                .iter()
                .any(|process| process.process_id == std::process::id())
        );
        Ok(())
    }

    #[test]
    fn maintenance_reports_only_pending_backend_pids_without_touching_payload() -> io::Result<()> {
        use std::io::Write;
        use windows_sys::Win32::Foundation::ERROR_LOCK_VIOLATION;

        let path = std::env::temp_dir().join(format!(
            "alcomd-maintenance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
        ));
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?
            .write_all(b"signed bytes")?;
        let offset = u64::from(crate::WINDOWS_PENDING_BACKEND_RANGE) << 32;
        let pending = |pid: u32| -> io::Result<bool> {
            let probe = open_maintenance_manifest(&path)?;
            match lock_file_byte(&probe, offset | u64::from(pid), true) {
                Ok(()) => Ok(false),
                Err(error) if error.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32) => Ok(true),
                Err(error) => Err(error),
            }
        };
        let report = report_pending_backends(&path, &[17, 39])?;
        let other = report_pending_backends(&path, &[875])?;
        assert!(pending(17)? && pending(39)? && !pending(40)? && pending(875)?);
        let reduced = report_pending_backends(&path, &[39])?;
        drop(report);
        assert!(!pending(17)? && pending(39)? && pending(875)?);
        drop(reduced);
        drop(other);
        assert!(!pending(39)? && !pending(875)?);
        assert_eq!(fs::read(&path)?, b"signed bytes");
        fs::remove_file(&path)
    }

    #[test]
    fn windows_native_shutdown_request_ends_with_the_maintenance_handle() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Foundation::GENERIC_READ;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let watch = WindowsInnoUninstallWatch {
            request: std::env::temp_dir()
                .join(format!("alcomd-shutdown-{}-{stamp}", std::process::id())),
        };
        assert!(!watch.requested()?);
        let request = fs::OpenOptions::new()
            .write(true)
            .access_mode(GENERIC_READ | DELETE)
            .create_new(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(&watch.request)?;
        lock_file_byte(&request, 0, true)?;
        assert!(watch.requested()?);
        drop(request);
        assert!(!watch.requested()?);
        assert!(!watch.request.exists());
        Ok(())
    }
}
