//! Detects the release channels visible to the calling Windows account.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::{
    Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
        ERROR_UNKNOWN_PRODUCT,
    },
    System::{
        ApplicationInstallationAndServicing::{
            MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_MACHINE, MSIINSTALLCONTEXT_USERMANAGED,
            MSIINSTALLCONTEXT_USERUNMANAGED, MsiEnumRelatedProductsW, MsiGetProductInfoExW,
        },
        Registry::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_WOW64_64KEY, RegCloseKey,
            RegOpenKeyExW,
        },
        SystemInformation::GetSystemDirectoryW,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::{
    WINDOWS_BOOTSTRAP_EXECUTABLE_NAME, confirm_windows_installation, file_identity_key,
    notify_windows_installation, open_owned_installation_record,
    open_windows_machine_installation_record, read_windows_installation_registry_string,
    resolve_plain_storage_directory, start_elevated_windows_program,
    windows_current_user_installation_root, windows_installation_bootstrap,
    windows_machine_installation_root, windows_process_is_elevated,
    windows_store_registered_package_names,
};

const MAX_PRODUCTS: u32 = 128;
const INNO_UNINSTALL_KEY: &str = concat!(
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\",
    env!("ALCOMD_WINDOWS_APP_ID"),
    "_is1"
);

/// Windows installation source. Package manager identity is checked independently of display names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsInstallChannel {
    Inno,
    Msi,
    Msix,
}

impl WindowsInstallChannel {
    fn label(self) -> &'static str {
        match self {
            Self::Inno => "website EXE",
            Self::Msi => "website MSI",
            Self::Msix => "Microsoft Store",
        }
    }
}

impl std::str::FromStr for WindowsInstallChannel {
    type Err = io::Error;

    fn from_str(value: &str) -> io::Result<Self> {
        match value {
            "inno" => Ok(Self::Inno),
            "msi" => Ok(Self::Msi),
            "msix" => Ok(Self::Msix),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown installer channel",
            )),
        }
    }
}

/// An installed MSI belonging to the permanent product UpgradeCode.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsMsiInstallation {
    pub machine: bool,
    pub version: String,
    pub install_location: PathBuf,
    product_code: String,
    context: MSIINSTALLCONTEXT,
}

/// A visible installed copy that must be resolved before the selected channel can activate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsInstallConflict {
    pub channel: WindowsInstallChannel,
    pub machine: bool,
    pub version: Option<String>,
    removal: Removal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Removal {
    Inno {
        executable: PathBuf,
        identity: Vec<u8>,
    },
    Msi(WindowsMsiInstallation),
    Settings,
}

impl std::fmt::Display for WindowsInstallConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scope = if self.machine {
            "all users"
        } else {
            "current user"
        };
        write!(
            f,
            "{} · {} · {}",
            self.channel.label(),
            self.version.as_deref().unwrap_or("version unavailable"),
            scope
        )
    }
}

/// Reads only installed instances in the current user's and machine's Windows Installer contexts.
pub fn windows_msi_installs() -> io::Result<Vec<WindowsMsiInstallation>> {
    let upgrade_code = wide(env!("ALCOMD_MSI_UPGRADE_CODE"));
    let mut installed = Vec::new();
    for index in 0..MAX_PRODUCTS {
        let mut code = [0_u16; 39];
        // SAFETY: UpgradeCode is a terminated compile-time string. Windows Installer
        // receives the documented writable 39-unit ProductCode buffer.
        let status =
            unsafe { MsiEnumRelatedProductsW(upgrade_code.as_ptr(), 0, index, code.as_mut_ptr()) };
        match status {
            ERROR_NO_MORE_ITEMS => return Ok(installed),
            ERROR_SUCCESS => {}
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
        let product_code = terminated(&code)?;
        if !valid_product_code(&product_code) {
            return Err(invalid_inventory());
        }
        for context in [
            MSIINSTALLCONTEXT_MACHINE,
            MSIINSTALLCONTEXT_USERMANAGED,
            MSIINSTALLCONTEXT_USERUNMANAGED,
        ] {
            match msi_property(&code, context, "State")?.as_deref() {
                None | Some("1") => continue, // Unregistered in this context, or advertised only.
                Some("5") => {}
                Some(_) => return Err(invalid_inventory()),
            }
            let version = msi_property(&code, context, "VersionString")?
                .filter(|value| numeric_version(value, 3))
                .ok_or_else(invalid_inventory)?;
            let install_location = msi_property(&code, context, "InstallLocation")?
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or_else(invalid_inventory)?;
            let entry = WindowsMsiInstallation {
                machine: context == MSIINSTALLCONTEXT_MACHINE,
                version,
                install_location,
                product_code: product_code.clone(),
                context,
            };
            if !installed.contains(&entry) {
                installed.push(entry);
            }
        }
    }
    Err(invalid_inventory())
}

fn msi_property(
    code: &[u16; 39],
    context: MSIINSTALLCONTEXT,
    property: &str,
) -> io::Result<Option<String>> {
    let property = wide(property);
    let mut value = [0_u16; 4096];
    let mut len = value.len() as u32;
    // SAFETY: Both strings are terminated, the size and value inputs are writable,
    // and NULL deliberately selects the current account or the machine context.
    let status = unsafe {
        MsiGetProductInfoExW(
            code.as_ptr(),
            null(),
            context,
            property.as_ptr(),
            value.as_mut_ptr(),
            &mut len,
        )
    };
    match status {
        ERROR_UNKNOWN_PRODUCT => Ok(None),
        ERROR_SUCCESS if (len as usize) < value.len() => {
            terminated(&value[..=len as usize]).map(Some)
        }
        ERROR_SUCCESS => Err(invalid_inventory()),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

/// Checks channels before writing program files, initializing Core, or activating this package.
///
/// Pass the selected MSI install scope when known. Inno keeps its own scope-conversion
/// flow, and a single registered Store package is the current Store install.
pub fn windows_check_install_conflicts(
    channel: WindowsInstallChannel,
    machine: Option<bool>,
) -> io::Result<Vec<WindowsInstallConflict>> {
    let mut installed = Vec::new();
    if channel != WindowsInstallChannel::Inno {
        for scope in [false, true] {
            if let Some(installation) = inno_install(scope)? {
                installed.push(installation);
            }
        }
    }
    installed.extend(windows_msi_installs()?.into_iter().map(|installation| {
        WindowsInstallConflict {
            channel: WindowsInstallChannel::Msi,
            machine: installation.machine,
            version: Some(installation.version.clone()),
            removal: Removal::Msi(installation),
        }
    }));
    for name in windows_store_registered_package_names()? {
        let version = name
            .split('_')
            .nth(1)
            .filter(|value| numeric_version(value, 4))
            .ok_or_else(invalid_inventory)?;
        installed.push(WindowsInstallConflict {
            channel: WindowsInstallChannel::Msix,
            machine: false,
            version: Some(version.to_owned()),
            removal: Removal::Settings,
        });
    }
    Ok(conflicts_for(installed, channel, machine))
}

fn conflicts_for(
    mut installed: Vec<WindowsInstallConflict>,
    channel: WindowsInstallChannel,
    machine: Option<bool>,
) -> Vec<WindowsInstallConflict> {
    let is_current = |entry: &WindowsInstallConflict| {
        entry.channel == channel
            && (channel != WindowsInstallChannel::Msi
                || machine.is_none_or(|scope| entry.machine == scope))
    };
    if installed.iter().filter(|entry| is_current(entry)).count() <= 1 {
        installed.retain(|entry| !is_current(entry));
    }
    installed
}

fn inno_install(machine: bool) -> io::Result<Option<WindowsInstallConflict>> {
    let location =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "InstallLocation")?;
    let version =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "DisplayVersion")?;
    let command =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "UninstallString")?;
    let root = if machine {
        windows_machine_installation_root()
    } else {
        windows_current_user_installation_root()
    };
    let root = match root {
        Ok(root) => Some(root),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if location.is_none()
        && version.is_none()
        && command.is_none()
        && root.is_none()
        && !inno_uninstall_key_exists(machine)?
    {
        return Ok(None);
    }
    let version =
        version.filter(|value| value.len() <= 80 && semver::Version::parse(value).is_ok());
    let removal = match (
        root.as_deref(),
        location.as_deref(),
        version.as_deref(),
        command.as_deref(),
    ) {
        (Some(root), Some(location), Some(version), Some(command)) => {
            verified_inno_removal(machine, root, Path::new(location), version, command)
                .unwrap_or(Removal::Settings)
        }
        _ => Removal::Settings,
    };
    Ok(Some(WindowsInstallConflict {
        channel: WindowsInstallChannel::Inno,
        machine,
        version,
        removal,
    }))
}

pub(super) fn inno_bootstrap_registration(machine: bool) -> io::Result<Option<(PathBuf, String)>> {
    let location =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "InstallLocation")?;
    let version =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "DisplayVersion")?;
    match (location, version) {
        (Some(location), Some(version)) => Ok(Some((PathBuf::from(location), version))),
        (None, None) if !inno_uninstall_key_exists(machine)? => Ok(None),
        _ => Err(invalid_inventory()),
    }
}

fn inno_uninstall_key_exists(machine: bool) -> io::Result<bool> {
    let path = wide(INNO_UNINSTALL_KEY);
    let hive = if machine {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let mut key = null_mut();
    // SAFETY: hive is a predefined registry handle. The key path is terminated, and the
    // returned handle is read-only and closed on success.
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            path.as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        ERROR_SUCCESS => {
            // SAFETY: Windows just returned this handle. It isn't shared or used after closing.
            let _ = unsafe { RegCloseKey(key) };
            Ok(true)
        }
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

fn verified_inno_removal(
    machine: bool,
    root: &Path,
    registered_location: &Path,
    version: &str,
    command: &str,
) -> io::Result<Removal> {
    let path = command
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .filter(|value| !value.contains(['"', '\r', '\n']))
        .map(Path::new)
        .ok_or_else(invalid_inventory)?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(invalid_inventory)?;
    if !valid_inno_uninstaller_name(name)
        || resolve_plain_storage_directory(registered_location)?.0 != root
        || resolve_plain_storage_directory(path.parent().ok_or_else(invalid_inventory)?)?.0 != root
    {
        return Err(invalid_inventory());
    }
    let bootstrap = root
        .join("runtime")
        .join(version)
        .join(WINDOWS_BOOTSTRAP_EXECUTABLE_NAME);
    let gui = bootstrap.with_file_name(crate::WINDOWS_GUI_EXECUTABLE_NAME);
    if windows_installation_bootstrap(&gui)?.as_deref() != Some(bootstrap.as_path()) {
        return Err(invalid_inventory());
    }
    let executable = root.join(name);
    let file = if machine {
        open_windows_machine_installation_record(&executable)?
    } else {
        open_owned_installation_record(&executable)?
    };
    // Opening validates the regular, single-link file and the corresponding ACL chain.
    let identity = file_identity_key(&executable)?;
    drop(file);
    Ok(Removal::Inno {
        identity,
        executable,
    })
}

/// Performs the installer preflight and reports conflicts through a stable diagnostic.
pub fn windows_require_clear_installation(
    channel: WindowsInstallChannel,
    machine: Option<bool>,
    interactive: bool,
) -> io::Result<()> {
    let conflicts = windows_check_install_conflicts(channel, machine).map_err(|error| {
        if interactive {
            let _ = windows_show_install_conflict(&[]);
        }
        io::Error::new(
            error.kind(),
            format!("ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: {error}"),
        )
    })?;
    if conflicts.is_empty() {
        return Ok(());
    }
    if interactive && let Err(error) = windows_show_install_conflict(&conflicts) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("ALCOMD_INSTALL_CONFLICT: {error}"),
        ));
    }
    let entries = conflicts
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("ALCOMD_INSTALL_CONFLICT: {entries}"),
    ))
}

/// Shows the verified conflict and opens an uninstall UI only after the user confirms.
///
/// Multiple instances or an unavailable safe uninstall command use Windows Settings.
/// An empty list represents unconfirmed installation ownership and only offers Settings.
pub fn windows_show_install_conflict(conflicts: &[WindowsInstallConflict]) -> io::Result<()> {
    if conflicts.is_empty() {
        return if confirm_windows_installation(
            "The existing installation could not be verified. Open Windows Settings > Apps > Installed apps?",
        ) {
            installed_apps_settings()
        } else {
            Ok(())
        };
    }
    let product = env!("ALCOMD_INSTALL_DIRECTORY");
    let mut message = format!("Another {product} installation must be removed first.\n\n");
    for entry in conflicts.iter().take(8) {
        use std::fmt::Write as _;
        writeln!(message, "{entry}").expect("writing to String cannot fail");
    }
    use std::fmt::Write as _;
    write!(
        message,
        "\nUninstall the old program, then run this installer or app again. {product} user data is kept.\n\nOpen the uninstall options?"
    ).expect("writing to String cannot fail");
    if !confirm_windows_installation(&message) {
        return Ok(());
    }
    if let [entry] = conflicts {
        let opened = match &entry.removal {
            Removal::Inno {
                executable,
                identity,
            } => {
                if inno_install(entry.machine).ok().flatten().as_ref() != Some(entry)
                    || file_identity_key(executable).ok().as_ref() != Some(identity)
                    || (!entry.machine && windows_process_is_elevated()?)
                {
                    false
                } else {
                    let parent = executable.parent().ok_or_else(invalid_inventory)?;
                    if entry.machine {
                        start_elevated_windows_program(executable, parent, &[]).map(drop)?;
                    } else {
                        Command::new(executable)
                            .current_dir(parent)
                            .spawn()
                            .map(drop)?;
                    }
                    true
                }
            }
            Removal::Msi(installation) => {
                let mut instances = windows_msi_installs()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|entry| entry.product_code == installation.product_code);
                if instances.next().as_ref() == Some(installation)
                    && instances.next().is_none()
                    && (installation.machine || !windows_process_is_elevated()?)
                {
                    let system = system_directory()?;
                    Command::new(system.join("msiexec.exe"))
                        .current_dir(&system)
                        .args(["/x", &installation.product_code])
                        .spawn()
                        .map(drop)?;
                    true
                } else {
                    false
                }
            }
            Removal::Settings => false,
        };
        if opened {
            return Ok(());
        }
    }
    installed_apps_settings()
}

fn system_directory() -> io::Result<PathBuf> {
    let mut path = [0_u16; 4096];
    // SAFETY: GetSystemDirectoryW receives a writable buffer and the exact capacity in UTF-16 units.
    let len = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= path.len() {
        return Err(invalid_inventory());
    }
    Ok(PathBuf::from(OsString::from_wide(&path[..len])))
}

fn installed_apps_settings() -> io::Result<()> {
    let target = wide("ms-settings:appsfeatures");
    // SAFETY: The fixed, terminated Settings URI outlives the Shell call. No installation
    // metadata, command line, untrusted working directory, or user prompt handle is passed.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        notify_windows_installation(
            "Open Windows Settings > Apps > Installed apps to remove the old installation.",
        );
        return Err(io::Error::other(
            "Windows did not open installed-app settings",
        ));
    }
    Ok(())
}

fn valid_product_code(value: &str) -> bool {
    value.len() == 38
        && value.bytes().enumerate().all(|(index, byte)| match index {
            0 => byte == b'{',
            9 | 14 | 19 | 24 => byte == b'-',
            37 => byte == b'}',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn valid_inno_uninstaller_name(value: &str) -> bool {
    value.len() == 12
        && value.starts_with("unins")
        && value.ends_with(".exe")
        && value.as_bytes()[5..8].iter().all(u8::is_ascii_digit)
}

fn numeric_version(value: &str, fields: usize) -> bool {
    value.len() <= 25
        && value.split('.').count() == fields
        && value.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && part.parse::<u16>().is_ok()
        })
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn terminated(value: &[u16]) -> io::Result<String> {
    let stop = value
        .iter()
        .position(|unit| *unit == 0)
        .ok_or_else(invalid_inventory)?;
    String::from_utf16(&value[..stop]).map_err(io::Error::other)
}

fn invalid_inventory() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "ALCOMD installation inventory could not be verified",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(channel: WindowsInstallChannel, machine: bool) -> WindowsInstallConflict {
        WindowsInstallConflict {
            channel,
            machine,
            version: Some("4.0.0".into()),
            removal: Removal::Settings,
        }
    }

    #[test]
    fn msi_maintenance_allows_only_the_selected_scope() {
        let own = installed(WindowsInstallChannel::Msi, false);
        let other_scope = installed(WindowsInstallChannel::Msi, true);
        let store = installed(WindowsInstallChannel::Msix, false);
        assert!(
            conflicts_for(vec![own.clone()], WindowsInstallChannel::Msi, Some(false)).is_empty()
        );
        assert_eq!(
            conflicts_for(
                vec![own, other_scope.clone(), store.clone()],
                WindowsInstallChannel::Msi,
                Some(false)
            ),
            [other_scope, store]
        );
    }

    #[test]
    fn ambiguous_running_source_does_not_pick_one_of_two_msi_copies() {
        let user = installed(WindowsInstallChannel::Msi, false);
        let machine = installed(WindowsInstallChannel::Msi, true);
        let discovered = vec![user, machine];
        assert_eq!(
            conflicts_for(discovered.clone(), WindowsInstallChannel::Msi, None),
            discovered
        );
    }

    #[test]
    fn system_arguments_are_data_not_uninstall_commands() {
        assert!(valid_product_code("{C0E62520-DFA0-55F9-9EB6-6F60A7D729AC}"));
        assert!(!valid_product_code(
            "{C0E62520-DFA0-55F9-9EB6-6F60A7D729AC} /qn"
        ));
        assert!(valid_inno_uninstaller_name("unins009.exe"));
        assert!(!valid_inno_uninstaller_name("unins９.exe"));
        assert!(!valid_inno_uninstaller_name("unins000.exe /silent"));
        assert!(numeric_version("4.0.0.0", 4));
        assert!(!numeric_version("4.0.0.0\n", 4));
    }
}
