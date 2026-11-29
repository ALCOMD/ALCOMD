use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, VerifiedRuntime, WINDOWS_CRT_COMPANION_FILE,
    WINDOWS_CRT_FILE,
};
use alcomd_updater::hash_exact;
use anyhow::{Context, ensure};

use super::{
    ProductConfig, build::copy_component, msix::xml, native_package, package::Variant, publish_file,
};

pub(super) const WIX_VERSION: &str = "7.0.1";
pub(super) const AUTHORING: &str = "product.wxs";
const ACTIVE_RUNTIME: &str = "active-runtime-v1";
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
            &runtime.join(format!("{}.exe", product.binaries.bootstrap)),
            &preflight_target,
        )?;
    }
    let bin = layout.join("bin");
    fs::create_dir(&bin)?;
    let cli = format!("{}.exe", product.binaries.cli);
    for relative in [cli.as_str(), WINDOWS_CRT_FILE, WINDOWS_CRT_COMPANION_FILE] {
        // Synthetic manifests omit the app-local CRT; release manifests require both files.
        if release.is_none() && verified.file_sha256(relative).is_none() {
            continue;
        }
        let path = bin.join(relative);
        copy_component(&runtime.join(relative), &path)?;
        verified.verify_copy(relative, &path)?;
    }
    publish_file(
        layout,
        ACTIVE_RUNTIME,
        format!("{}\n", candidate.version).as_bytes(),
    )?;
    let source = authoring(product, candidate, verified, release.is_none())?;
    publish_file(layout, AUTHORING, source.as_bytes())
}

pub(super) fn verify_asset(
    wix: &Path,
    asset: &Path,
    inspection: &Path,
    layout: &Path,
    product: &ProductConfig,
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

    let runtime = layout.join("runtime").join(candidate.version.to_string());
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
    let cli = format!("{}.exe", product.binaries.cli);
    for (index, relative) in [cli.as_str(), WINDOWS_CRT_FILE, WINDOWS_CRT_COMPANION_FILE]
        .into_iter()
        .enumerate()
    {
        if !readback.variant.is_fixture() || verified.file_sha256(relative).is_some() {
            verified.verify_copy(relative, &files.join(format!("StableFile{index}")))?;
        }
    }
    verify_same_file(
        &layout.join(ACTIVE_RUNTIME),
        &files.join("ActiveRuntimeSelector"),
    )?;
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
    let mut extension_components = String::new();
    let mut references = String::new();
    let mut binary_ids = BTreeMap::new();
    let runtime_version = xml(&candidate.version.to_string());
    for (index, relative) in verified
        .files()
        .chain([MANIFEST_NAME, SIGNATURE_NAME])
        .enumerate()
    {
        let file_id = format!("RuntimeFile{index}");
        let component_id = format!("RuntimeComponent{index}");
        let source = format!(
            "runtime\\{runtime_version}\\{}",
            xml(&relative.replace('/', "\\"))
        );
        let leaf = relative.strip_prefix("extensions/").unwrap_or(relative);
        ensure!(
            !leaf.is_empty()
                && leaf
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)),
            "unsupported MSI runtime path"
        );
        let destination = if relative.starts_with("extensions/") {
            &mut extension_components
        } else {
            &mut runtime_components
        };
        writeln!(
            destination,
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
    let mut stable_components = String::new();
    let cli = format!("{}.exe", product.binaries.cli);
    for (index, relative) in [cli.as_str(), WINDOWS_CRT_FILE, WINDOWS_CRT_COMPANION_FILE]
        .into_iter()
        .enumerate()
        .filter(|(_, name)| !fixture || verified.file_sha256(name).is_some())
    {
        writeln!(
            stable_components,
            r#"                <Component Id="StableComponent{index}" Guid="*" Bitness="always64">
                    <File Id="StableFile{index}" Source="bin\{}" KeyPath="yes" />
                </Component>"#,
            xml(relative)
        )?;
        writeln!(
            references,
            r#"            <ComponentRef Id="StableComponent{index}" />"#
        )?;
    }
    let install_name = xml(&format!("{} MSI", product.identity.install_directory));
    let display = if fixture {
        format!("{} Packaging Fixture", product.product.display_name)
    } else {
        product.product.display_name.clone()
    };
    let display = xml(&display);
    let publisher = xml(&product.product.publisher_name);
    let version = msi_version(&candidate.version)?;
    let upgrade_code = xml(&product.identity.windows_msi_upgrade_code);
    let family = xml(&product.product.family_name);
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
    <Package Name="{display}" Manufacturer="{publisher}" Version="{version}"
        UpgradeCode="{upgrade_code}" Scope="perUserOrMachine" InstallerVersion="500">
        <MajorUpgrade Schedule="afterInstallInitialize" DowngradeErrorMessage="A newer version of {display} is already installed." />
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

        <StandardDirectory Id="ProgramFiles64Folder">
            <Directory Id="ALCOMDROOT" Name="{install_name}">
                <Component Id="ActiveRuntime" Guid="*" Bitness="always64">
                    <File Id="ActiveRuntimeSelector" Source="{ACTIVE_RUNTIME}" KeyPath="yes" />
                </Component>
                <Directory Id="RuntimeContainer" Name="runtime">
                    <Directory Id="RuntimeVersion" Name="{runtime_version}">
{runtime_components}                        <Directory Id="RuntimeExtensions" Name="extensions">
{extension_components}                        </Directory>
                    </Directory>
                </Directory>
                <Directory Id="StableBin" Name="bin">
{stable_components}                </Directory>
            </Directory>
        </StandardDirectory>
        <StandardDirectory Id="ProgramMenuFolder">
            <Component Id="DesktopShortcut" Guid="*" Bitness="always64">
                <Shortcut Id="LaunchALCOMD" Name="{display}" Target="[#{gui_id}]" WorkingDirectory="RuntimeVersion" />
                <RegistryValue Root="HKMU" Key="Software\{publisher}\{family}\Msi" Name="Desktop" Type="integer" Value="1" KeyPath="yes" />
            </Component>
        </StandardDirectory>
        <Feature Id="Product" Title="{display}" Level="1" AllowAbsent="no">
            <ComponentRef Id="ActiveRuntime" />
            <ComponentRef Id="DesktopShortcut" />
{references}        </Feature>
        <SetProperty Id="ARPINSTALLLOCATION" Value="[ALCOMDROOT]" After="CostFinalize" Sequence="execute" />

        <Binary Id="ALCOMDPreflight" SourceFile="{PREFLIGHT_BINARY}" />
        <CustomAction Id="CheckUserInteractive" BinaryRef="ALCOMDPreflight" ExeCommand="check-install-conflicts --channel msi --interactive" Return="check" />
        <CustomAction Id="CheckMachineInteractive" BinaryRef="ALCOMDPreflight" ExeCommand="check-install-conflicts --channel msi --machine --interactive" Return="check" />
        <CustomAction Id="CheckUserExecute" BinaryRef="ALCOMDPreflight" ExeCommand="check-install-conflicts --channel msi" Return="check" />
        <CustomAction Id="CheckMachineExecute" BinaryRef="ALCOMDPreflight" ExeCommand="check-install-conflicts --channel msi --machine" Return="check" />

        <InstallUISequence>
            <Show Dialog="SelectScope" Before="CostInitialize" Condition="NOT Installed AND UILevel = 5" />
            <Custom Action="CheckUserInteractive" After="CostFinalize" Condition="UILevel = 5 AND ALLUSERS &lt;&gt; 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="CheckMachineInteractive" After="CheckUserInteractive" Condition="UILevel = 5 AND ALLUSERS = 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
        </InstallUISequence>
        <InstallExecuteSequence>
            <Custom Action="CheckUserExecute" After="InstallValidate" Condition="ALLUSERS &lt;&gt; 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
            <Custom Action="CheckMachineExecute" After="CheckUserExecute" Condition="ALLUSERS = 1 AND NOT (REMOVE ~= &quot;ALL&quot;)" />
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
                <Control Id="Install" Type="PushButton" X="214" Y="145" Width="61" Height="23" Default="yes" Text="Install">
                    <Publish Property="ALLUSERS" Value="2" Order="1" />
                    <Publish Property="MSIINSTALLPERUSER" Value="1" Order="2" Condition="ALCOMD_SCOPE = &quot;CurrentUser&quot;" />
                    <Publish Property="MSIINSTALLPERUSER" Value="{{}}" Order="3" Condition="ALCOMD_SCOPE = &quot;AllUsers&quot;" />
                    <Publish Event="EndDialog" Value="Return" Order="4" />
                </Control>
                <Control Id="Cancel" Type="PushButton" X="285" Y="145" Width="61" Height="23" Cancel="yes" Text="Cancel">
                    <Publish Event="EndDialog" Value="Exit" />
                </Control>
            </Dialog>
        </UI>
    </Package>
</Wix>
"#
    ))
}
