//! Detects the release channels visible to the calling Windows account.

#![allow(unsafe_code)]

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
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
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use crate::{
    confirm_windows_installation, notify_windows_installation,
    read_windows_installation_registry_string, windows_store_registered_package_names,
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
    let mut conflicts = conflicts_for(visible_installations(channel)?, channel, machine);
    if let (WindowsInstallChannel::Inno, Some(machine)) = (channel, machine)
        && inno_uninstall_key_exists(!machine)?
    {
        conflicts.push(WindowsInstallConflict {
            channel,
            machine: !machine,
            version: read_windows_installation_registry_string(
                !machine,
                INNO_UNINSTALL_KEY,
                "DisplayVersion",
            )?,
            removal: Removal::Settings,
        });
    }
    Ok(conflicts)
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

/// Reads one Inno scope from its native uninstall registration.
pub fn windows_inno_installation(machine: bool) -> io::Result<Option<WindowsInstallConflict>> {
    if !inno_uninstall_key_exists(machine)? {
        return Ok(None);
    }
    let version =
        read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "DisplayVersion")?
            .filter(|value| value.len() <= 80 && semver::Version::parse(value).is_ok());
    Ok(Some(WindowsInstallConflict {
        channel: WindowsInstallChannel::Inno,
        machine,
        version,
        removal: Removal::Settings,
    }))
}

pub(super) fn inno_install_location(machine: bool) -> io::Result<Option<PathBuf>> {
    match read_windows_installation_registry_string(machine, INNO_UNINSTALL_KEY, "InstallLocation")?
    {
        Some(location) => Ok(Some(PathBuf::from(location))),
        None if !inno_uninstall_key_exists(machine)? => Ok(None),
        None => Err(invalid_inventory()),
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

/// Read the installed link without launching it or asking Shell to resolve a moved target.
pub fn windows_verify_msi_shortcut(link: &Path, expected: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStringExt, fs::MetadataExt};
    use windows::Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
    };
    use windows::core::{HSTRING, Interface};

    let metadata = link.symlink_metadata()?;
    if !link.is_absolute()
        || !expected.is_absolute()
        || !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        || link.extension().is_none_or(|ext| ext != "lnk")
        || expected
            .file_name()
            .is_none_or(|name| name != crate::WINDOWS_GUI_EXECUTABLE_NAME)
        || !expected.is_file()
    {
        return Err(io::Error::other("invalid MSI shortcut or GUI path"));
    }
    let mut target = vec![0u16; 32768];
    let mut arguments = vec![0u16; 32768];
    // SAFETY: This thread owns the COM initialization. All interfaces are dropped
    // before uninitializing, and both output buffers live through the Shell calls.
    let read = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(io::Error::other)?;
        let result = (|| -> windows::core::Result<()> {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shell
                .cast::<IPersistFile>()?
                .Load(&HSTRING::from(link.as_os_str()), STGM_READ)?;
            shell.GetPath(&mut target, null_mut(), SLGP_RAWPATH.0 as u32)?;
            shell.GetArguments(&mut arguments)
        })();
        CoUninitialize();
        result
    };
    read.map_err(io::Error::other)?;
    let end = target
        .iter()
        .position(|v| *v == 0)
        .ok_or_else(|| io::Error::other("invalid shortcut target"))?;
    let actual = PathBuf::from(std::ffi::OsString::from_wide(&target[..end]));
    if arguments[0] != 0
        || !msi_path_within(&actual, expected)
        || !msi_path_within(expected, &actual)
    {
        return Err(io::Error::other(
            "MSI shortcut points to another application or has arguments",
        ));
    }
    Ok(())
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
        installed.map(|entries| conflicts_for(entries, WindowsInstallChannel::Msi, Some(machine))),
        interactive.then_some(WindowsInstallUiLanguage::English),
    )?;
    if !msi_destination_keeps_installation(root, existing.as_deref()) {
        let message = "Use the existing Windows Installer directory to repair or upgrade ALCOMD.";
        if interactive {
            notify_windows_installation(message);
        }
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    Ok(())
}

fn msi_destination_keeps_installation(root: &Path, installed: Option<&Path>) -> bool {
    // The package owns the target directory and compares only the existing
    // platform registration, not the directory's ACL, owner or contents. Repair
    // must also work when the installed directory has been deleted entirely.
    installed.is_none_or(|installed| {
        msi_path_within(root, installed) && msi_path_within(installed, root)
    })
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
            let _ = show_install_conflict(&[], language);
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
        && let Err(error) = show_install_conflict(&conflicts, language)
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

/// Offers Windows Settings for an explicit scope or format switch.
pub fn windows_show_install_conflict(conflicts: &[WindowsInstallConflict]) -> io::Result<()> {
    show_install_conflict(conflicts, WindowsInstallUiLanguage::English)
}

fn show_install_conflict(
    conflicts: &[WindowsInstallConflict],
    language: WindowsInstallUiLanguage,
) -> io::Result<()> {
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
        return Ok(());
    }
    let product = env!("ALCOMD_INSTALL_DIRECTORY");
    let (mut message, instructions) = match language {
        WindowsInstallUiLanguage::English => (
            format!("Another {product} installation must be removed first.\n\n"),
            "Uninstall it first, then run this installer or app again. Keep your application data when switching channels.\n\nOpen the uninstall options?",
        ),
        WindowsInstallUiLanguage::Japanese => (
            format!("別の {product} がインストールされています。\n\n"),
            "既存のインストールをアンインストールしてから、セットアップまたはアプリを再実行してください。配布元を切り替える場合は、アプリデータを残してください。\n\nアンインストールの画面を開きますか？",
        ),
        WindowsInstallUiLanguage::ChineseSimplified => (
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
    if confirm_windows_installation(&message) {
        installed_apps_settings(language)?;
    }
    Ok(())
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
    fn msi_destination_uses_registration_without_probing_permissions_or_contents() {
        let root = Path::new(r"D:\用户 程序\Current product");
        let variant = Path::new(r"d:\用户 程序\current product\.");
        assert!(msi_destination_keeps_installation(root, None));
        assert!(msi_destination_keeps_installation(variant, Some(root)));
        assert!(!msi_destination_keeps_installation(
            &root.join("other"),
            Some(root)
        ));
    }

    #[test]
    fn system_arguments_are_data_not_uninstall_commands() {
        assert!(valid_product_code("{C0E62520-DFA0-55F9-9EB6-6F60A7D729AC}"));
        assert!(!valid_product_code(
            "{C0E62520-DFA0-55F9-9EB6-6F60A7D729AC} /qn"
        ));
        assert!(numeric_version("4.0.0.0", 4));
        assert!(!numeric_version("4.0.0.0\n", 4));
    }
}
