use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use semver::Version;

use super::{
    CORE_EXECUTABLE_NAME, PRODUCT_PAYLOAD_MANIFEST_NAME, WINDOWS_CRT_FILE,
    WINDOWS_INNO_UNINSTALL_REQUEST, WINDOWS_PRODUCT_SIDECARS, core_installation_registration,
    invalid_registration, open_registration, parse_runtime_directory, read_runtime_directory,
    validate_core_executable,
};
use crate::windows::core_installation::{InstallationTrust, open_registration_for_removal};
use crate::windows::{
    WindowsFileIdentity, delete_open_file, file_identity_from_file, lock_file_byte,
    replace_owned_file,
};
use crate::{
    BindError, DaemonInstance, DataConfig, IpcConfig, publish_path_no_replace,
    resolve_plain_storage_directory, sync_directory,
};
use crate::{
    WindowsInstallChannel, WindowsMsiInstallation, windows_current_store_runtime,
    windows_in_store_package, windows_msi_installs, windows_require_clear_installation,
    windows_store_package_family, windows_store_registered_package_names,
};

#[path = "windows_scope_destination.rs"]
mod scope_destination;
pub use scope_destination::{
    WINDOWS_SCOPE_DESTINATION_COMMIT_RECORD, WINDOWS_SCOPE_DESTINATION_RECORD,
    WindowsScopeTransitionDestination,
};

// The Inno uninstaller takes this byte exclusively. It is beyond the bounded
// signed manifest, so verification can still read the complete file.
const MANIFEST_LEASE_OFFSET: u64 = 1 << 32;
const MAX_VERSION_BYTES: usize = 80;
const MAX_INTENT_BYTES: usize = 8192;
const MAX_INSTALLATION_ROOT_RECORD_BYTES: usize = super::MAX_RUNTIME_PATH_BYTES + 50;

/// Basename of the signed Windows Updater executable.
pub const WINDOWS_UPDATER_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_UPDATER_NAME"), ".exe");

/// Basename of the Windows stable CLI entry point.
pub const WINDOWS_CLI_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_CLI_NAME"), ".exe");

/// Basename of the signed Windows desktop executable.
pub const WINDOWS_GUI_EXECUTABLE_NAME: &str = concat!(env!("ALCOMD_GUI_NAME"), ".exe");

/// Protected Windows installation-root record containing the active version and an LF.
pub const WINDOWS_ACTIVE_RUNTIME_RECORD: &str = "active-runtime-v1";

/// A durable update intent prevents either installed version from starting until recovery.
pub const WINDOWS_UPDATE_INTENT_RECORD: &str = "update-intent-v1";

/// A durable scope conversion fence keeps the source runtime inactive across restarts.
pub const WINDOWS_SCOPE_TRANSITION_RECORD: &str = "scope-transition-v1";

/// Each installation scope keeps its root independently of the Inno uninstall entry.
pub const WINDOWS_INSTALLATION_ROOT_RECORD: &str =
    concat!(".", env!("ALCOMD_INSTALL_DIRECTORY"), "-install-root-v1");

/// Resolves the current user's protected Windows product root for maintenance.
pub fn windows_current_user_installation_root() -> io::Result<PathBuf> {
    owned_installation_root(InstallationTrust::User)
}

/// Resolves the protected all-users product root independently of the uninstall entry.
pub fn windows_machine_installation_root() -> io::Result<PathBuf> {
    owned_installation_root(InstallationTrust::Machine)
}

fn installation_root_record(trust: InstallationTrust) -> io::Result<PathBuf> {
    let directory = match trust {
        InstallationTrust::User => crate::local_app_data_directory()?,
        InstallationTrust::Machine => crate::windows::program_files_64_directory()?,
    };
    Ok(directory.join(WINDOWS_INSTALLATION_ROOT_RECORD))
}

fn encode_root_identity(identity: &[u8]) -> String {
    let mut hex = String::with_capacity(identity.len() * 2);
    for byte in identity {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

fn open_installation_root_record(trust: InstallationTrust) -> io::Result<File> {
    let path = installation_root_record(trust)?;
    fs::symlink_metadata(&path)?;
    trust.open_record(&path)
}

fn read_installation_root(file: &File, trust: InstallationTrust) -> io::Result<PathBuf> {
    let mut bytes = Vec::new();
    file.take((MAX_INSTALLATION_ROOT_RECORD_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_INSTALLATION_ROOT_RECORD_BYTES {
        return Err(invalid_registration());
    }
    let (path, identity) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|record| record.strip_suffix('\n'))
        .and_then(|record| record.split_once('\n'))
        .ok_or_else(invalid_registration)?;
    if path.contains(['"', ';', '%']) {
        return Err(invalid_registration());
    }
    let selected = parse_runtime_directory(format!("{path}\n").as_bytes())?;
    trust.validate_parent(&selected.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
    let (root, current_identity) = resolve_plain_storage_directory(&selected)?;
    if identity != encode_root_identity(&current_identity) {
        return Err(invalid_registration());
    }
    Ok(root)
}

fn owned_installation_root(trust: InstallationTrust) -> io::Result<PathBuf> {
    let file = open_installation_root_record(trust)?;
    // A present locator whose target disappeared is invalid, not an absent installation.
    read_installation_root(&file, trust).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            invalid_registration()
        } else {
            error
        }
    })
}

fn scope_trust(machine: bool) -> InstallationTrust {
    if machine {
        InstallationTrust::Machine
    } else {
        InstallationTrust::User
    }
}

/// Checks that the installer is operating on the directory reserved for this scope.
pub fn validate_windows_installation_root(machine: bool, selected: &Path) -> io::Result<()> {
    let trust = scope_trust(machine);
    trust.validate_parent(&selected.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
    let (selected, _) = resolve_plain_storage_directory(selected)?;
    if owned_installation_root(trust)? != selected {
        return Err(invalid_registration());
    }
    Ok(())
}

/// Checks that an existing installation directory contains only plain, empty directories.
pub fn check_empty_windows_installation_directory(machine: bool, path: &Path) -> io::Result<()> {
    empty_installation_directory_identity(scope_trust(machine), path).map(drop)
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

fn empty_installation_directory_identity(
    trust: InstallationTrust,
    path: &Path,
) -> io::Result<Vec<u8>> {
    trust.validate_parent(&path.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
    let (resolved, identity) = resolve_plain_storage_directory(path)?;
    if walk_installation_directory(&resolved, |child| {
        trust.validate_parent(&child.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
        resolve_plain_storage_directory(child).map(|(child, _)| child)
    })? {
        return Err(io::Error::new(
            io::ErrorKind::DirectoryNotEmpty,
            "installation directory contains an entry other than a plain directory",
        ));
    }
    if resolve_plain_storage_directory(path)?.1 != identity {
        return Err(invalid_registration());
    }
    Ok(identity)
}

fn create_installation_directory(trust: InstallationTrust, path: &Path) -> io::Result<()> {
    trust.validate_creation_parent(path)?;
    match trust {
        InstallationTrust::Machine => crate::windows::create_machine_directory(path)?,
        InstallationTrust::User => fs::create_dir(path)?,
    }
    trust.validate_parent(&path.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
    sync_directory(path.parent().ok_or_else(invalid_registration)?)
}

fn prepare_installation_directory(trust: InstallationTrust, path: &Path) -> io::Result<Vec<u8>> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            create_installation_directory(trust, path)?;
        }
        Err(error) => return Err(error),
    }
    trust.validate_parent(&path.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?;
    let runtime = path.join("runtime");
    let version = runtime.join(env!("CARGO_PKG_VERSION"));
    for directory in [path.join("bin"), runtime, version.join("licenses"), version] {
        match fs::symlink_metadata(&directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => trust.validate_parent(&directory.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?,
        }
    }
    resolve_plain_storage_directory(path).map(|(_, identity)| identity)
}

/// Reserves a protected root before Setup writes an installation.
pub fn reserve_windows_installation_root(machine: bool, selected: &Path) -> io::Result<()> {
    let trust = scope_trust(machine);
    if machine && !crate::windows_process_is_elevated()? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let record = installation_root_record(trust)?;
    trust.validate_parent(&record)?;
    match fs::symlink_metadata(&record) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
        Ok(_) => {
            validate_windows_installation_root(machine, selected)?;
            return prepare_installation_directory(trust, selected).map(drop);
        }
    }
    let line = registration_line(selected)?;
    // The stable CLI is added as a literal entry in Windows' expandable PATH value.
    if line.contains(['"', ';', '%']) {
        return Err(invalid_registration());
    }
    let parent = selected.parent().ok_or_else(invalid_registration)?;
    let mut existing = parent;
    let mut missing = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                missing.push(existing);
                existing = existing.parent().ok_or_else(invalid_registration)?;
            }
            Err(error) => return Err(error),
        }
    }
    let (parent_directory, _) = resolve_plain_storage_directory(existing)?;
    let relative = selected
        .strip_prefix(existing)
        .map_err(|_| invalid_registration())?;
    let target = parent_directory.join(relative);
    let app_data = crate::local_app_data_directory()?;
    let (app_data_directory, _) = resolve_plain_storage_directory(&app_data)?;
    let state = crate::state_database_location(&DataConfig::default())?;
    let data = state
        .parent()
        .and_then(|directory| directory.strip_prefix(app_data).ok())
        .ok_or_else(invalid_registration)?;
    let data = app_data_directory.join(data);
    if target.starts_with(&data) || data.starts_with(&target) {
        return Err(invalid_registration());
    }
    let opposing_scope = if machine {
        InstallationTrust::User
    } else {
        InstallationTrust::Machine
    };
    match owned_installation_root(opposing_scope) {
        Ok(other) if target.starts_with(&other) || other.starts_with(&target) => {
            return Err(invalid_registration());
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    for directory in missing.into_iter().rev() {
        create_installation_directory(trust, directory)?;
    }
    let identity = prepare_installation_directory(trust, selected)?;
    let bytes = format!("{line}{}\n", encode_root_identity(&identity));
    publish_owned_record(&record, bytes.as_bytes(), None, trust)
}

/// Releases the exact scope locator after the recorded installation has been removed.
pub fn release_windows_installation_root(machine: bool, selected: &Path) -> io::Result<()> {
    let trust = scope_trust(machine);
    if machine && !crate::windows_process_is_elevated()? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let path = installation_root_record(trust)?;
    let file = trust.open_record_for_removal(&path)?;
    let root = read_installation_root(&file, trust)?;
    if resolve_plain_storage_directory(selected)?.0 != root {
        return Err(invalid_registration());
    }
    for name in [
        WINDOWS_ACTIVE_RUNTIME_RECORD,
        WINDOWS_SCOPE_TRANSITION_RECORD,
        WINDOWS_UPDATE_INTENT_RECORD,
    ] {
        require_no_maintenance_record(&root, name)?;
    }
    delete_open_file(file)?;
    sync_directory(path.parent().ok_or_else(invalid_registration)?)
}

/// Rejects writable or redirected ancestors of a machine maintenance record.
pub fn validate_windows_machine_installation_record_parent(path: &Path) -> io::Result<()> {
    InstallationTrust::Machine.validate_parent(path)
}

/// Opens a machine maintenance record protected from all ordinary account SIDs.
pub fn open_windows_machine_installation_record(path: &Path) -> io::Result<File> {
    InstallationTrust::Machine.open_record(path)
}

/// Exclusively creates a protected machine-owned directory under checked ancestors.
pub fn create_windows_machine_installation_directory(path: &Path) -> io::Result<()> {
    InstallationTrust::Machine.validate_parent(path)?;
    crate::windows::create_machine_directory(path)
}

/// Exclusively creates a protected machine-owned record under checked ancestors.
pub fn create_windows_machine_installation_record(path: &Path) -> io::Result<File> {
    InstallationTrust::Machine.validate_parent(path)?;
    crate::windows::create_machine_record(path)
}

fn installation_trust(root: &Path) -> io::Result<InstallationTrust> {
    let (root, _) = resolve_plain_storage_directory(root)?;
    if let Some(installation) = msi_installation_at(&root)? {
        active_msi_runtime(&root, &installation)?;
        return Ok(scope_trust(installation.machine));
    }
    match windows_machine_installation_root() {
        Ok(machine) if root == machine => Ok(InstallationTrust::Machine),
        Ok(_) => Ok(InstallationTrust::User),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(InstallationTrust::User),
        Err(error) => Err(error),
    }
}

fn msi_installation_at(path: &Path) -> io::Result<Option<WindowsMsiInstallation>> {
    let installed = windows_msi_installs()?;
    if installed.is_empty() {
        return Ok(None);
    }
    let root = match resolve_plain_storage_directory(path) {
        Ok((root, _)) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut matching = None;
    for entry in &installed {
        if resolve_plain_storage_directory(&entry.install_location)?.0 == root
            && matching.replace(entry).is_some()
        {
            return Err(invalid_registration());
        }
    }
    if let Some(entry) = matching
        && installed
            .iter()
            .filter(|item| item.machine == entry.machine)
            .count()
            != 1
    {
        return Err(invalid_registration());
    }
    Ok(matching.cloned())
}

fn active_msi_runtime(root: &Path, installation: &WindowsMsiInstallation) -> io::Result<PathBuf> {
    let trust = scope_trust(installation.machine);
    if resolve_plain_storage_directory(&installation.install_location)?.0 != root {
        return Err(invalid_registration());
    }
    msi_runtime_for_version(root, trust, &installation.version)
}

fn msi_runtime_for_version(
    root: &Path,
    trust: InstallationTrust,
    installed_version: &str,
) -> io::Result<PathBuf> {
    let version = active_version(root, trust)?;
    if installed_version != format!("{}.{}.{}", version.major, version.minor, version.patch) {
        return Err(installation_not_ready());
    }
    let runtime = root.join("runtime").join(version.to_string());
    require_active_runtime(&runtime, trust)?;
    validate_runtime(&runtime, trust)
}

fn msi_entry(executable: &Path) -> io::Result<Option<(PathBuf, InstallationTrust)>> {
    let Some(parent) = executable.parent() else {
        return Ok(None);
    };
    let root = match runtime_root(parent) {
        Ok(root) => Some(root),
        Err(_) if has_name(parent, "bin") => parent.parent(),
        Err(_) => None,
    };
    let Some(root) = root else {
        return Ok(None);
    };
    let Some(installation) = msi_installation_at(root)? else {
        return Ok(None);
    };
    let (root, _) = resolve_plain_storage_directory(root)?;
    let trust = scope_trust(installation.machine);
    let runtime = active_msi_runtime(&root, &installation)?;
    trust.check_executable(executable)?;
    if executable.parent() != Some(runtime.as_path()) && !has_name(parent, "bin") {
        return Err(installation_not_ready());
    }
    Ok(Some((runtime, trust)))
}

/// Identifies a Windows entry served by a package manager and the MSI scope, when applicable.
pub fn windows_managed_installation(
    executable: &Path,
) -> io::Result<Option<(WindowsInstallChannel, Option<bool>)>> {
    if windows_current_store_runtime(executable)?.is_some() {
        return Ok(Some((WindowsInstallChannel::Msix, None)));
    }
    let executable = fs::canonicalize(executable)?;
    Ok(msi_entry(&executable)?.map(|(_, trust)| {
        (
            WindowsInstallChannel::Msi,
            Some(trust == InstallationTrust::Machine),
        )
    }))
}

/// Checks whether Windows reports any of the supplied installed executables in use.
#[allow(unsafe_code)]
pub fn windows_installed_executables_in_use(paths: &[PathBuf]) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
    };

    let paths: Vec<Vec<u16>> = paths
        .iter()
        .map(|path| path.as_os_str().encode_wide().chain([0]).collect())
        .collect();
    let filenames: Vec<_> = paths.iter().map(|path| path.as_ptr()).collect();
    let file_count = u32::try_from(filenames.len()).map_err(io::Error::other)?;
    let mut session = 0;
    let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: Both output buffers are writable and have the required size.
    let status = unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // SAFETY: The pointer array and its NUL-terminated filenames live through the call.
    let status = unsafe {
        RmRegisterResources(
            session,
            file_count,
            filenames.as_ptr(),
            0,
            null(),
            0,
            null(),
        )
    };
    let result = if status == ERROR_SUCCESS {
        let (mut needed, mut count, mut reboot) = (0, 0, 0);
        // SAFETY: The counts are writable and a zero-capacity query takes a null buffer.
        match unsafe { RmGetList(session, &mut needed, &mut count, null_mut(), &mut reboot) } {
            ERROR_SUCCESS => Ok(reboot != 0),
            ERROR_MORE_DATA => Ok(true),
            error => Err(io::Error::from_raw_os_error(error as i32)),
        }
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    };
    // SAFETY: This function owns the session, and all its queries have completed.
    unsafe { RmEndSession(session) };
    result
}

/// Finds running images from these paths and optionally requests normal Windows shutdown.
#[allow(unsafe_code)]
pub fn windows_manage_installed_executables(paths: &[PathBuf], close: bool) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
        RmShutdown, RmStartSession,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let canonical = paths
        .iter()
        .map(fs::canonicalize)
        .collect::<io::Result<Vec<_>>>()?;
    let mut sessions = [0; 2];
    let mut opened = 0;
    let outcome = (|| {
        for session in sessions.iter_mut().take(if close { 2 } else { 1 }) {
            let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
            // SAFETY: Both output buffers are writable with the sizes required by the API.
            let result = unsafe { RmStartSession(session, 0, key.as_mut_ptr()) };
            restart_manager_status(result)?;
            opened += 1;
        }
        let names: Vec<Vec<u16>> = paths
            .iter()
            .map(|path| path.as_os_str().encode_wide().chain([0]).collect())
            .collect();
        let names: Vec<_> = names.iter().map(|name| name.as_ptr()).collect();
        let count = u32::try_from(names.len()).map_err(io::Error::other)?;
        // SAFETY: The paths and the pointer array remain alive for this call.
        restart_manager_status(unsafe {
            RmRegisterResources(sessions[0], count, names.as_ptr(), 0, null(), 0, null())
        })?;
        let (mut needed, mut count, mut reboot) = (0, 0, 0);
        // SAFETY: The counts are writable and a zero-capacity query takes a null buffer.
        let result = unsafe {
            RmGetList(
                sessions[0],
                &mut needed,
                &mut count,
                null_mut(),
                &mut reboot,
            )
        };
        if result == ERROR_SUCCESS {
            return Ok(false);
        }
        if result != ERROR_MORE_DATA {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let mut entries = vec![RM_PROCESS_INFO::default(); (needed as usize).min(4096)];
        count = entries.len() as u32;
        // SAFETY: The process array has exactly the capacity passed to the API.
        restart_manager_status(unsafe {
            RmGetList(
                sessions[0],
                &mut needed,
                &mut count,
                entries.as_mut_ptr(),
                &mut reboot,
            )
        })?;
        let processes: Vec<_> = entries[..count as usize]
            .iter()
            .filter_map(|entry| {
                // SAFETY: A non-null return is a newly owned process query handle.
                let handle = unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        entry.Process.dwProcessId,
                    )
                };
                if handle.is_null() {
                    return None;
                }
                // SAFETY: Ownership of the non-null handle transfers here.
                let process = unsafe { OwnedHandle::from_raw_handle(handle) };
                let image = crate::windows::executable_path(process.as_raw_handle()).ok()?;
                let image = fs::canonicalize(image).ok()?;
                canonical.contains(&image).then_some(entry.Process)
            })
            .collect();
        if close && !processes.is_empty() {
            // SAFETY: The process identities from Restart Manager have stable storage until the call returns.
            restart_manager_status(unsafe {
                RmRegisterResources(
                    sessions[1],
                    0,
                    null(),
                    processes.len() as u32,
                    processes.as_ptr(),
                    0,
                    null(),
                )
            })?;
            // SAFETY: This session contains only the matched processes. Zero flags requests a normal shutdown.
            restart_manager_status(unsafe { RmShutdown(sessions[1], 0, None) })?;
        }
        Ok(!processes.is_empty())
    })();
    for session in sessions.into_iter().take(opened) {
        // SAFETY: Only successfully opened sessions are released here.
        unsafe { RmEndSession(session) };
    }
    outcome
}

fn restart_manager_status(code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// Holds a shared lease for a running installed Core. Scratch and sibling builds have no lease.
pub fn hold_windows_installation(executable: &Path) -> io::Result<Option<File>> {
    if windows_current_store_runtime(executable)?.is_some() {
        // The Windows package owns these immutable files and their update lifetime.
        return Ok(None);
    }
    // Windows reports the spelling used at launch, which can include a short name or junction.
    let executable = fs::canonicalize(executable)?;
    if !executable
        .parent()
        .is_some_and(|runtime| runtime_root(runtime).is_ok())
    {
        return Ok(None);
    }
    let runtime = windows_installation_runtime(&executable)?;
    let root = runtime_root(&runtime)?;
    let trust = installation_trust(root)?;
    if trust == InstallationTrust::Machine {
        trust.check_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    }
    let manifest = lease_runtime(&runtime, false, trust)?;
    require_active_runtime(&runtime, trust)?;
    if root.join(WINDOWS_INNO_UNINSTALL_REQUEST).try_exists()?
        && let Some(watch) = inno_uninstall_watch(root, trust)?
        && watch.requested()?
    {
        return Err(installation_not_ready());
    }
    Ok(Some(manifest))
}

/// Observes a shutdown request in an authenticated Inno installation root.
pub struct WindowsInnoUninstallWatch {
    request: PathBuf,
    trust: InstallationTrust,
}

impl WindowsInnoUninstallWatch {
    /// A protected file is a live request only while the uninstaller holds its lock.
    pub fn requested(&self) -> io::Result<bool> {
        if !self.request.try_exists()? {
            return Ok(false);
        }
        let file = match self.trust.open_uninstall_request(&self.request) {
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

/// Creates a monitor only for the Inno installation owning this executable.
pub fn windows_inno_uninstall_watch(
    executable: &Path,
) -> io::Result<Option<WindowsInnoUninstallWatch>> {
    let runtime = windows_installation_runtime(executable)?;
    let root = runtime_root(&runtime)?;
    inno_uninstall_watch(root, installation_trust(root)?)
}

/// Waits for a verified installer to request that an installed component exit.
pub async fn wait_for_windows_inno_shutdown() {
    let watch = std::env::current_exe().and_then(|executable| {
        if executable
            .parent()
            .is_some_and(|directory| has_name(directory, "bin"))
        {
            return windows_installation_core(&executable)?
                .map(|core| windows_inno_uninstall_watch(&core))
                .transpose()
                .map(Option::flatten);
        }
        windows_inno_uninstall_watch(&executable)
    });
    let Ok(Some(watch)) = watch else {
        return std::future::pending().await;
    };
    while !matches!(watch.requested(), Ok(true)) {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

fn inno_uninstall_watch(
    root: &Path,
    trust: InstallationTrust,
) -> io::Result<Option<WindowsInnoUninstallWatch>> {
    match owned_installation_root(trust) {
        Ok(owned_root) if owned_root == root && msi_installation_at(root)?.is_none() => {
            Ok(Some(WindowsInnoUninstallWatch {
                request: root.join(WINDOWS_INNO_UNINSTALL_REQUEST),
                trust,
            }))
        }
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn lease_runtime(runtime: &Path, exclusive: bool, trust: InstallationTrust) -> io::Result<File> {
    let manifest = trust.open_manifest(&runtime.join(PRODUCT_PAYLOAD_MANIFEST_NAME))?;
    lock_file_byte(&manifest, MANIFEST_LEASE_OFFSET, exclusive)?;
    Ok(manifest)
}

/// Resolves a member of the current versioned Windows runtime through trusted paths.
pub fn windows_installation_runtime(executable: &Path) -> io::Result<PathBuf> {
    if let Some(runtime) = windows_current_store_runtime(executable)? {
        return Ok(runtime);
    }
    let parent = executable.parent().ok_or_else(invalid_registration)?;
    let (runtime, _) = resolve_plain_storage_directory(parent)?;
    if !is_versioned_runtime(&runtime) {
        return Err(invalid_registration());
    }
    if let Some((selected, _)) =
        msi_entry(&runtime.join(executable.file_name().ok_or_else(invalid_registration)?))?
        && selected != runtime
    {
        return Err(installation_not_ready());
    }
    validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    Ok(runtime)
}

/// Finds Core for an official entry point in a protected Windows installation.
pub fn windows_installation_core(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    windows_installation_entry_runtime(entry_point)?
        .map(|(runtime, trust)| runtime_executable(&runtime, trust, CORE_EXECUTABLE_NAME))
        .transpose()
}

/// Finds Updater for the official GUI or stable CLI in a protected Windows installation.
pub fn windows_installation_updater(entry_point: &Path) -> io::Result<Option<PathBuf>> {
    windows_installation_entry_runtime(entry_point)?
        .map(|(runtime, trust)| {
            runtime_executable(&runtime, trust, WINDOWS_UPDATER_EXECUTABLE_NAME)
        })
        .transpose()
}

fn windows_installation_entry_runtime(
    entry_point: &Path,
) -> io::Result<Option<(PathBuf, InstallationTrust)>> {
    let Some(directory) = entry_point.parent() else {
        return Ok(None);
    };
    let runtime = if (has_name(entry_point, WINDOWS_GUI_EXECUTABLE_NAME)
        || has_name(entry_point, CORE_EXECUTABLE_NAME))
        && is_versioned_runtime(directory)
    {
        require_active_runtime(directory, installation_trust(runtime_root(directory)?)?)?;
        directory.to_path_buf()
    } else if has_name(entry_point, WINDOWS_CLI_EXECUTABLE_NAME)
        && has_name(directory, "bin")
        && let Some(root) = directory.parent()
    {
        let versions = root.join("runtime");
        match fs::symlink_metadata(&versions) {
            Ok(_) => {
                let trust = installation_trust(root)?;
                require_no_scope_transition(root)?;
                scope_destination::require_committed_scope_destination(root, trust)?;
                let version = active_version(root, trust)?;
                versions.join(version.to_string())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    } else {
        return Ok(None);
    };
    // Validate the unnormalized paths so a reparse point cannot redirect either role.
    let trust = installation_trust(runtime_root(&runtime)?)?;
    trust.check_executable(entry_point)?;
    let runtime = validate_runtime(&runtime, trust)?;
    Ok(Some((runtime, trust)))
}

/// Finds the single unconflicted Inno Core for an external same-user client.
pub fn windows_inno_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    let user = installed_inno_runtime(InstallationTrust::User)?;
    let machine = installed_inno_runtime(InstallationTrust::Machine)?;
    let (runtime, trust) = match (user, machine) {
        (None, None) => return Ok(None),
        (Some(runtime), None) => (runtime, InstallationTrust::User),
        (None, Some(runtime)) => (runtime, InstallationTrust::Machine),
        (Some(_), Some(_)) => return Err(other_registration_owner()),
    };
    windows_require_clear_installation(WindowsInstallChannel::Inno, None, false)?;
    check_windows_core_registration(config, &runtime)?;
    // An elevated caller must not load executables that a standard process can change.
    if trust == InstallationTrust::User && crate::windows_process_is_elevated()? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    runtime_executable(&runtime, trust, CORE_EXECUTABLE_NAME).map(Some)
}

fn installed_inno_runtime(trust: InstallationTrust) -> io::Result<Option<PathBuf>> {
    let registry = crate::windows_install_conflicts::inno_updater_registration(
        trust == InstallationTrust::Machine,
    )?;
    let locator = match owned_installation_root(trust) {
        Ok(root) => Some(root),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let (root, location, version) = match (locator, registry) {
        (None, None) => return Ok(None),
        (Some(root), Some((location, version))) => (root, location, version),
        _ => return Err(installation_not_ready()),
    };
    inno_runtime_from_registration(&root, &location, &version, trust).map(Some)
}

fn inno_runtime_from_registration(
    root: &Path,
    location: &Path,
    version: &str,
    trust: InstallationTrust,
) -> io::Result<PathBuf> {
    if resolve_plain_storage_directory(location)?.0 != root || msi_installation_at(root)?.is_some()
    {
        return Err(invalid_registration());
    }
    let version = parse_version(version)?;
    let runtime = root.join("runtime").join(version.to_string());
    require_active_runtime(&runtime, trust)?;
    validate_runtime(&runtime, trust)
}

/// Finds the active machine Core from a protected registration for an earlier runtime.
pub fn windows_retired_machine_installation_core(
    config: &DataConfig,
) -> io::Result<Option<PathBuf>> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let previous = read_runtime_directory(&file)?;
    let Ok(root) = runtime_root(&previous) else {
        return Ok(None);
    };
    if installation_trust(root)? != InstallationTrust::Machine {
        return Ok(None);
    }
    let version = active_version(root, InstallationTrust::Machine)?;
    let selected = root.join("runtime").join(version.to_string());
    if !superseded_machine_runtime(&previous, &selected)? {
        return Ok(None);
    }
    runtime_executable(&selected, InstallationTrust::Machine, CORE_EXECUTABLE_NAME).map(Some)
}

/// Checks the machine Updater and all app-local DLLs before Windows loads the executable.
pub fn windows_machine_runtime_updater(runtime: &Path) -> io::Result<PathBuf> {
    runtime_executable(
        runtime,
        InstallationTrust::Machine,
        WINDOWS_UPDATER_EXECUTABLE_NAME,
    )
}

fn runtime_executable(runtime: &Path, trust: InstallationTrust, name: &str) -> io::Result<PathBuf> {
    let executable = runtime.join(name);
    trust.check_executable(&executable)?;
    if trust != InstallationTrust::Machine {
        return Ok(executable);
    }
    if installation_trust(runtime_root(runtime)?)? != trust {
        return Err(invalid_registration());
    }
    path_version(runtime)?;
    trust.check_executable(&runtime.join(WINDOWS_CRT_FILE))?;
    for entry in fs::read_dir(runtime)? {
        let path = entry?.path();
        if !path
            .extension()
            .is_some_and(|name| name.eq_ignore_ascii_case("dll"))
        {
            continue;
        }
        if !WINDOWS_PRODUCT_SIDECARS
            .iter()
            .any(|name| has_name(&path, name))
        {
            return Err(invalid_registration());
        }
        trust.check_executable(&path)?;
    }
    Ok(executable)
}

fn validate_runtime(runtime: &Path, trust: InstallationTrust) -> io::Result<PathBuf> {
    trust.check_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
    resolve_plain_storage_directory(runtime).map(|(runtime, _)| runtime)
}

fn runtime_root(runtime: &Path) -> io::Result<&Path> {
    runtime
        .parent()
        .filter(|versions| has_name(versions, "runtime"))
        .and_then(Path::parent)
        .ok_or_else(invalid_registration)
}

fn require_active_runtime(runtime: &Path, trust: InstallationTrust) -> io::Result<()> {
    let root = runtime_root(runtime)?;
    require_installation_not_in_maintenance(root, trust)?;
    let version = active_version(root, trust)?;
    if runtime.file_name().and_then(|name| name.to_str()) != Some(version.to_string().as_str()) {
        return Err(installation_not_ready());
    }
    Ok(())
}

pub(crate) fn require_installation_not_in_maintenance(
    root: &Path,
    trust: InstallationTrust,
) -> io::Result<()> {
    require_no_update_intent(root)?;
    require_no_scope_transition(root)?;
    scope_destination::require_committed_scope_destination(root, trust)
}

fn active_version(root: &Path, trust: InstallationTrust) -> io::Result<Version> {
    read_active_version(&trust.open_record(&root.join(WINDOWS_ACTIVE_RUNTIME_RECORD))?)
}

fn require_no_update_intent(root: &Path) -> io::Result<()> {
    require_no_maintenance_record(root, WINDOWS_UPDATE_INTENT_RECORD)
}

fn require_no_scope_transition(root: &Path) -> io::Result<()> {
    require_no_maintenance_record(root, WINDOWS_SCOPE_TRANSITION_RECORD)
}

fn require_no_maintenance_record(root: &Path, name: &str) -> io::Result<()> {
    match fs::symlink_metadata(root.join(name)) {
        Ok(_) => Err(installation_not_ready()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn check_registered_runtime_is_active(runtime: &Path) -> io::Result<()> {
    if let Ok(root) = runtime_root(runtime) {
        let trust = installation_trust(root)?;
        require_active_runtime(runtime, trust)?;
        if trust == InstallationTrust::Machine {
            trust.check_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
        }
    }
    Ok(())
}

fn installation_not_ready() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "Windows product runtime is inactive or undergoing an update",
    )
}

fn parse_version(version: &str) -> io::Result<Version> {
    if !(5..=MAX_VERSION_BYTES).contains(&version.len()) {
        return Err(invalid_registration());
    }
    Version::parse(version)
        .ok()
        .filter(|parsed| parsed.build.is_empty() && parsed.to_string() == version)
        .ok_or_else(invalid_registration)
}

fn read_active_version(file: &File) -> io::Result<Version> {
    let mut bytes = Vec::new();
    file.take((MAX_VERSION_BYTES + 2) as u64)
        .read_to_end(&mut bytes)?;
    let version = bytes
        .strip_suffix(b"\n")
        .and_then(|version| std::str::from_utf8(version).ok())
        .ok_or_else(invalid_registration)?;
    parse_version(version)
}

fn is_versioned_runtime(directory: &Path) -> bool {
    has_name(directory, env!("CARGO_PKG_VERSION")) && runtime_root(directory).is_ok()
}

fn has_name(path: &Path, name: &str) -> bool {
    path.file_name()
        .and_then(|part| part.to_str())
        .is_some_and(|part| part.eq_ignore_ascii_case(name))
}

/// Exclusive access to an installed Windows source while preparing a scope change.
/// The caller verifies the signed payload and coordinates destination activation.
pub struct WindowsScopeTransitionSource {
    root: PathBuf,
    runtime: PathBuf,
    trust: InstallationTrust,
    source_version: Version,
    _lease: File,
    _instance: Option<DaemonInstance>,
}

impl WindowsScopeTransitionSource {
    /// Acquires an installed source version in the selected fixed scope.
    pub fn acquire(machine: bool, version: &str) -> io::Result<Self> {
        let (root, trust) = if machine {
            if !crate::windows_process_is_elevated()? {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            (
                windows_machine_installation_root()?,
                InstallationTrust::Machine,
            )
        } else {
            (
                windows_current_user_installation_root()?,
                InstallationTrust::User,
            )
        };
        let version = parse_version(version)?;
        let executable = root
            .join("runtime")
            .join(version.to_string())
            .join(WINDOWS_UPDATER_EXECUTABLE_NAME);
        Self::acquire_at(&executable, root, trust)
    }

    fn acquire_at(executable: &Path, root: PathBuf, trust: InstallationTrust) -> io::Result<Self> {
        if !has_name(executable, WINDOWS_UPDATER_EXECUTABLE_NAME) {
            return Err(invalid_registration());
        }
        trust.check_executable(executable)?;
        let runtime = windows_installation_runtime(executable)?;
        let source_version = path_version(&runtime)?;
        if runtime_root(&runtime)? != root {
            return Err(invalid_registration());
        }
        trust.check_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
        let lease = lease_runtime(&runtime, true, trust)?;
        require_no_update_intent(&root)?;
        match active_version(&root, trust) {
            Ok(version) if version == source_version => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                trust.open_record(&root.join(WINDOWS_SCOPE_TRANSITION_RECORD))?;
            }
            Err(error) => return Err(error),
            _ => return Err(installation_not_ready()),
        }
        let instance = maintenance_instance(trust)?;
        Ok(Self {
            root,
            runtime,
            trust,
            source_version,
            _lease: lease,
            _instance: instance,
        })
    }

    /// The retained installed source, opened before verifying its signed payload.
    #[must_use]
    pub fn runtime(&self) -> &Path {
        &self.runtime
    }

    /// Persists the exact conversion intent and prevents normal launch or updates.
    pub fn fence(&self, intent: &[u8]) -> io::Result<()> {
        validate_maintenance_intent(intent)?;
        let path = self.root.join(WINDOWS_SCOPE_TRANSITION_RECORD);
        match self.trust.open_record(&path) {
            Ok(file) => {
                require_maintenance_intent(&file, intent)?;
                sync_directory(&self.root)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.require_source_activation()?;
                publish_owned_record(&path, intent, None, self.trust)
            }
            Err(error) => Err(error),
        }
    }

    /// Reopens the source after the coordinator has rolled back the inactive destination.
    pub fn restore(&self, expected_intent: &[u8]) -> io::Result<()> {
        self.require_source_activation()?;
        remove_maintenance_intent(
            &self.root,
            WINDOWS_SCOPE_TRANSITION_RECORD,
            expected_intent,
            self.trust,
        )
    }

    /// Retires the source activation at the conversion commit point, retaining the intent for recovery.
    pub fn retire(&self, expected_intent: &[u8]) -> io::Result<()> {
        validate_maintenance_intent(expected_intent)?;
        let intent = self
            .trust
            .open_record(&self.root.join(WINDOWS_SCOPE_TRANSITION_RECORD))?;
        require_maintenance_intent(&intent, expected_intent)?;
        remove_maintenance_intent(
            &self.root,
            WINDOWS_ACTIVE_RUNTIME_RECORD,
            format!("{}\n", self.source_version).as_bytes(),
            self.trust,
        )
    }

    /// Identifies the durable source state for this exact conversion plan.
    pub fn phase(&self, expected_intent: &[u8]) -> io::Result<&'static str> {
        validate_maintenance_intent(expected_intent)?;
        match self
            .trust
            .open_record(&self.root.join(WINDOWS_SCOPE_TRANSITION_RECORD))
        {
            Ok(file) => require_maintenance_intent(&file, expected_intent)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.require_source_activation()?;
                return Ok("active");
            }
            Err(error) => return Err(error),
        }
        match active_version(&self.root, self.trust) {
            Ok(version) if version == self.source_version => Ok("fenced"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok("retired"),
            Err(error) => Err(error),
            _ => Err(installation_not_ready()),
        }
    }

    fn require_source_activation(&self) -> io::Result<()> {
        if active_version(&self.root, self.trust)? != self.source_version {
            return Err(installation_not_ready());
        }
        Ok(())
    }
}

fn maintenance_instance(trust: InstallationTrust) -> io::Result<Option<DaemonInstance>> {
    if trust == InstallationTrust::Machine {
        return Ok(None);
    }
    DaemonInstance::acquire(&IpcConfig::default())
        .map(Some)
        .map_err(|error| match error {
            BindError::AlreadyRunning => installation_not_ready(),
            BindError::Io(error) => error,
        })
}

fn validate_maintenance_intent(intent: &[u8]) -> io::Result<()> {
    if intent.is_empty() || intent.len() > MAX_INTENT_BYTES {
        return Err(invalid_registration());
    }
    Ok(())
}

fn require_maintenance_intent(file: &File, expected: &[u8]) -> io::Result<()> {
    let mut bytes = Vec::new();
    file.take((expected.len() + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes != expected {
        return Err(invalid_registration());
    }
    Ok(())
}

/// An account-owned registration awaiting a verified transfer from a retired Windows scope.
pub struct WindowsScopeRegistrationTransfer {
    registration: PathBuf,
    registration_identity: WindowsFileIdentity,
    source_runtime: PathBuf,
    destination_runtime: PathBuf,
    source_trust: InstallationTrust,
    intent: Vec<u8>,
    _instance: DaemonInstance,
}

impl WindowsScopeRegistrationTransfer {
    /// Acquires the calling account's registration, only when a different scope has retired.
    pub fn acquire(config: &DataConfig, destination_runtime: &Path) -> io::Result<Option<Self>> {
        let registration = core_installation_registration(config)?;
        let file = match open_registration(&registration) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let WindowsRegistration::Runtime(source_runtime) = read_windows_core_registration(&file)?
        else {
            return Ok(None);
        };
        if source_runtime == destination_runtime {
            return Ok(None);
        }
        let Ok(source_root) = runtime_root(&source_runtime) else {
            return Ok(None);
        };
        if msi_installation_at(source_root)?.is_some() {
            return Ok(None);
        }
        let destination_root = runtime_root(destination_runtime)?;
        let source_trust = match installation_trust(source_root) {
            Ok(trust) => trust,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let destination_trust = installation_trust(destination_root)?;
        if source_trust == destination_trust {
            return Ok(None);
        }
        let intent_path = source_root.join(WINDOWS_SCOPE_TRANSITION_RECORD);
        let intent = match source_trust.open_record(&intent_path) {
            Ok(intent) => intent,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if crate::windows_process_is_elevated()? {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let expected_user_root = windows_current_user_installation_root()?;
        let user_root = if source_trust == InstallationTrust::User {
            source_root
        } else {
            destination_root
        };
        if user_root != expected_user_root
            || validate_runtime(&source_runtime, source_trust)? != source_runtime
            || validate_runtime(destination_runtime, destination_trust)? != destination_runtime
        {
            return Err(invalid_registration());
        }
        let instance =
            maintenance_instance(InstallationTrust::User)?.ok_or_else(invalid_registration)?;
        require_no_maintenance_record(source_root, WINDOWS_ACTIVE_RUNTIME_RECORD)?;
        require_active_runtime(destination_runtime, destination_trust)?;
        let mut bytes = Vec::new();
        intent
            .take((MAX_INTENT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        validate_maintenance_intent(&bytes)?;
        Ok(Some(Self {
            registration,
            registration_identity: file_identity_from_file(&file)?,
            source_runtime,
            destination_runtime: destination_runtime.to_path_buf(),
            source_trust,
            intent: bytes,
            _instance: instance,
        }))
    }

    /// The still-retained source whose signed runtime must be checked by Updater.
    #[must_use]
    pub fn source_runtime(&self) -> &Path {
        &self.source_runtime
    }

    /// Whether the trusted source belonged to the all-users installation.
    #[must_use]
    pub fn source_is_machine(&self) -> bool {
        self.source_trust == InstallationTrust::Machine
    }

    /// The immutable plan that authorized retirement of the source scope.
    #[must_use]
    pub fn intent(&self) -> &[u8] {
        &self.intent
    }

    /// Atomically transfers this account's registration after Updater verifies both payloads.
    pub fn publish(self) -> io::Result<()> {
        let source_root = runtime_root(&self.source_runtime)?;
        let intent = self
            .source_trust
            .open_record(&source_root.join(WINDOWS_SCOPE_TRANSITION_RECORD))?;
        require_maintenance_intent(&intent, &self.intent)?;
        require_no_maintenance_record(source_root, WINDOWS_ACTIVE_RUNTIME_RECORD)?;
        let destination_trust = installation_trust(runtime_root(&self.destination_runtime)?)?;
        require_active_runtime(&self.destination_runtime, destination_trust)?;
        let line = registration_line(&self.destination_runtime)?;
        publish_owned_record(
            &self.registration,
            line.as_bytes(),
            Some(self.registration_identity),
            InstallationTrust::User,
        )
    }
}

fn remove_maintenance_intent(
    root: &Path,
    file_name: &str,
    expected: &[u8],
    trust: InstallationTrust,
) -> io::Result<()> {
    validate_maintenance_intent(expected)?;
    let file = match trust.open_record_for_removal(&root.join(file_name)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return sync_directory(root),
        Err(error) => return Err(error),
    };
    require_maintenance_intent(&file, expected)?;
    delete_open_file(file)?;
    sync_directory(root)
}

/// Holds both version leases during activation and an account instance lock for user installs.
/// Updater is responsible for verifying the signed payloads and exact update intent.
pub struct WindowsInstallationUpdate {
    trust: InstallationTrust,
    root: PathBuf,
    source: PathBuf,
    target: PathBuf,
    target_version: Version,
    _source_lease: File,
    _instance: Option<DaemonInstance>,
    target_lease: Option<File>,
}

impl WindowsInstallationUpdate {
    /// Starts or resumes a same-root update from the current user's installed Updater.
    pub fn acquire(executable: &Path, target_version: &str) -> io::Result<Self> {
        Self::acquire_at(
            executable,
            target_version,
            windows_current_user_installation_root()?,
        )
    }

    /// Starts or resumes protected Program Files activation without locking an account store.
    pub fn acquire_machine(executable: &Path, target_version: &str) -> io::Result<Self> {
        Self::acquire_scoped(
            executable,
            target_version,
            windows_machine_installation_root()?,
            InstallationTrust::Machine,
        )
    }

    fn acquire_at(executable: &Path, target_version: &str, root: PathBuf) -> io::Result<Self> {
        Self::acquire_scoped(executable, target_version, root, InstallationTrust::User)
    }

    fn acquire_scoped(
        executable: &Path,
        target_version: &str,
        root: PathBuf,
        trust: InstallationTrust,
    ) -> io::Result<Self> {
        if !has_name(executable, WINDOWS_UPDATER_EXECUTABLE_NAME)
            || target_version.eq_ignore_ascii_case(env!("CARGO_PKG_VERSION"))
        {
            return Err(invalid_registration());
        }
        let target_version = parse_version(target_version)?;
        let source_version = parse_version(env!("CARGO_PKG_VERSION"))?;
        if !target_version.cmp_precedence(&source_version).is_gt() {
            return Err(invalid_registration());
        }
        trust.check_executable(executable)?;
        let source = windows_installation_runtime(executable)?;
        if runtime_root(&source)? != root {
            return Err(invalid_registration());
        }
        trust.check_executable(&source.join(CORE_EXECUTABLE_NAME))?;
        let source_lease = lease_runtime(&source, true, trust)?;
        require_no_scope_transition(&root)?;
        let active = active_version(&root, trust)?;
        if active == target_version {
            trust.open_record(&root.join(WINDOWS_UPDATE_INTENT_RECORD))?;
        } else if active != source_version {
            return Err(installation_not_ready());
        }
        let target = source
            .parent()
            .ok_or_else(invalid_registration)?
            .join(target_version.to_string());
        let instance = maintenance_instance(trust)?;
        Ok(Self {
            trust,
            root,
            source,
            target,
            target_version,
            _source_lease: source_lease,
            _instance: instance,
            target_lease: None,
        })
    }

    /// Returns the exact target directory, derived from the verified installer version.
    #[must_use]
    pub fn target_runtime(&self) -> &Path {
        &self.target
    }

    /// Acquires the target lease after setup finishes, before final payload verification.
    pub fn lock_target(&mut self) -> io::Result<()> {
        self.trust
            .open_record(&self.root.join(WINDOWS_UPDATE_INTENT_RECORD))?;
        if self.target_lease.is_some() {
            return Ok(());
        }
        if validate_runtime(&self.target, self.trust)? != self.target {
            return Err(invalid_registration());
        }
        self.target_lease = Some(lease_runtime(&self.target, true, self.trust)?);
        Ok(())
    }

    /// Replaces only this user's source registration. Uninitialized users stay unregistered.
    pub fn publish_core_registration(&self, config: &DataConfig) -> io::Result<()> {
        if self.trust == InstallationTrust::Machine {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "machine maintenance must leave user registrations to each account",
            ));
        }
        self.require_target_lease()?;
        open_registration(&self.root.join(WINDOWS_UPDATE_INTENT_RECORD))?;
        let path = core_installation_registration(config)?;
        let file = match open_registration(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let registered = registered_runtime(&file)?;
        if registered == self.target {
            return sync_directory(path.parent().ok_or_else(invalid_registration)?);
        }
        if registered != self.source {
            return Err(other_registration_owner());
        }
        let identity = file_identity_from_file(&file)?;
        drop(file);
        let line = registration_line(&self.target)?;
        publish_owned_record(&path, line.as_bytes(), Some(identity), self.trust)
    }

    /// Publishes the fully verified target as the sole active version under both leases.
    pub fn activate(&self) -> io::Result<()> {
        self.require_target_lease()?;
        self.trust
            .open_record(&self.root.join(WINDOWS_UPDATE_INTENT_RECORD))?;
        let path = self.root.join(WINDOWS_ACTIVE_RUNTIME_RECORD);
        let file = self.trust.open_record(&path)?;
        let active = read_active_version(&file)?;
        if active == self.target_version {
            return sync_directory(&self.root);
        }
        if active.to_string() != env!("CARGO_PKG_VERSION") {
            return Err(installation_not_ready());
        }
        let identity = file_identity_from_file(&file)?;
        drop(file);
        publish_owned_record(
            &path,
            format!("{}\n", self.target_version).as_bytes(),
            Some(identity),
            self.trust,
        )
    }

    /// Ends maintenance by removing the exact update intent after the target is active.
    pub fn finish(&self, expected_intent: &[u8]) -> io::Result<()> {
        self.require_target_lease()?;
        if active_version(&self.root, self.trust)? != self.target_version {
            return Err(installation_not_ready());
        }
        remove_maintenance_intent(
            &self.root,
            WINDOWS_UPDATE_INTENT_RECORD,
            expected_intent,
            self.trust,
        )
    }

    fn require_target_lease(&self) -> io::Result<()> {
        if self.target_lease.is_none() {
            return Err(installation_not_ready());
        }
        Ok(())
    }
}

enum RegistrationState {
    Missing,
    Current,
    Retired { identity: WindowsFileIdentity },
}

const STORE_REGISTRATION_PREFIX: &str = "msix:";

pub(super) enum WindowsRegistration {
    Runtime(PathBuf),
    Store,
}

pub(super) fn read_windows_core_registration(file: &File) -> io::Result<WindowsRegistration> {
    let mut record = Vec::new();
    file.take((super::MAX_RUNTIME_PATH_BYTES + 2) as u64)
        .read_to_end(&mut record)?;
    parse_windows_core_registration(&record, windows_store_package_family())
}

fn parse_windows_core_registration(
    record: &[u8],
    approved_family: Option<&str>,
) -> io::Result<WindowsRegistration> {
    if let Some(family) = record.strip_prefix(STORE_REGISTRATION_PREFIX.as_bytes()) {
        let family = std::str::from_utf8(family).map_err(|_| invalid_registration())?;
        let approved = approved_family.ok_or_else(invalid_registration)?;
        if family.strip_suffix('\n') != Some(approved) {
            return Err(invalid_registration());
        }
        return Ok(WindowsRegistration::Store);
    }
    parse_runtime_directory(record).map(WindowsRegistration::Runtime)
}

/// Checks whether the same account has previously initialized its product Store package.
pub fn windows_store_core_is_registered(config: &DataConfig) -> io::Result<bool> {
    let file = match open_registration(&core_installation_registration(config)?) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(matches!(
        read_windows_core_registration(&file)?,
        WindowsRegistration::Store
    ))
}

/// Finds the single unconflicted MSI Core for an external same-user client.
pub fn windows_msi_core_executable(config: &DataConfig) -> io::Result<Option<PathBuf>> {
    let installed = windows_msi_installs()?;
    let installation = match installed.as_slice() {
        [] => return Ok(None),
        [installation] => installation,
        _ => return Err(other_registration_owner()),
    };
    let root = resolve_plain_storage_directory(&installation.install_location)?.0;
    let trust = scope_trust(installation.machine);
    windows_require_clear_installation(
        WindowsInstallChannel::Msi,
        Some(installation.machine),
        false,
    )?;
    let runtime = active_msi_runtime(&root, installation)?;
    check_windows_core_registration(config, &runtime)?;
    if trust == InstallationTrust::User && crate::windows_process_is_elevated()? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    runtime_executable(&runtime, trust, CORE_EXECUTABLE_NAME).map(Some)
}

fn confirmed_absent_runtime(path: &Path) -> io::Result<bool> {
    use std::path::{Component, Prefix};

    if !matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    ) {
        return Err(invalid_registration());
    }
    runtime_root(path)?;
    path_version(path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // Check the nearest surviving ancestor, so a missing runtime below a
    // reparse point can't be mistaken for a verified retired installation.
    for ancestor in path.ancestors().skip(1) {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => {
                resolve_plain_storage_directory(ancestor)?;
                InstallationTrust::User
                    .validate_parent(&ancestor.join(super::REGISTRATION_FILE))?;
                return Ok(true);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Err(invalid_registration())
}

fn selected_channel(runtime: &Path) -> io::Result<Option<(WindowsInstallChannel, Option<bool>)>> {
    if windows_in_store_package()? {
        let packaged = windows_current_store_runtime(&std::env::current_exe()?)?;
        if packaged.as_deref() != Some(runtime) {
            return Err(invalid_registration());
        }
        return Ok(Some((WindowsInstallChannel::Msix, None)));
    }
    let Ok(root) = runtime_root(runtime) else {
        return Ok(None);
    };
    if let Some(installation) = msi_installation_at(root)? {
        if active_msi_runtime(root, &installation)? != runtime {
            return Err(installation_not_ready());
        }
        return Ok(Some((
            WindowsInstallChannel::Msi,
            Some(installation.machine),
        )));
    }
    let trust = installation_trust(root)?;
    Ok(Some((
        WindowsInstallChannel::Inno,
        Some(trust == InstallationTrust::Machine),
    )))
}

fn inspect_registration(config: &DataConfig, runtime: &Path) -> io::Result<RegistrationState> {
    let registration = core_installation_registration(config)?;
    let selected = selected_channel(runtime)?;
    if let Some((channel @ (WindowsInstallChannel::Msi | WindowsInstallChannel::Msix), machine)) =
        selected
    {
        windows_require_clear_installation(channel, machine, false)?;
    }
    match open_registration(&registration) {
        Ok(file) => {
            let retired = match read_windows_core_registration(&file)? {
                WindowsRegistration::Store => {
                    if matches!(selected, Some((WindowsInstallChannel::Msix, _))) {
                        return Ok(RegistrationState::Current);
                    }
                    windows_store_registered_package_names()?.is_empty()
                }
                WindowsRegistration::Runtime(stored) => {
                    match validate_runtime(&stored, InstallationTrust::User) {
                        Ok(registered) if registered == runtime => {
                            return Ok(RegistrationState::Current);
                        }
                        Ok(registered) if stored == registered => {
                            superseded_machine_runtime(&registered, runtime)?
                        }
                        Ok(_) => false,
                        Err(_) if selected.is_some() => {
                            if matches!(selected, Some((WindowsInstallChannel::Msi, _)))
                                && stored.parent() == runtime.parent()
                                && path_version(&stored)? >= path_version(runtime)?
                            {
                                return Err(other_registration_owner());
                            }
                            confirmed_absent_runtime(&stored)?
                        }
                        Err(error) => return Err(error),
                    }
                }
            };
            if retired && let Some((channel, machine)) = selected {
                windows_require_clear_installation(channel, machine, false)?;
                return Ok(RegistrationState::Retired {
                    identity: file_identity_from_file(&file)?,
                });
            }
            Err(other_registration_owner())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(RegistrationState::Missing),
        Err(error) => Err(error),
    }
}

fn superseded_machine_runtime(previous: &Path, selected: &Path) -> io::Result<bool> {
    let Ok(root) = runtime_root(selected) else {
        return Ok(false);
    };
    if previous.parent() != selected.parent()
        || installation_trust(root)? != InstallationTrust::Machine
    {
        return Ok(false);
    }
    let previous_version = path_version(previous)?;
    let selected_version = path_version(selected)?;
    if !previous_version.cmp_precedence(&selected_version).is_lt() {
        return Ok(false);
    }
    require_active_runtime(selected, InstallationTrust::Machine)?;
    validate_runtime(selected, InstallationTrust::Machine)?;
    if validate_runtime(previous, InstallationTrust::Machine)? != previous {
        return Ok(false);
    }
    InstallationTrust::Machine.open_manifest(&previous.join(PRODUCT_PAYLOAD_MANIFEST_NAME))?;
    Ok(true)
}

fn path_version(runtime: &Path) -> io::Result<Version> {
    parse_version(
        runtime
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(invalid_registration)?,
    )
}

/// Checks whether the selected runtime already owns this user's registration.
/// A verified newer machine install can initialize and take ownership under this user's Core.
pub fn check_windows_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<bool> {
    Ok(matches!(
        inspect_registration(config, runtime)?,
        RegistrationState::Current
    ))
}

/// Publishes a registration after Core has completed startup checks under its instance lock.
pub fn publish_windows_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<()> {
    let line = if windows_in_store_package()? {
        let family = windows_store_package_family().ok_or_else(invalid_registration)?;
        format!("{STORE_REGISTRATION_PREFIX}{family}\n")
    } else {
        validate_core_executable(&runtime.join(CORE_EXECUTABLE_NAME))?;
        registration_line(runtime)?
    };
    let registration = core_installation_registration(config)?;
    let previous = match inspect_registration(config, runtime)? {
        RegistrationState::Missing => None,
        RegistrationState::Current => return Ok(()),
        RegistrationState::Retired { identity } => Some(identity),
    };
    publish_owned_record(
        &registration,
        line.as_bytes(),
        previous,
        InstallationTrust::User,
    )
}

fn registration_line(runtime: &Path) -> io::Result<String> {
    let line = format!("{}\n", runtime.to_str().ok_or_else(invalid_registration)?);
    parse_runtime_directory(line.as_bytes())?;
    Ok(line)
}

fn publish_owned_record(
    registration: &Path,
    content: &[u8],
    previous: Option<WindowsFileIdentity>,
    trust: InstallationTrust,
) -> io::Result<()> {
    trust.validate_parent(registration)?;
    let parent = registration.parent().ok_or_else(invalid_registration)?;
    let (_, parent_identity) = resolve_plain_storage_directory(parent)?;
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = registration.with_extension(format!(
        "new-{}-{stamp}-{}",
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = if trust == InstallationTrust::Machine {
        create_windows_machine_installation_record(&temporary)?
    } else {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&temporary)?
    };
    let identity = file_identity_from_file(&file)?;
    let result = (|| {
        file.write_all(content)?;
        file.sync_all()?;
        drop(file);
        let checked = trust.open_record(&temporary)?;
        let mut observed = Vec::new();
        (&checked)
            .take((content.len() + 1) as u64)
            .read_to_end(&mut observed)?;
        if file_identity_from_file(&checked)? != identity || observed != content {
            return Err(invalid_registration());
        }
        drop(checked);
        if resolve_plain_storage_directory(parent)?.1 != parent_identity {
            return Err(invalid_registration());
        }
        if let Some(previous) = previous {
            let old = trust.open_record(registration)?;
            if file_identity_from_file(&old)? != previous {
                return Err(invalid_registration());
            }
            // No other installation writer can publish while the caller owns the leases.
            drop(old);
            replace_owned_file(&temporary, registration)?;
        } else {
            publish_path_no_replace(&temporary, registration)?;
        }
        sync_directory(parent)
    })();
    if result.is_err()
        && let Ok(file) = trust.open_record_for_removal(&temporary)
        && file_identity_from_file(&file).is_ok_and(|current| current == identity)
    {
        let _ = delete_open_file(file);
    }
    result
}

/// Removes only the selected runtime's registration, using the validated file handle.
pub fn remove_windows_core_registration(config: &DataConfig, runtime: &Path) -> io::Result<()> {
    let registration = core_installation_registration(config)?;
    let file = match open_registration_for_removal(&registration) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    require_owner(&file, runtime)?;
    delete_open_file(file)?;
    sync_directory(registration.parent().ok_or_else(invalid_registration)?)
}

fn require_owner(file: &File, runtime: &Path) -> io::Result<()> {
    if registered_runtime(file)? != runtime {
        return Err(other_registration_owner());
    }
    Ok(())
}

fn registered_runtime(file: &File) -> io::Result<PathBuf> {
    validate_runtime(&read_runtime_directory(file)?, InstallationTrust::User)
}

fn other_registration_owner() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Core registration belongs to another installed runtime",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_notice_reads_contents_and_creation_accepts_append_only_parent() -> io::Result<()> {
        let root = crate::local_app_data_directory()?
            .join(format!("alcomd-install-parent-acl-{}", std::process::id()));
        fs::create_dir(&root)?;
        let result = (|| -> io::Result<()> {
            let status = std::process::Command::new("icacls.exe")
                .arg(&root)
                .args(["/grant", "*S-1-5-32-545:(WD,AD)"])
                .output()?;
            assert!(status.status.success(), "fixture ACL");
            assert!(check_empty_windows_installation_directory(false, &root).is_err());
            assert!(!windows_installation_directory_has_files(&root)?);

            let child = root.join("中文 installation 4.0");
            prepare_installation_directory(InstallationTrust::User, &child)?;
            assert!(!windows_installation_directory_has_files(&root)?);
            fs::write(child.join("existing.txt"), b"existing")?;
            assert!(windows_installation_directory_has_files(&root)?);
            Ok(())
        })();
        fs::remove_dir_all(root)?;
        result
    }

    #[test]
    fn uninstall_detects_a_running_installed_executable() -> io::Result<()> {
        let running = std::env::current_exe()?;
        let unused = std::env::temp_dir().join(format!(
            "alcomd-uninstall-unused-{}.exe",
            std::process::id()
        ));
        File::create_new(&unused)?;
        let idle = windows_installed_executables_in_use(std::slice::from_ref(&unused));
        let paths = [unused.clone(), running];
        let mixed = windows_installed_executables_in_use(&paths);
        let install_check = windows_manage_installed_executables(&paths, false);
        fs::remove_file(unused)?;
        assert!(!idle?);
        assert!(mixed?);
        assert!(install_check?);
        Ok(())
    }

    #[test]
    fn uninstall_request_only_applies_while_the_owner_holds_the_lock() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Foundation::GENERIC_READ;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
            FILE_SHARE_READ,
        };

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let root =
            crate::local_app_data_directory()?.join(format!("alcomd-uninstall-request-{stamp}"));
        fs::create_dir(&root)?;
        let check = (|| -> io::Result<()> {
            let watch = WindowsInnoUninstallWatch {
                request: root.join(WINDOWS_INNO_UNINSTALL_REQUEST),
                trust: InstallationTrust::User,
            };
            assert!(!watch.requested()?);
            fs::write(&watch.request, b"")?;
            assert!(!watch.requested()?);
            fs::remove_file(&watch.request)?;

            let request = OpenOptions::new()
                .write(true)
                .create_new(true)
                .access_mode(GENERIC_READ | DELETE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&watch.request)?;
            assert!(!watch.requested()?);
            lock_file_byte(&request, 0, true)?;
            assert!(watch.requested()?);
            drop(request);
            assert!(!watch.requested()?);
            assert!(!watch.request.try_exists()?);
            Ok(())
        })();
        fs::remove_dir_all(&root)?;
        check
    }

    #[test]
    fn install_preparation_reuses_plain_directories_with_existing_files() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let root =
            crate::local_app_data_directory()?.join(format!("alcomd-install-directory-{stamp}"));
        fs::create_dir(&root)?;
        let check = (|| -> io::Result<()> {
            let destination = root.join("自定义 安装目录");
            assert!(check_empty_windows_installation_directory(false, &destination).is_err());
            let identity = prepare_installation_directory(InstallationTrust::User, &destination)?;
            assert_eq!(
                prepare_installation_directory(InstallationTrust::User, &destination)?,
                identity
            );
            check_empty_windows_installation_directory(false, &destination)?;

            let child = destination.join("existing").join("空目录");
            fs::create_dir_all(&child)?;
            assert_eq!(
                prepare_installation_directory(InstallationTrust::User, &destination)?,
                identity
            );
            check_empty_windows_installation_directory(false, &destination)?;
            assert!(child.is_dir());
            let nested_file = child.join("keep.txt");
            fs::write(&nested_file, b"nested content")?;
            assert_eq!(
                check_empty_windows_installation_directory(false, &destination)
                    .expect_err("nested files must also fail the empty-directory check")
                    .kind(),
                io::ErrorKind::DirectoryNotEmpty
            );
            assert_eq!(fs::read(&nested_file)?, b"nested content");
            fs::remove_file(nested_file)?;

            let outside = root.join("outside");
            fs::create_dir(&outside)?;
            let link = child.join("link");
            std::os::windows::fs::symlink_dir(&outside, &link)?;
            let check_link = check_empty_windows_installation_directory(false, &destination);
            fs::remove_dir(link)?;
            assert!(check_link.is_err());
            assert!(outside.is_dir());

            let file = destination.join("keep.txt");
            fs::write(&file, b"existing content")?;
            assert!(check_empty_windows_installation_directory(false, &destination).is_err());
            assert_eq!(
                prepare_installation_directory(InstallationTrust::User, &destination)?,
                identity
            );
            assert!(prepare_installation_directory(InstallationTrust::User, &file).is_err());
            assert_eq!(fs::read(file)?, b"existing content");

            let bin = destination.join("bin");
            std::os::windows::fs::symlink_dir(&outside, &bin)?;
            let redirected_write =
                prepare_installation_directory(InstallationTrust::User, &destination);
            fs::remove_dir(bin)?;
            assert!(redirected_write.is_err());
            Ok(())
        })();
        fs::remove_dir_all(&root)?;
        check
    }

    #[test]
    fn store_registration_needs_the_exact_approved_family() {
        for (record, family) in [
            (
                &b"msix:ALCOMD.Test_0123456789abc"[..],
                Some("ALCOMD.Test_0123456789abc"),
            ),
            (
                &b"msix:ALCOMD.Test_0123456789abc\nnext\n"[..],
                Some("ALCOMD.Test_0123456789abc"),
            ),
            (
                &b"msix:ALCOMD.Test_0123456789abc\n"[..],
                Some("ALCOMD.Other_0123456789abc"),
            ),
            (&b"msix:ALCOMD.Test_0123456789abc\n"[..], None),
        ] {
            assert!(parse_windows_core_registration(record, family).is_err());
        }
        assert!(matches!(
            parse_windows_core_registration(
                b"msix:ALCOMD.Test_0123456789abc\n",
                Some("ALCOMD.Test_0123456789abc")
            ),
            Ok(WindowsRegistration::Store)
        ));
    }

    #[test]
    fn registration_rebinding_checks_retired_path_and_keeps_live_runtime() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let installation =
            crate::local_app_data_directory()?.join(format!("alcomd-rebinding-{stamp}"));
        let parent = installation.join("runtime");
        let old = parent.join("4.0.0");
        fs::create_dir_all(&old)?;
        assert!(!confirmed_absent_runtime(&old)?);
        fs::remove_dir(&old)?;
        assert!(confirmed_absent_runtime(&old)?);
        assert!(confirmed_absent_runtime(&parent.join("unknown")).is_err());
        assert!(confirmed_absent_runtime(Path::new(r"\\server\share\runtime\4.0.0")).is_err());
        fs::remove_dir(&parent)?;
        fs::remove_dir(&installation)
    }

    #[test]
    fn unicode_root_locator_rejects_a_replaced_directory() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let parent = crate::local_app_data_directory()?.join(format!("alcomd-custom-{stamp}"));
        fs::create_dir(&parent)?;
        let root = parent.join("ALCOMD 测试 安装");
        fs::create_dir(&root)?;
        let (resolved, identity) = resolve_plain_storage_directory(&root)?;
        let locator = parent.join(WINDOWS_INSTALLATION_ROOT_RECORD);
        let content = format!(
            "{}{}\n",
            registration_line(&root)?,
            encode_root_identity(&identity)
        );
        fs::write(&locator, &content)?;
        let read = || {
            read_installation_root(
                &InstallationTrust::User.open_record(&locator)?,
                InstallationTrust::User,
            )
        };
        assert_eq!(read()?, resolved);
        fs::write(&locator, format!("{content}extra"))?;
        assert!(read().is_err());
        fs::write(&locator, &content)?;
        fs::rename(&root, parent.join("old"))?;
        fs::create_dir(&root)?;
        fs::write(root.join("unknown.txt"), b"preserve")?;
        assert!(read().is_err());
        assert_eq!(fs::read(root.join("unknown.txt"))?, b"preserve");
        fs::remove_dir_all(parent)
    }

    #[test]
    fn inno_discovery_requires_matching_location_and_active_version() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let parent = crate::local_app_data_directory()?.join(format!("alcomd-discovery-{stamp}"));
        let location = parent.join("ALCOMD 测试 安装");
        let version = "4.1.0";
        let runtime = location.join("runtime").join(version);
        fs::create_dir_all(&runtime)?;
        fs::write(runtime.join(CORE_EXECUTABLE_NAME), [])?;
        fs::write(
            location.join(WINDOWS_ACTIVE_RUNTIME_RECORD),
            format!("{version}\n"),
        )?;
        let root = resolve_plain_storage_directory(&location)?.0;
        let trust = InstallationTrust::User;

        assert_eq!(
            inno_runtime_from_registration(&root, &location, version, trust)?,
            resolve_plain_storage_directory(&runtime)?.0
        );
        assert!(inno_runtime_from_registration(&root, &parent, version, trust).is_err());
        assert!(inno_runtime_from_registration(&root, &location, "4.0.0", trust).is_err());
        for record in [
            WINDOWS_UPDATE_INTENT_RECORD,
            WINDOWS_SCOPE_TRANSITION_RECORD,
        ] {
            fs::write(location.join(record), b"pending")?;
            assert!(inno_runtime_from_registration(&root, &location, version, trust).is_err());
            fs::remove_file(location.join(record))?;
        }

        fs::remove_dir_all(parent)
    }

    #[test]
    fn msi_runtime_accepts_a_custom_directory_with_the_registered_version() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let parent = crate::local_app_data_directory()?.join(format!("alcomd-msi-{stamp}"));
        let location = parent.join("自定义 MSI 路径");
        let runtime = location.join("runtime").join("4.1.2");
        fs::create_dir_all(&runtime)?;
        fs::write(runtime.join(CORE_EXECUTABLE_NAME), [])?;
        fs::write(location.join(WINDOWS_ACTIVE_RUNTIME_RECORD), b"4.1.2\n")?;
        let root = resolve_plain_storage_directory(&location)?.0;
        let trust = InstallationTrust::User;

        assert_eq!(
            msi_runtime_for_version(&root, trust, "4.1.2")?,
            resolve_plain_storage_directory(&runtime)?.0
        );
        assert!(msi_runtime_for_version(&root, trust, "4.1.1").is_err());
        fs::write(location.join(WINDOWS_UPDATE_INTENT_RECORD), b"pending")?;
        assert!(msi_runtime_for_version(&root, trust, "4.1.2").is_err());

        fs::remove_dir_all(parent)
    }

    #[test]
    fn installed_core_lease_excludes_maintenance_without_locking_manifest_contents()
    -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let root = crate::local_app_data_directory()?
            .join(format!("alcomd-lease-{}-{stamp}", std::process::id()));
        fs::create_dir(&root)?;
        let runtime = root.join("runtime").join(env!("CARGO_PKG_VERSION"));
        fs::create_dir_all(&runtime)?;
        let executable = runtime.join(CORE_EXECUTABLE_NAME);
        fs::write(&executable, [])?;
        assert!(hold_windows_installation(&executable).is_err());
        let sibling = root.join(CORE_EXECUTABLE_NAME);
        fs::write(&sibling, [])?;
        assert!(hold_windows_installation(&sibling)?.is_none());

        let path = runtime.join(PRODUCT_PAYLOAD_MANIFEST_NAME);
        fs::write(&path, b"manifest contents")?;
        assert!(hold_windows_installation(&executable).is_err());
        fs::write(
            root.join(WINDOWS_ACTIVE_RUNTIME_RECORD),
            concat!(env!("CARGO_PKG_VERSION"), "\r\n"),
        )?;
        assert!(hold_windows_installation(&executable).is_err());
        fs::write(
            root.join(WINDOWS_ACTIVE_RUNTIME_RECORD),
            concat!(env!("CARGO_PKG_VERSION"), "\n"),
        )?;
        let first = hold_windows_installation(&executable)?.expect("first shared lease");
        let second = hold_windows_installation(&executable)?.expect("second shared lease");
        let maintenance = InstallationTrust::User.open_manifest(&path)?;
        assert!(lock_file_byte(&maintenance, MANIFEST_LEASE_OFFSET, true).is_err());
        drop(first);
        assert!(lock_file_byte(&maintenance, MANIFEST_LEASE_OFFSET, true).is_err());
        drop(second);
        lock_file_byte(&maintenance, MANIFEST_LEASE_OFFSET, true)?;
        assert_eq!(fs::read(&path)?, b"manifest contents");
        assert!(hold_windows_installation(&executable).is_err());
        drop(maintenance);
        assert!(hold_windows_installation(&executable)?.is_some());
        fs::remove_dir_all(root)
    }

    #[test]
    fn same_root_update_requires_matching_registration_and_keeps_both_versions_paused()
    -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let root = crate::local_app_data_directory()?
            .join(format!("alcomd-activation-{}-{stamp}", std::process::id()));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(root)?;
        let versions = root.join("runtime");
        let current = parse_version(env!("CARGO_PKG_VERSION"))?;
        let next = Version::new(current.major + 1, 0, 0).to_string();
        let source = versions.join(env!("CARGO_PKG_VERSION"));
        let target = versions.join(&next);
        let unrelated = root.join("unrelated");
        let data = root.join("data");
        for runtime in [&source, &target, &unrelated] {
            fs::create_dir_all(runtime)?;
            fs::write(runtime.join(CORE_EXECUTABLE_NAME), [])?;
            fs::write(runtime.join(PRODUCT_PAYLOAD_MANIFEST_NAME), [])?;
        }
        fs::create_dir(&data)?;
        let config = DataConfig::isolated(data);
        let cold_config = DataConfig::isolated(root.join("uninitialized"));
        assert!(windows_retired_machine_installation_core(&cold_config)?.is_none());
        let registration = core_installation_registration(&config)?;
        let active = root.join(WINDOWS_ACTIVE_RUNTIME_RECORD);
        let intent = root.join(WINDOWS_UPDATE_INTENT_RECORD);
        fs::write(&active, concat!(env!("CARGO_PKG_VERSION"), "\n"))?;
        let updater = source.join(WINDOWS_UPDATER_EXECUTABLE_NAME);
        fs::write(&updater, [])?;
        assert!(InstallationTrust::Machine.validate_parent(&active).is_err());
        assert!(InstallationTrust::Machine.open_record(&active).is_err());

        let running = hold_windows_installation(&source.join(CORE_EXECUTABLE_NAME))?
            .expect("source initially active");
        assert!(WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone()).is_err());
        drop(running);
        assert!(WindowsInstallationUpdate::acquire_at(&updater, "../other", root.clone()).is_err());
        assert!(require_active_runtime(&target, InstallationTrust::User).is_err());

        let gui = source.join(WINDOWS_GUI_EXECUTABLE_NAME);
        let cli = root.join("bin").join(WINDOWS_CLI_EXECUTABLE_NAME);
        fs::create_dir(root.join("bin"))?;
        fs::write(&gui, [])?;
        fs::write(&cli, [])?;
        assert_eq!(windows_installation_updater(&gui)?, Some(updater.clone()));
        assert_eq!(windows_installation_updater(&cli)?, Some(updater.clone()));
        let scope_intent = b"scope conversion with a verified destination";
        let transition = WindowsScopeTransitionSource::acquire_at(
            &updater,
            root.clone(),
            InstallationTrust::User,
        )?;
        transition.fence(scope_intent)?;
        drop(transition);
        assert!(hold_windows_installation(&source.join(CORE_EXECUTABLE_NAME)).is_err());
        assert!(windows_installation_updater(&gui).is_err());
        assert!(windows_installation_updater(&cli).is_err());
        assert!(WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone()).is_err());
        let resumed = WindowsScopeTransitionSource::acquire_at(
            &updater,
            root.clone(),
            InstallationTrust::User,
        )?;
        resumed.fence(scope_intent)?;
        assert!(resumed.fence(b"different transaction").is_err());
        assert!(resumed.restore(b"different transaction").is_err());
        resumed.restore(scope_intent)?;
        drop(resumed);
        assert_eq!(windows_installation_updater(&cli)?, Some(updater.clone()));
        assert_eq!(
            fs::read_to_string(&active)?,
            concat!(env!("CARGO_PKG_VERSION"), "\n")
        );

        let mut update = WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone())?;
        assert_eq!(update.target_runtime(), target);
        assert!(update.lock_target().is_err());
        fs::write(&intent, b"exact sealed update intent")?;
        update.lock_target()?;
        assert!(update.finish(b"exact sealed update intent").is_err());
        assert!(require_active_runtime(&source, InstallationTrust::User).is_err());
        assert!(require_active_runtime(&target, InstallationTrust::User).is_err());
        update.publish_core_registration(&cold_config)?;
        assert!(!core_installation_registration(&cold_config)?.exists());

        publish_windows_core_registration(&config, &unrelated)?;
        assert!(update.publish_core_registration(&config).is_err());
        assert_eq!(
            fs::read_to_string(&registration)?,
            registration_line(&unrelated)?
        );
        remove_windows_core_registration(&config, &unrelated)?;
        publish_windows_core_registration(&config, &source)?;
        assert!(windows_retired_machine_installation_core(&config)?.is_none());
        assert!(check_windows_core_registration(&config, &target).is_err());
        assert!(publish_windows_core_registration(&config, &target).is_err());
        assert_eq!(
            fs::read_to_string(&registration)?,
            registration_line(&source)?
        );
        update.publish_core_registration(&config)?;
        drop(update);
        assert!(crate::registered_core_executable(&config).is_err());
        assert!(hold_windows_installation(&source.join(CORE_EXECUTABLE_NAME)).is_err());

        let mut update = WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone())?;
        update.lock_target()?;
        update.publish_core_registration(&config)?;
        update.activate()?;
        update.activate()?;
        drop(update);

        assert_eq!(fs::read_to_string(&active)?, format!("{next}\n"));
        assert!(crate::registered_core_executable(&config).is_err());
        let mut update = WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone())?;
        update.lock_target()?;
        assert!(update.finish(b"different sealed update intent").is_err());
        update.finish(b"exact sealed update intent")?;
        update.finish(b"exact sealed update intent")?;
        drop(update);
        assert!(!intent.exists());
        assert_eq!(
            crate::registered_core_executable(&config)?,
            Some(target.join(CORE_EXECUTABLE_NAME))
        );
        assert!(hold_windows_installation(&source.join(CORE_EXECUTABLE_NAME)).is_err());
        assert!(WindowsInstallationUpdate::acquire_at(&updater, &next, root.clone()).is_err());
        fs::create_dir(&intent)?;
        assert!(crate::registered_core_executable(&config).is_err());

        let retiring_root = root.join("scope-source");
        let retiring_runtime = retiring_root.join("runtime").join(current.to_string());
        fs::create_dir_all(&retiring_runtime)?;
        let retiring_updater = retiring_runtime.join(WINDOWS_UPDATER_EXECUTABLE_NAME);
        let retiring_core = retiring_runtime.join(CORE_EXECUTABLE_NAME);
        for path in [
            &retiring_updater,
            &retiring_core,
            &retiring_runtime.join(PRODUCT_PAYLOAD_MANIFEST_NAME),
        ] {
            fs::write(path, [])?;
        }
        let retiring_selector = retiring_root.join(WINDOWS_ACTIVE_RUNTIME_RECORD);
        fs::write(&retiring_selector, format!("{current}\n"))?;
        let retirement = WindowsScopeTransitionSource::acquire_at(
            &retiring_updater,
            retiring_root.clone(),
            InstallationTrust::User,
        )?;
        assert!(retirement.retire(scope_intent).is_err());
        assert_eq!(retirement.phase(scope_intent)?, "active");
        retirement.fence(scope_intent)?;
        assert_eq!(retirement.phase(scope_intent)?, "fenced");
        assert!(retirement.phase(b"another intent").is_err());
        assert!(retirement.retire(b"another intent").is_err());
        assert!(retiring_selector.is_file());
        retirement.retire(scope_intent)?;
        assert_eq!(retirement.phase(scope_intent)?, "retired");
        assert!(retirement.restore(scope_intent).is_err());
        assert!(!retiring_selector.exists());
        drop(retirement);
        assert!(hold_windows_installation(&retiring_core).is_err());
        let retirement = WindowsScopeTransitionSource::acquire_at(
            &retiring_updater,
            retiring_root.clone(),
            InstallationTrust::User,
        )?;
        retirement.retire(scope_intent)?;
        drop(retirement);
        assert_eq!(
            fs::read(retiring_root.join(WINDOWS_SCOPE_TRANSITION_RECORD))?,
            scope_intent
        );
        fs::remove_dir_all(root)
    }
}
