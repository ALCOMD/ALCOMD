//! Detects the release channels visible to the calling Windows account.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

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

use crate::core_installation::require_installation_not_in_maintenance;
use crate::windows::core_installation::{InstallationTrust, local_drive_root};
use crate::windows::start_elevated_windows_uninstaller;
use crate::{
    DataConfig, check_empty_windows_installation_directory, confirm_windows_installation,
    file_identity_key, local_app_data_directory, notify_windows_installation,
    open_owned_installation_record, open_windows_machine_installation_record,
    read_windows_installation_registry_string, resolve_plain_storage_directory,
    start_elevated_windows_program, state_database_location,
    windows_current_user_installation_root, windows_machine_installation_root,
    windows_process_is_elevated, windows_store_registered_package_names,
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
    fn label(self, language: WindowsInstallUiLanguage) -> &'static str {
        match (self, language) {
            (Self::Inno, WindowsInstallUiLanguage::English) => "website EXE",
            (Self::Msi, WindowsInstallUiLanguage::English) => "website MSI",
            (Self::Inno, WindowsInstallUiLanguage::Japanese) => "公式サイトの EXE",
            (Self::Msi, WindowsInstallUiLanguage::Japanese) => "公式サイトの MSI",
            (Self::Inno, WindowsInstallUiLanguage::ChineseSimplified) => "官网 EXE",
            (Self::Msi, WindowsInstallUiLanguage::ChineseSimplified) => "官网 MSI",
            (Self::Msix, _) => "Microsoft Store",
        }
    }
}

/// Language selected in the Windows installer for its preflight messages.
#[derive(Clone, Copy, Debug, Default)]
pub enum WindowsInstallUiLanguage {
    #[default]
    English,
    Japanese,
    ChineseSimplified,
}

impl std::str::FromStr for WindowsInstallUiLanguage {
    type Err = io::Error;

    fn from_str(value: &str) -> io::Result<Self> {
        match value {
            "english" => Ok(Self::English),
            "japanese" => Ok(Self::Japanese),
            "chinesesimplified" => Ok(Self::ChineseSimplified),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown installer language",
            )),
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
        uninstall_data_identity: Vec<u8>,
    },
    Msi(WindowsMsiInstallation),
    Settings,
}

impl WindowsInstallConflict {
    fn write_summary(
        &self,
        output: &mut impl fmt::Write,
        language: WindowsInstallUiLanguage,
    ) -> fmt::Result {
        let (machine, personal, missing_version) = match language {
            WindowsInstallUiLanguage::English => {
                ("all users", "current user", "version unavailable")
            }
            WindowsInstallUiLanguage::Japanese => {
                ("すべてのユーザー", "現在のユーザー", "バージョン不明")
            }
            WindowsInstallUiLanguage::ChineseSimplified => ("所有用户", "当前用户", "版本未知"),
        };
        write!(
            output,
            "{} · {} · {}",
            self.channel.label(language),
            self.version.as_deref().unwrap_or(missing_version),
            if self.machine { machine } else { personal }
        )
    }
}

impl fmt::Display for WindowsInstallConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_summary(f, WindowsInstallUiLanguage::English)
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
    Ok(conflicts_for(
        visible_installations(channel)?,
        channel,
        machine,
    ))
}

fn visible_installations(
    channel: WindowsInstallChannel,
) -> io::Result<Vec<WindowsInstallConflict>> {
    let mut installed = Vec::new();
    if channel != WindowsInstallChannel::Inno {
        for scope in [false, true] {
            if let Some(installation) = windows_inno_installation(scope)? {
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
    Ok(installed)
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

/// Reads one Inno scope and determines whether its uninstall entry can be launched safely.
pub fn windows_inno_installation(machine: bool) -> io::Result<Option<WindowsInstallConflict>> {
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
        (Some(root), Some(location), Some(_), Some(command)) => {
            verified_inno_removal(machine, root, Path::new(location), command)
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

pub(super) fn inno_updater_registration(machine: bool) -> io::Result<Option<(PathBuf, String)>> {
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
    let trust = if machine {
        InstallationTrust::Machine
    } else {
        InstallationTrust::User
    };
    require_installation_not_in_maintenance(root, trust)?;
    let executable = root.join(name);
    let uninstall_data = executable.with_extension("dat");
    let open_record = if machine {
        open_windows_machine_installation_record
    } else {
        open_owned_installation_record
    };
    // Both files must belong to the same protected root. The Inno log controls
    // uninstall actions and is covered by the same checks as the executable.
    let file = open_record(&executable)?;
    let data = open_record(&uninstall_data)?;
    let identity = file_identity_key(&executable)?;
    let uninstall_data_identity = file_identity_key(&uninstall_data)?;
    drop((file, data));
    Ok(Removal::Inno {
        identity,
        executable,
        uninstall_data_identity,
    })
}

/// Performs the installer preflight and reports conflicts through a stable diagnostic.
pub fn windows_require_clear_installation(
    channel: WindowsInstallChannel,
    machine: Option<bool>,
    interactive: bool,
) -> io::Result<()> {
    preflight_installation(
        channel,
        machine,
        interactive.then_some(WindowsInstallUiLanguage::English),
    )
}

/// Performs interactive preflight using the setup wizard's selected language.
pub fn windows_require_clear_installation_for_ui(
    channel: WindowsInstallChannel,
    machine: Option<bool>,
    language: WindowsInstallUiLanguage,
) -> io::Result<()> {
    preflight_installation(channel, machine, Some(language))
}

/// Checks the MSI package identity before Windows Installer enters its transaction.
pub fn windows_require_msi_maintenance(
    machine: bool,
    version: &str,
    product_code: &str,
    root: &Path,
    interactive: bool,
) -> io::Result<()> {
    if !numeric_version(version, 3) || !valid_product_code(product_code) {
        return Err(invalid_inventory());
    }
    let installed = visible_installations(WindowsInstallChannel::Msi);
    let existing = installed.as_ref().ok().and_then(|installed| {
        installed.iter().find_map(|entry| match &entry.removal {
            Removal::Msi(entry) if entry.machine == machine => Some(entry.install_location.clone()),
            _ => None,
        })
    });
    require_no_conflicts(
        installed.map(|entries| msi_maintenance_conflicts(entries, machine, version, product_code)),
        interactive.then_some(WindowsInstallUiLanguage::English),
    )?;
    check_msi_destination(machine, root, existing.as_deref()).map_err(|error| {
        if interactive {
            let message = if existing.is_some() {
                "Keep the currently installed directory when repairing or upgrading. Its location and permissions must be safe."
            } else {
                "Choose an empty directory or a new directory on a local drive with safe permissions. Existing contents were kept."
            };
            notify_windows_installation(message);
        }
        io::Error::new(
            error.kind(),
            format!("ALCOMD_INSTALL_DIRECTORY_UNAVAILABLE: {error}"),
        )
    })
}

fn check_msi_destination(machine: bool, root: &Path, installed: Option<&Path>) -> io::Result<()> {
    let drive = local_drive_root(root)?;
    if root.file_name().is_none()
        || !root.to_str().is_some_and(|text| {
            text.len() <= 4096
                && !text.contains(['"', ';', '%', '<', '>', '|', '*', '?'])
                && !text.chars().any(char::is_control)
        })
    {
        return Err(invalid_msi_destination());
    }
    let trust = if machine {
        InstallationTrust::Machine
    } else {
        InstallationTrust::User
    };
    let mut existing = root;
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::NotFound && existing != drive => {
                existing = existing.parent().ok_or_else(invalid_msi_destination)?;
            }
            Err(error) => return Err(error),
        }
    }
    trust.validate_msi_directory(existing)?;
    let (directory, identity) = resolve_plain_storage_directory(existing)?;
    let target = directory.join(
        root.strip_prefix(existing)
            .map_err(|_| invalid_msi_destination())?,
    );
    let app_data = local_app_data_directory()?;
    let state = state_database_location(&DataConfig::default())?;
    let data_relative = state
        .parent()
        .and_then(|path| path.strip_prefix(&app_data).ok())
        .ok_or_else(invalid_msi_destination)?;
    let (app_data, _) = resolve_plain_storage_directory(&app_data)?;
    let data = app_data.join(data_relative);
    if msi_path_within(&data, &target) || msi_path_within(&target, &data) {
        return Err(invalid_msi_destination());
    }
    if let Some(installed) = installed {
        let (installed, installed_identity) = resolve_plain_storage_directory(installed)?;
        if existing != root
            || identity != installed_identity
            || !msi_path_within(&installed, &target)
        {
            return Err(invalid_msi_destination());
        }
    } else if existing == root {
        check_empty_windows_installation_directory(machine, root)?;
    }
    Ok(())
}

fn msi_path_within(path: &Path, prefix: &Path) -> bool {
    let mut components = path.components();
    prefix.components().all(|prefix| {
        components.next().is_some_and(|component| {
            let path = component.as_os_str();
            let prefix = prefix.as_os_str();
            path == prefix
                || path
                    .to_str()
                    .zip(prefix.to_str())
                    .is_some_and(|(path, prefix)| path.eq_ignore_ascii_case(prefix))
        })
    })
}

fn invalid_msi_destination() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "MSI destination is invalid or does not match the installed directory",
    )
}

fn msi_maintenance_conflicts(
    installed: Vec<WindowsInstallConflict>,
    machine: bool,
    version: &str,
    product_code: &str,
) -> Vec<WindowsInstallConflict> {
    // Windows Installer handles upgrades and downgrades of a lone same-scope
    // product by ProductVersion. A different product at the same version would
    // instead be a second installation into the same runtime directory.
    let replacement = installed.iter().any(|entry| {
        matches!(&entry.removal, Removal::Msi(msi)
            if msi.machine == machine
                && msi.version == version
                && !msi.product_code.eq_ignore_ascii_case(product_code))
    });
    if replacement {
        installed
    } else {
        conflicts_for(installed, WindowsInstallChannel::Msi, Some(machine))
    }
}

fn preflight_installation(
    channel: WindowsInstallChannel,
    machine: Option<bool>,
    language: Option<WindowsInstallUiLanguage>,
) -> io::Result<()> {
    require_no_conflicts(windows_check_install_conflicts(channel, machine), language)
}

fn require_no_conflicts(
    conflicts: io::Result<Vec<WindowsInstallConflict>>,
    language: Option<WindowsInstallUiLanguage>,
) -> io::Result<()> {
    let conflicts = conflicts.map_err(|error| {
        if let Some(language) = language {
            let _ = show_install_conflict(&[], language, false);
        }
        io::Error::new(
            error.kind(),
            format!("ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: {error}"),
        )
    })?;
    if conflicts.is_empty() {
        return Ok(());
    }
    if let Some(language) = language
        && let Err(error) = show_install_conflict(&conflicts, language, false)
    {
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
    show_install_conflict(conflicts, WindowsInstallUiLanguage::English, false).map(drop)
}

/// Allows Inno Setup to resume only after one verified interactive uninstall succeeds.
/// A cancelled prompt, Windows Settings fallback, or incomplete uninstall returns false.
pub fn windows_show_install_conflict_and_wait(
    conflicts: &[WindowsInstallConflict],
    language: WindowsInstallUiLanguage,
) -> io::Result<bool> {
    show_install_conflict(conflicts, language, true)
}

fn show_install_conflict(
    conflicts: &[WindowsInstallConflict],
    language: WindowsInstallUiLanguage,
    waiting: bool,
) -> io::Result<bool> {
    if conflicts.is_empty() {
        let message = match language {
            WindowsInstallUiLanguage::English => {
                "Setup could not check the installation records. In Windows Settings > Apps > Installed apps, uninstall any listed ALCOMD 4.x installation and keep your data. If no 4.x installation is listed, close Setup and collect its log for troubleshooting.\n\nOpen Installed apps?"
            }
            WindowsInstallUiLanguage::Japanese => {
                "インストール情報を確認できませんでした。Windows の設定に ALCOMD 4.x が表示される場合は、アプリデータを残してアンインストールしてください。表示されない場合は、セットアップを終了してログを保存してください。\n\n「インストールされているアプリ」を開きますか？"
            }
            WindowsInstallUiLanguage::ChineseSimplified => {
                "无法核验安装登记。请在 Windows「设置 → 应用 → 已安装的应用」中查找 ALCOMD 4.x。如果有，请卸载 4.x 并保留应用资料；如果没有，请退出安装程序并保存安装日志以便排查。\n\n是否打开「已安装的应用」？"
            }
        };
        if confirm_windows_installation(message) {
            installed_apps_settings(language)?;
        }
        return Ok(false);
    }
    let product = env!("ALCOMD_INSTALL_DIRECTORY");
    let can_wait = waiting && matches!(conflicts, [entry] if entry.removal != Removal::Settings);
    let (mut message, instructions) = match (language, can_wait) {
        (WindowsInstallUiLanguage::English, true) => (
            format!("An existing {product} installation must be removed first.\n\n"),
            "Keep your application data. Setup will check the installation again after the uninstaller finishes.\n\nOpen the uninstaller?",
        ),
        (WindowsInstallUiLanguage::Japanese, true) => (
            format!("既存の {product} を先にアンインストールする必要があります。\n\n"),
            "アプリデータは残してください。アンインストーラーの終了後、セットアップがインストール状況を再確認します。\n\nアンインストーラーを開きますか？",
        ),
        (WindowsInstallUiLanguage::ChineseSimplified, true) => (
            format!("需要先卸载现有的 {product}。\n\n"),
            "请保留应用资料。卸载程序结束后，安装向导会重新检查安装状态。\n\n是否打开卸载程序？",
        ),
        (WindowsInstallUiLanguage::English, false) => (
            format!("Another {product} installation must be removed first.\n\n"),
            "Uninstall it first, then run this installer or app again. Keep your application data when switching channels.\n\nOpen the uninstall options?",
        ),
        (WindowsInstallUiLanguage::Japanese, false) => (
            format!("別の {product} がインストールされています。\n\n"),
            "既存のインストールをアンインストールしてから、セットアップまたはアプリを再実行してください。配布元を切り替える場合は、アプリデータを残してください。\n\nアンインストールの画面を開きますか？",
        ),
        (WindowsInstallUiLanguage::ChineseSimplified, false) => (
            format!("检测到需要先卸载的 {product} 安装。\n\n"),
            "请先卸载现有安装，再重新运行安装程序或应用。切换渠道时，请保留应用数据。\n\n是否打开卸载入口？",
        ),
    };
    for entry in conflicts.iter().take(8) {
        entry
            .write_summary(&mut message, language)
            .expect("writing to String cannot fail");
        message.push('\n');
    }
    message.push('\n');
    message.push_str(instructions);
    if !confirm_windows_installation(&message) {
        return Ok(false);
    }
    if let [entry] = conflicts {
        let completed = match &entry.removal {
            Removal::Inno {
                executable,
                identity,
                uninstall_data_identity,
            } => {
                if windows_inno_installation(entry.machine)
                    .ok()
                    .flatten()
                    .as_ref()
                    != Some(entry)
                    || file_identity_key(executable).ok().as_ref() != Some(identity)
                    || file_identity_key(&executable.with_extension("dat"))
                        .ok()
                        .as_ref()
                        != Some(uninstall_data_identity)
                    || (!entry.machine && windows_process_is_elevated()?)
                {
                    None
                } else {
                    let parent = executable.parent().ok_or_else(invalid_inventory)?;
                    if waiting {
                        // Do not keep the installation directory in use as the working
                        // directory while the uninstaller attempts to retire it.
                        let working_directory = system_directory()?;
                        let succeeded = if entry.machine {
                            start_elevated_windows_uninstaller(executable, &working_directory)?
                                .wait_status()?
                                == 0
                        } else {
                            Command::new(executable)
                                .current_dir(&working_directory)
                                .status()?
                                .success()
                        };
                        Some(
                            succeeded
                                && wait_for_uninstaller_removal(
                                    executable,
                                    Duration::from_secs(15),
                                    || Ok(windows_inno_installation(entry.machine)?.is_none()),
                                )?,
                        )
                    } else if entry.machine {
                        start_elevated_windows_program(executable, parent, &[]).map(drop)?;
                        Some(false)
                    } else {
                        Command::new(executable)
                            .current_dir(parent)
                            .spawn()
                            .map(drop)?;
                        Some(false)
                    }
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
                    let mut command = Command::new(system.join("msiexec.exe"));
                    command
                        .current_dir(&system)
                        .args(["/x", &installation.product_code]);
                    if waiting {
                        Some(
                            command.status()?.success()
                                && !windows_msi_installs()?
                                    .iter()
                                    .any(|entry| entry.product_code == installation.product_code),
                        )
                    } else {
                        command.spawn().map(drop)?;
                        Some(false)
                    }
                } else {
                    None
                }
            }
            Removal::Settings => None,
        };
        if let Some(completed) = completed {
            return Ok(completed);
        }
    }
    installed_apps_settings(language)?;
    Ok(false)
}

fn wait_for_uninstaller_removal(
    executable: &Path,
    timeout: Duration,
    installation_retired: impl Fn() -> io::Result<bool>,
) -> io::Result<bool> {
    // The original process can exit before the clone removes the files and installation locator.
    let deadline = Instant::now() + timeout;
    loop {
        let removed = match std::fs::symlink_metadata(executable) {
            Ok(_) => false,
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(error) => return Err(error),
        };
        if removed && installation_retired()? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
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

fn installed_apps_settings(language: WindowsInstallUiLanguage) -> io::Result<()> {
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
        notify_windows_installation(match language {
            WindowsInstallUiLanguage::English => {
                "Open Windows Settings > Apps > Installed apps to remove the old installation."
            }
            WindowsInstallUiLanguage::Japanese => {
                "Windows の設定から「アプリ」→「インストールされているアプリ」を開き、既存のインストールをアンインストールしてください。"
            }
            WindowsInstallUiLanguage::ChineseSimplified => {
                "请打开 Windows「设置 → 应用 → 已安装的应用」以卸载现有安装。"
            }
        });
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

    #[test]
    fn inno_uninstall_entry_requires_its_files_and_no_pending_maintenance() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let root = local_app_data_directory()?.join(format!("alcomd-uninstall-entry-{stamp}"));
        fs::create_dir(&root)?;
        let check = (|| -> io::Result<()> {
            let (root, _) = resolve_plain_storage_directory(&root)?;
            let executable = root.join("unins000.exe");
            let data = root.join("unins000.dat");
            let command = format!("\"{}\"", executable.display());
            fs::write(&executable, b"uninstall application fixture")?;
            assert!(verified_inno_removal(false, &root, &root, &command).is_err());
            fs::write(&data, b"uninstall data fixture")?;
            // No runtime or product payload exists. The registered uninstall
            // files alone are checked here, and no process is launched.
            assert!(matches!(
                verified_inno_removal(false, &root, &root, &command)?,
                Removal::Inno { .. }
            ));
            let redirected = root.join("other");
            fs::create_dir(&redirected)?;
            assert!(verified_inno_removal(false, &root, &redirected, &command).is_err());
            fs::write(
                root.join(crate::WINDOWS_UPDATE_INTENT_RECORD),
                b"pending maintenance",
            )?;
            assert!(verified_inno_removal(false, &root, &root, &command).is_err());
            Ok(())
        })();
        fs::remove_dir_all(&root)?;
        check
    }

    fn installed(channel: WindowsInstallChannel, machine: bool) -> WindowsInstallConflict {
        WindowsInstallConflict {
            channel,
            machine,
            version: Some("4.0.0".into()),
            removal: Removal::Settings,
        }
    }

    #[test]
    fn conflict_summary_uses_setup_language_without_changing_diagnostics() {
        let conflict = installed(WindowsInstallChannel::Inno, true);
        for (language, expected) in [
            ("english", "website EXE · 4.0.0 · all users"),
            ("japanese", "公式サイトの EXE · 4.0.0 · すべてのユーザー"),
            ("chinesesimplified", "官网 EXE · 4.0.0 · 所有用户"),
        ] {
            let mut summary = String::new();
            conflict
                .write_summary(&mut summary, language.parse().expect("supported language"))
                .expect("writing to String cannot fail");
            assert_eq!(summary, expected);
        }
        assert_eq!(conflict.to_string(), "website EXE · 4.0.0 · all users");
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
    fn same_version_msi_maintenance_requires_the_installed_product_code() {
        const INSTALLED: &str = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
        const REPLACEMENT: &str = "{12345678-1234-1234-1234-123456789ABC}";
        for (machine, context) in [
            (false, MSIINSTALLCONTEXT_USERUNMANAGED),
            (true, MSIINSTALLCONTEXT_MACHINE),
        ] {
            let entry = WindowsInstallConflict {
                channel: WindowsInstallChannel::Msi,
                machine,
                version: Some("4.0.0".into()),
                removal: Removal::Msi(WindowsMsiInstallation {
                    machine,
                    version: "4.0.0".into(),
                    install_location: PathBuf::from(r"C:\ALCOMD MSI"),
                    product_code: INSTALLED.into(),
                    context,
                }),
            };
            assert!(
                msi_maintenance_conflicts(
                    vec![entry.clone()],
                    machine,
                    "4.0.0",
                    &INSTALLED.to_ascii_lowercase(),
                )
                .is_empty()
            );
            assert!(
                msi_maintenance_conflicts(vec![entry.clone()], machine, "4.0.1", REPLACEMENT,)
                    .is_empty()
            );
            assert_eq!(
                msi_maintenance_conflicts(vec![entry.clone()], machine, "4.0.0", REPLACEMENT,),
                std::slice::from_ref(&entry)
            );
            assert_eq!(
                msi_maintenance_conflicts(vec![entry.clone()], !machine, "4.0.0", INSTALLED,),
                [entry]
            );
        }
    }

    #[test]
    fn msi_destination_requires_empty_new_roots_and_retains_installed_roots() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock is after epoch")
            .as_nanos();
        let parent = local_app_data_directory()?.join(format!("alcomd-msi-path-{stamp}"));
        fs::create_dir(&parent)?;
        let result = (|| -> io::Result<()> {
            let custom = parent.join("新 安装");
            let other = parent.join("other");
            check_msi_destination(false, &custom, None)?;
            assert!(!custom.try_exists()?);
            check_msi_destination(false, &custom.join("nested"), None)?;
            fs::create_dir(&custom)?;
            fs::create_dir(&other)?;
            check_msi_destination(false, &custom, None)?;

            let nested = custom.join("空目录").join("empty");
            fs::create_dir_all(&nested)?;
            check_msi_destination(false, &custom, None)?;

            let keep = nested.join("keep.txt");
            fs::write(&keep, b"user content")?;
            assert_eq!(
                check_msi_destination(false, &custom, None)
                    .expect_err("fresh installations reject existing files")
                    .kind(),
                io::ErrorKind::DirectoryNotEmpty
            );
            assert!(check_msi_destination(false, &keep, None).is_err());
            check_msi_destination(false, &custom, Some(&custom))?;
            assert!(check_msi_destination(false, &other, Some(&custom)).is_err());
            assert_eq!(fs::read(keep)?, b"user content");
            Ok(())
        })();
        fs::remove_dir_all(parent)?;
        result
    }

    #[test]
    fn msi_destination_rejects_non_local_and_user_data_paths() -> io::Result<()> {
        for root in [
            Path::new(r"relative\path"),
            Path::new(r"\\unknown\share\folder"),
        ] {
            assert!(check_msi_destination(false, root, None).is_err());
        }
        let state = state_database_location(&DataConfig::default())?;
        let data = state.parent().expect("state is inside app data");
        assert!(check_msi_destination(false, &data.join("msi-runtime"), None).is_err());
        Ok(())
    }

    #[test]
    fn msi_destination_accepts_a_new_path_under_program_files() -> io::Result<()> {
        let program_files = crate::windows::program_files_64_directory()?;
        let path = program_files.join(format!("alcomd-msi-missing-path-{}", std::process::id()));
        assert!(!path.try_exists()?);
        check_msi_destination(true, &path, None)?;
        assert!(!path.try_exists()?);
        Ok(())
    }

    #[test]
    fn inno_completion_requires_original_uninstaller_to_disappear() {
        let directory = std::env::temp_dir().join(format!(
            "alcomd-inno-uninstaller-wait-{}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("fresh test directory");
        let executable = directory.join("unins000.exe");
        std::fs::write(&executable, []).expect("placeholder uninstaller");
        let present = wait_for_uninstaller_removal(&executable, Duration::ZERO, || Ok(true));
        std::fs::remove_file(&executable).expect("remove placeholder");
        let registered = wait_for_uninstaller_removal(&executable, Duration::ZERO, || Ok(false));
        let removed = wait_for_uninstaller_removal(&executable, Duration::ZERO, || Ok(true));
        std::fs::remove_dir(&directory).expect("remove empty test directory");
        assert!(!present.expect("pending uninstall"));
        assert!(!registered.expect("the installation locator still exists"));
        assert!(removed.expect("completed uninstall"));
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
