use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use alcomd_updater::distribution::{Candidate, MANIFEST_NAME, SIGNATURE_NAME, VerifiedRuntime};
use alcomd_updater::hash_exact;
use anyhow::{Context, ensure};

use super::{
    ProductConfig, build::copy_component, msix::xml, native_package, package::Variant, publish_file,
};

pub(super) const WIX_VERSION: &str = "7.0.1";
pub(super) const AUTHORING: &str = "product.wxs";
const PREFLIGHT_BINARY: &str = "preflight.exe";

#[derive(Clone, Copy)]
pub(super) struct ReleaseInputs<'a> {
    pub preflight: &'a native_package::PinnedFile,
    pub identity: &'a super::msix::Identity,
}

pub(super) struct Readback<'a> {
    pub variant: Variant<'a>,
    pub accept_wix_eula: bool,
}

pub(super) fn msi_version(version: &semver::Version) -> anyhow::Result<String> {
    ensure!(
        version.major <= 255 && version.minor <= 255 && version.patch <= 65535,
        "MSI product version parts exceed the Windows Installer limits"
    );
    Ok(format!(
        "{}.{}.{}",
        version.major, version.minor, version.patch
    ))
}

pub(super) fn export(
    layout: &Path,
    runtime: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    verified: &VerifiedRuntime,
    release: Option<ReleaseInputs<'_>>,
) -> anyhow::Result<()> {
    let preflight_target = layout.join(PREFLIGHT_BINARY);
    if let Some(ReleaseInputs {
        preflight,
        identity,
    }) = release
    {
        native_package::verify_pin(&preflight.path, &preflight.sha256)
            .context("MSI preflight executable")?;
        copy_component(&preflight.path, &preflight_target)?;
        native_package::verify_pin(&preflight_target, &preflight.sha256)
            .context("copied MSI preflight executable")?;
        super::msix::verify_binary_family(&preflight_target, identity)
            .context("review MSIX family in the pinned MSI preflight executable")?;
    } else {
        copy_component(
            &runtime.join(format!("{}.exe", product.binaries.updater)),
            &preflight_target,
        )?;
    }
    let source = authoring(product, candidate, verified, release.is_none())?;
    publish_file(layout, AUTHORING, source.as_bytes())
}

pub(super) fn verify_asset(
    wix: &Path,
    asset: &Path,
    inspection: &Path,
    layout: &Path,
    candidate: &Candidate,
    readback: Readback<'_>,
) -> anyhow::Result<()> {
    use alcomd_platform::external_filesystem_path as external;

    fs::create_dir(inspection)?;
    let contents = inspection.join("contents");
    let mut command = Command::new(external(wix).as_ref());
    command.args(["msi", "decompile"]);
    if readback.accept_wix_eula {
        command.args(["-acceptEula", "wix7"]);
    }
    let status = command
        .arg("-o")
        .arg(external(&inspection.join("product.wxs")).as_ref())
        .arg("-x")
        .arg(external(&contents).as_ref())
        .arg(external(asset).as_ref())
        .status()
        .context("read back the assembled MSI without installing it")?;
    ensure!(
        status.success(),
        "WiX could not read back the assembled MSI"
    );

    let runtime = layout.join("runtime");
    let verified = readback.variant.verify(&runtime, candidate)?;
    let files = contents.join("File");
    for (index, relative) in verified
        .files()
        .chain([MANIFEST_NAME, SIGNATURE_NAME])
        .enumerate()
    {
        let extracted = files.join(format!("RuntimeFile{index}"));
        if relative == MANIFEST_NAME || relative == SIGNATURE_NAME {
            verify_same_file(&runtime.join(relative), &extracted)?;
        } else {
            verified.verify_copy(relative, &extracted)?;
        }
    }
    ensure!(
        fs::read_dir(&files)?.collect::<Result<Vec<_>, _>>()?.len() == verified.files().count() + 2,
        "unexpected MSI payload file count"
    );
    verify_same_file(
        &layout.join(PREFLIGHT_BINARY),
        &contents.join("Binary/ALCOMDPreflight"),
    )?;
    Ok(())
}

fn verify_same_file(expected: &Path, actual: &Path) -> anyhow::Result<()> {
    let (expected, _) = alcomd_platform::open_plain_file(expected)?;
    let (actual, _) = alcomd_platform::open_plain_file(actual)?;
    let bytes = expected.metadata()?.len();
    ensure!(
        actual.metadata()?.len() == bytes
            && hash_exact(expected, bytes)? == hash_exact(actual, bytes)?,
        "assembled MSI file differs from the reviewed layout"
    );
    Ok(())
}

fn authoring(
    product: &ProductConfig,
    candidate: &Candidate,
    verified: &VerifiedRuntime,
    fixture: bool,
) -> anyhow::Result<String> {
    let mut runtime_components = String::new();
    let mut references = String::new();
    let mut binary_ids = BTreeMap::new();
    let mut license_components = String::new();
    for (index, relative) in verified
        .files()
        .chain([MANIFEST_NAME, SIGNATURE_NAME])
        .enumerate()
    {
        let file_id = format!("RuntimeFile{index}");
        let component_id = format!("RuntimeComponent{index}");
        ensure!(
            !relative.is_empty()
                && relative
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-/".contains(&byte)),
            "unsupported MSI runtime path"
        );
        let (name, components) = if let Some(name) = relative.strip_prefix("licenses/") {
            (format!("licenses\\{name}"), &mut license_components)
        } else {
            (relative.to_owned(), &mut runtime_components)
        };
        let source = format!("runtime\\{}", xml(&name));
        writeln!(
            components,
            r#"                <Component Id="{component_id}" Guid="*" Bitness="always64">
                    <File Id="{file_id}" Source="{source}" KeyPath="yes" />
                </Component>"#
        )?;
        writeln!(
            references,
            r#"            <ComponentRef Id="{component_id}" />"#
        )?;
        binary_ids.insert(relative, file_id);
    }
    let gui = format!("{}.exe", product.binaries.gui);
    let gui_id = binary_ids
        .get(gui.as_str())
        .context("MSI payload has no desktop executable")?;
    let install_name = xml(&format!("{} MSI", product.identity.install_directory));
    let display = if fixture {
        format!("{} Packaging Fixture", product.product.display_name)
    } else {
        product.product.display_name.clone()
    };
    let display = xml(&display);
    let aumid = xml(&product.identity.windows_aumid);
    let publisher = xml(&product.product.publisher_name);
    let version = msi_version(&candidate.version)?;
    let display_version = xml(&candidate.version.to_string());
    let upgrade_code = xml(&product.identity.windows_msi_upgrade_code);
    let family = xml(&product.product.family_name);
    let mut association_registry = String::new();
    for (index, value) in super::windows_associations::values(product, &format!("[#{gui_id}]"))
        .into_iter()
        .enumerate()
    {
        let key_path = if index == 0 { " KeyPath=\"yes\"" } else { "" };
        let name = if value.name.is_empty() {
            String::new()
        } else {
            format!(" Name=\"{}\"", xml(&value.name))
        };
        writeln!(
            association_registry,
            "                    <RegistryValue Root=\"HKMU\" Key=\"{}\"{name} Value=\"{}\" Type=\"string\"{key_path} />",
            xml(&value.key),
            xml(&value.data)
        )?;
    }
    // AppSearch reads the shared command, never UserChoice. Scope a separate
    // component to each scheme so a third-party handler cannot block our ProgIDs.
    let mut protocol_searches = String::new();
    let mut protocol_components = String::new();
    for (index, scheme) in super::windows_associations::protocols(product)
        .into_iter()
        .enumerate()
    {
        let key = xml(&format!(r"Software\Classes\{scheme}"));
        let mut conditions = Vec::new();
        for (scope, hive) in [("U", "HKCU"), ("M", "HKLM")] {
            let command = format!("P{index}{scope}");
            let delegate = format!("{command}D");
            writeln!(
                protocol_searches,
                r#"        <Property Id="{command}" Secure="yes">
            <RegistrySearch Id="Find{command}" Root="{hive}" Bitness="always64" Type="raw" Key="{key}\shell\open\command" />
        </Property>
        <Property Id="{delegate}" Secure="yes">
            <RegistrySearch Id="Find{delegate}" Root="{hive}" Bitness="always64" Type="raw" Key="{key}\shell\open\command" Name="DelegateExecute" />
        </Property>"#
            )?;
            let condition = format!(
                r#"NOT {delegate} AND (NOT {command} OR (GuiRoot AND {command} ~<< GuiRoot AND {command} ~>> GuiTail AND NOT ({command} >< "\..\")))"#
            );
            conditions.push(if hive == "HKCU" {
                format!("(ALLUSERS = 1 OR ({condition}))")
            } else {
                format!("({condition})")
            });
        }
        let condition = xml(&conditions.join(" AND "));
        let description = xml(&format!(
            "URL:{} protocol",
            product.identity.bundle_identifier
        ));
        writeln!(
            protocol_components,
            r#"                <Component Id="Protocol{index}" Guid="*" Bitness="always64" Condition="{condition}">
                    <RegistryValue Root="HKMU" Key="{key}" Type="string" Value="{description}" />
                    <RegistryValue Root="HKMU" Key="{key}" Name="URL Protocol" Type="string" Value="" />
                    <RegistryValue Root="HKMU" Key="{key}\shell\open\command" Type="string" Value="&quot;[#{gui_id}]&quot; &quot;%1&quot;" KeyPath="yes" />
                </Component>"#
        )?;
        writeln!(
            references,
            r#"            <ComponentRef Id="Protocol{index}" />"#
        )?;
    }
    // CostFinalize supplies a trailing separator. A dot keeps that separator
    // from escaping the closing quote in the Windows command line.
    let preflight = "check-msi-installation --version &quot;[ProductVersion]&quot; --product-code &quot;[ProductCode]&quot; --root &quot;[ALCOMDROOT].&quot;";
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
    <Package Name="{display}" Manufacturer="{publisher}" Version="{version}"
        UpgradeCode="{upgrade_code}" Scope="perUserOrMachine" InstallerVersion="500">
        <MajorUpgrade Schedule="afterInstallInitialize" AllowSameVersionUpgrades="yes" MigrateFeatures="yes" DowngradeErrorMessage="A newer version of {display} is already installed." />
        <Property Id="ALCOMD_UPDATE" Secure="yes" />
        <Launch Condition="NOT ALCOMD_UPDATE OR (WIX_UPGRADE_DETECTED AND ((ALCOMD_USER_MSI_ROOT AND (NOT ALLUSERS OR (ALLUSERS = 2 AND MSIINSTALLPERUSER))) OR (ALCOMD_MACHINE_MSI_ROOT AND (ALLUSERS = 1 OR (ALLUSERS = 2 AND NOT MSIINSTALLPERUSER)))))"
            Message="The existing {display} installation could not be found in this scope. Open the installed app and check for updates again." />
        <MediaTemplate EmbedCab="yes" CompressionLevel="high" />
        <!-- WindowsBuild can report 9600 on Windows 11. Read the OS build from the native HKLM view. -->
        <Launch Condition="Installed OR (VersionNT64 AND MsiNTProductType = 1 AND ALCOMD_OS_BUILD &gt;= 22000)"
            Message="{display} MSI requires Windows 11 x64." />
        <Launch Condition="Installed OR (WEBVIEW2_MACHINE AND WEBVIEW2_MACHINE &lt;&gt; &quot;0.0.0.0&quot;) OR (ALLUSERS &lt;&gt; 1 AND WEBVIEW2_USER AND WEBVIEW2_USER &lt;&gt; &quot;0.0.0.0&quot;)"
            Message="Microsoft Edge WebView2 Evergreen Runtime is required. Use the Evergreen Bootstrapper online or the Evergreen Standalone Installer (x64) offline from https://developer.microsoft.com/microsoft-edge/webview2/. Then run this installer again." />
        <Property Id="ALCOMD_OS_BUILD" Secure="yes">
            <RegistrySearch Id="OperatingSystemBuild" Root="HKLM" Bitness="always64" Type="raw"
                Key="SOFTWARE\Microsoft\Windows NT\CurrentVersion" Name="CurrentBuildNumber" />
        </Property>
        <Property Id="WEBVIEW2_MACHINE" Secure="yes">
            <RegistrySearch Id="WebView2Machine" Root="HKLM" Bitness="always32" Type="raw"
                Key="SOFTWARE\Microsoft\EdgeUpdate\Clients\{{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}}" Name="pv" />
        </Property>
        <Property Id="WEBVIEW2_USER" Secure="yes">
            <RegistrySearch Id="WebView2User" Root="HKCU" Bitness="always32" Type="raw"
                Key="SOFTWARE\Microsoft\EdgeUpdate\Clients\{{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}}" Name="pv" />
        </Property>

        <Property Id="GuiTail" Value="\{gui}&quot; &quot;%1&quot;" />
        <SetProperty Id="GuiRoot" Value="&quot;[ALCOMDROOT]" Before="CostFinalize" Condition="ALCOMDROOT AND (Installed OR WIX_UPGRADE_DETECTED)" />
{protocol_searches}        <StandardDirectory Id="ProgramFiles64Folder">
            <Directory Id="ALCOMDROOT" Name="{install_name}">
                <Component Id="DesktopAssociations" Guid="*" Bitness="always64">
{association_registry}                </Component>
{protocol_components}{runtime_components}                <Directory Id="RuntimeLicenses" Name="licenses">
{license_components}                </Directory>
                <Component Id="UserPath" Guid="*" Bitness="always64" Condition="NOT ALLUSERS">
                    <RegistryValue Root="HKCU" Key="Software\{publisher}\{family}\Msi" Name="UserPath" Type="string" Value="[ALCOMDROOT]" KeyPath="yes" />
                    <Environment Id="AddUserPath" Name="PATH" Action="set" Part="last" Value="[ALCOMDROOT]" System="no" />
                </Component>
                <Component Id="MachinePath" Guid="*" Bitness="always64" Condition="ALLUSERS = 1">
                    <RegistryValue Root="HKLM" Key="Software\{publisher}\{family}\Msi" Name="MachinePath" Type="string" Value="[ALCOMDROOT]" KeyPath="yes" />
                    <Environment Id="AddMachinePath" Name="PATH" Action="set" Part="last" Value="[ALCOMDROOT]" System="yes" />
                </Component>
            </Directory>
        </StandardDirectory>
        <StandardDirectory Id="ProgramMenuFolder">
            <Component Id="StartMenuShortcut" Guid="*" Bitness="always64">
                <RemoveFile Id="ReplaceStartMenuLink" Name="{display}.lnk" On="install" />
                <Shortcut Id="LaunchFromMenu" Name="{display}" Target="[#{gui_id}]" WorkingDirectory="ALCOMDROOT">
                    <ShortcutProperty Key="System.AppUserModel.ID" Value="{aumid}" />
                </Shortcut>
                <RegistryValue Root="HKMU" Key="Software\{publisher}\{family}\Msi" Name="InstallRoot" Type="string" Value="[ALCOMDROOT]" KeyPath="yes" />
            </Component>
        </StandardDirectory>
        <StandardDirectory Id="DesktopFolder">
            <Component Id="DesktopShortcut" Guid="*" Bitness="always64">
                <RemoveFile Id="ReplaceDesktopLink" Name="{display}.lnk" On="install" />
                <Shortcut Id="LaunchFromDesktop" Name="{display}" Target="[#{gui_id}]" WorkingDirectory="ALCOMDROOT">
                    <ShortcutProperty Key="System.AppUserModel.ID" Value="{aumid}" />
                </Shortcut>
                <RegistryValue Root="HKMU" Key="Software\{publisher}\{family}\Msi" Name="Desktop" Type="integer" Value="1" KeyPath="yes" />
            </Component>
        </StandardDirectory>
        <Feature Id="Product" Title="{display}" Level="1" AllowAbsent="no">
            <ComponentRef Id="DesktopAssociations" />
            <ComponentRef Id="StartMenuShortcut" />
            <ComponentRef Id="UserPath" />
            <ComponentRef Id="MachinePath" />
{references}        </Feature>
        <Feature Id="DesktopIcon" Title="Desktop shortcut" Level="1" AllowAdvertise="no">
            <ComponentRef Id="DesktopShortcut" />
        </Feature>
        <Property Id="ALCOMD_DESKTOP_ICON" Value="1" />
        <SetProperty Id="ARPINSTALLLOCATION" Value="[ALCOMDROOT]" After="CostFinalize" Sequence="execute" />
        <Property Id="ALCOMDROOT" Secure="yes" />
        <Property Id="ALCOMD_USER_MSI_ROOT" Secure="yes">
            <RegistrySearch Id="ExistingUserMsiRoot" Root="HKCU" Bitness="always64" Type="raw" Key="Software\{publisher}\{family}\Msi" Name="InstallRoot" />
        </Property>
        <Property Id="ALCOMD_MACHINE_MSI_ROOT" Secure="yes">
            <RegistrySearch Id="ExistingMachineMsiRoot" Root="HKLM" Bitness="always64" Type="raw" Key="Software\{publisher}\{family}\Msi" Name="InstallRoot" />
        </Property>
        <!-- The preflight compares the restored directory to the native MSI installation location. -->
        <SetProperty Id="ALCOMDROOT" Action="SetExistingUserMsiRoot" Value="[ALCOMD_USER_MSI_ROOT]" Before="SetExistingMachineMsiRoot"
            Condition="(Installed OR WIX_UPGRADE_DETECTED) AND ALCOMD_USER_MSI_ROOT AND (NOT ALLUSERS OR (ALLUSERS = 2 AND MSIINSTALLPERUSER))" />
        <SetProperty Id="ALCOMDROOT" Action="SetExistingMachineMsiRoot" Value="[ALCOMD_MACHINE_MSI_ROOT]" Before="CostInitialize"
            Condition="(Installed OR WIX_UPGRADE_DETECTED) AND ALCOMD_MACHINE_MSI_ROOT AND (ALLUSERS = 1 OR (ALLUSERS = 2 AND NOT MSIINSTALLPERUSER))" />
        <SetProperty Id="ALCOMD_SCOPE" Action="SelectInstalledMachineScope" Value="AllUsers" Before="SelectScope" Sequence="ui"
            Condition="WIX_UPGRADE_DETECTED AND ALCOMD_MACHINE_MSI_ROOT AND NOT ALCOMD_USER_MSI_ROOT" />

        <Binary Id="ALCOMDPreflight" SourceFile="{PREFLIGHT_BINARY}" />
        <CustomAction Id="VerifyMenuLink" BinaryRef="ALCOMDPreflight" Execute="deferred" Impersonate="yes" Return="check"
            ExeCommand="verify-msi-shortcut &quot;[ProgramMenuFolder]{display}.lnk&quot; &quot;[#{gui_id}]&quot;" />
        <CustomAction Id="VerifyDesktopLink" BinaryRef="ALCOMDPreflight" Execute="deferred" Impersonate="yes" Return="check"
            ExeCommand="verify-msi-shortcut &quot;[DesktopFolder]{display}.lnk&quot; &quot;[#{gui_id}]&quot;" />
        <CustomAction Id="CheckUserInteractive" BinaryRef="ALCOMDPreflight" ExeCommand="{preflight} --interactive" Return="check" />
        <CustomAction Id="CheckMachineInteractive" BinaryRef="ALCOMDPreflight" ExeCommand="{preflight} --machine --interactive" Return="check" />
        <CustomAction Id="CheckUserExecute" BinaryRef="ALCOMDPreflight" ExeCommand="{preflight}" Return="check" />
        <CustomAction Id="CheckMachineExecute" BinaryRef="ALCOMDPreflight" ExeCommand="{preflight} --machine" Return="check" />
        <CustomAction Id="PrepareMsiUpdate" BinaryRef="ALCOMDPreflight" ExeCommand="windows-install-root --action prepare-msi-update --root &quot;[ALCOMDROOT].&quot;" Return="check" />
        <CustomAction Id="CheckUpdatePrograms" BinaryRef="ALCOMDPreflight" ExeCommand="windows-install-root --action check-programs --root &quot;[ALCOMDROOT].&quot;" Return="check" />

        <Property Id="ALCOMD_DELETE_LOCAL_DATA" Secure="yes" />
        <CustomAction Id="ClearLocalData" BinaryRef="ALCOMDPreflight" ExeCommand="clear-local-data &quot;[UserSID]&quot;" Return="check" />
        <InstallUISequence>
            <Show Dialog="RemoveInstalled" Before="RepairInstalled" Condition="Installed AND UILevel = 5 AND REMOVE ~= &quot;ALL&quot; AND NOT UPGRADINGPRODUCTCODE AND NOT PATCH AND NOT REINSTALL" />
            <Show Dialog="SelectScope" Before="SetExistingUserMsiRoot" Condition="NOT Installed AND NOT ALCOMD_UPDATE AND UILevel = 5" />
            <Show Dialog="RepairInstalled" Before="SelectScope"
                Condition="Installed AND UILevel = 5 AND NOT REMOVE AND NOT REINSTALL AND NOT PATCH AND NOT ADDLOCAL AND NOT ADDSOURCE AND NOT ADVERTISE" />
            <Show Dialog="SelectInstallDirectory" After="MigrateFeatureStates" Condition="NOT Installed AND NOT ALCOMD_UPDATE AND NOT WIX_UPGRADE_DETECTED AND UILevel = 5" />
            <Show Dialog="ConfirmUpdate" After="SelectInstallDirectory" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED AND UILevel = 5" />
            <Custom Action="CheckUserInteractive" After="ConfirmUpdate" Condition="UILevel = 5 AND ALLUSERS &lt;&gt; 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="CheckMachineInteractive" After="CheckUserInteractive" Condition="UILevel = 5 AND ALLUSERS = 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="PrepareMsiUpdate" After="CheckMachineInteractive" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED AND UILevel = 5" />
        </InstallUISequence>
        <InstallExecuteSequence>
            <Custom Action="VerifyMenuLink" After="CreateShortcuts" Condition="$StartMenuShortcut = 3" />
            <Custom Action="VerifyDesktopLink" After="VerifyMenuLink" Condition="$DesktopShortcut = 3" />
            <Custom Action="CheckUserExecute" After="InstallValidate" Condition="ALLUSERS &lt;&gt; 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="CheckMachineExecute" After="CheckUserExecute" Condition="ALLUSERS = 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="CheckUpdatePrograms" After="CheckMachineExecute" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED" />
            <Custom Action="ClearLocalData" After="InstallFinalize" Condition="Installed AND REMOVE ~= &quot;ALL&quot; AND ALCOMD_DELETE_LOCAL_DATA = &quot;1&quot; AND NOT UPGRADINGPRODUCTCODE AND NOT WIX_UPGRADE_DETECTED AND NOT REINSTALL AND NOT PATCH" />
        </InstallExecuteSequence>

        <Property Id="ALCOMD_SCOPE" Value="CurrentUser" />
        <UI>
            <Property Id="DefaultUIFont" Value="InstallerFont" />
            <TextStyle Id="InstallerFont" FaceName="Segoe UI" Size="9" />
            <Dialog Id="SelectScope" Width="360" Height="180" Title="{display} Setup">
                <Control Id="Instruction" Type="Text" X="16" Y="16" Width="320" Height="29"
                    Text="Choose who on this computer can use {display}." />
                <Control Id="Scope" Type="RadioButtonGroup" X="16" Y="53" Width="330" Height="71" Property="ALCOMD_SCOPE">
                    <RadioButtonGroup Property="ALCOMD_SCOPE">
                        <RadioButton Value="CurrentUser" X="4" Y="6" Width="320" Height="20" Text="Install for me" />
                        <RadioButton Value="AllUsers" X="4" Y="34" Width="320" Height="22" Text="Install for every user (administrator approval)" />
                    </RadioButtonGroup>
                </Control>
                <Control Id="Next" Type="PushButton" X="214" Y="145" Width="61" Height="23" Default="yes" Text="Next">
                    <Publish Property="ALLUSERS" Value="2" Order="1" />
                    <Publish Property="MSIINSTALLPERUSER" Value="1" Order="2" Condition="ALCOMD_SCOPE = &quot;CurrentUser&quot;" />
                    <Publish Property="MSIINSTALLPERUSER" Value="{{}}" Order="3" Condition="ALCOMD_SCOPE = &quot;AllUsers&quot;" />
                    <Publish Event="EndDialog" Value="Return" Order="4" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="145" Width="61" Height="23" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
            <Dialog Id="SelectInstallDirectory" Width="360" Height="141" Title="{display} Setup">
                <Control Id="Instruction" Type="Text" X="16" Y="16" Width="328" Height="29"
                    Text="Choose where to install {display}. Existing unrelated files will be kept." />
                <Control Id="Path" Type="PathEdit" X="16" Y="54" Width="259" Height="18" Property="ALCOMDROOT" />
                <Control Id="DesktopIcon" Type="CheckBox" X="16" Y="79" Width="326" Height="18" Property="ALCOMD_DESKTOP_ICON" CheckBoxValue="1" Text="Create a desktop shortcut" />
                <Control Id="Browse" Type="PushButton" X="285" Y="52" Width="61" Height="23" Text="Browse…">
                    <Publish Event="SpawnDialog" Value="BrowseInstallDirectory" />
                </Control>
                <Control Id="Install" Type="PushButton" X="214" Y="105" Width="61" Height="23" Default="yes" Text="Install">
                    <Publish Event="SetTargetPath" Value="ALCOMDROOT" Order="1" />
                    <Publish Event="AddLocal" Value="DesktopIcon" Order="2" Condition="ALCOMD_DESKTOP_ICON" />
                    <Publish Event="Remove" Value="DesktopIcon" Order="3" Condition="NOT ALCOMD_DESKTOP_ICON" />
                    <Publish Event="EndDialog" Value="Return" Order="4" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="105" Width="61" Height="23" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
            <Dialog Id="BrowseInstallDirectory" Width="360" Height="191" Title="Browse for installation folder">
                <Control Id="Drive" Type="DirectoryCombo" X="16" Y="16" Width="259" Height="65" Property="ALCOMDROOT" Fixed="yes" />
                <Control Id="Up" Type="PushButton" X="285" Y="15" Width="61" Height="23" Text="Up">
                    <Publish Event="DirectoryListUp" Value="0" />
                </Control>
                <Control Id="Folders" Type="DirectoryList" X="16" Y="44" Width="330" Height="81" Property="ALCOMDROOT" />
                <Control Id="Path" Type="PathEdit" X="16" Y="132" Width="330" Height="18" Property="ALCOMDROOT" />
                <Control Id="OK" Type="PushButton" X="214" Y="156" Width="61" Height="23" Default="yes" Text="OK">
                    <Publish Event="SetTargetPath" Value="ALCOMDROOT" Order="1" />
                    <Publish Event="EndDialog" Value="Return" Order="2" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="156" Width="61" Height="23" Cancel="yes" Text="Cancel">
                    <Publish Event="Reset" Value="0" Order="1" />
                    <Publish Event="EndDialog" Value="Return" Order="2" />
                </Control>
            </Dialog>
            <Dialog Id="RemoveInstalled" Width="360" Height="155" Title="{display} Setup">
                <Control Id="Prompt" Type="Text" X="16" Y="14" Width="326" Height="18" Text="Uninstall {display}?" />
                <Control Id="Clear" Type="CheckBox" X="16" Y="38" Width="326" Height="18" Property="ALCOMD_DELETE_LOCAL_DATA" CheckBoxValue="1" Text="Also delete local settings and app data" />
                <Control Id="Description" Type="Text" X="29" Y="60" Width="312" Height="50" Text="Permanently delete settings, history, caches, templates, extensions and their data. Export templates you want to keep first. Projects and project backups are kept." />
                <Control Id="Remove" Type="PushButton" X="200" Y="120" Width="75" Height="23" Text="Uninstall">
                    <Publish Property="REMOVE" Value="ALL" Order="1" />
                    <Publish Event="EndDialog" Value="Return" Order="2" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="120" Width="61" Height="23" Cancel="yes" Default="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
            <Dialog Id="ConfirmUpdate" Width="360" Height="148" Title="Update {display}">
                <Control Id="Instruction" Type="Text" X="16" Y="16" Width="328" Height="42"
                    Text="Setup will ask {display} to close before updating to {display_version}. Your installation folder, user scope and application data will be kept." />
                <Control Id="Location" Type="Text" X="16" Y="60" Width="328" Height="44" Text="[ALCOMDROOT]" />
                <Control Id="Update" Type="PushButton" X="214" Y="112" Width="61" Height="23" Text="Update">
                    <Publish Event="EndDialog" Value="Return" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="112" Width="61" Height="23" Default="yes" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
            <Dialog Id="RepairInstalled" Width="360" Height="126" Title="{display} Setup">
                <Control Id="Instruction" Type="Text" X="16" Y="16" Width="320" Height="40"
                    Text="Repair the installed {display} program files and shortcuts. Your application data will be kept." />
                <Control Id="Remove" Type="PushButton" X="125" Y="91" Width="79" Height="23" Text="Uninstall…">
                    <Publish Event="NewDialog" Value="RemoveInstalled" />
                </Control>
                <Control Id="Repair" Type="PushButton" X="214" Y="91" Width="61" Height="23" Default="yes" Text="Repair">
                    <Publish Property="REINSTALLMODE" Value="amus" Order="1" />
                    <Publish Property="REINSTALL" Value="ALL" Order="2" />
                    <Publish Event="EndDialog" Value="Return" Order="3" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="91" Width="61" Height="23" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
        </UI>
    </Package>
</Wix>
"#
    ))
}
