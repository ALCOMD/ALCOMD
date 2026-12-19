use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::Command;

use alcomd_updater::distribution::Candidate;
use anyhow::{Context, ensure};
use serde::Deserialize;

use super::{ProductConfig, package::Variant, publish_file};

pub(super) const PACKAGE_DIRECTORY: &str = "msix-root";
const MANIFEST: &str = "AppxManifest.xml";
const FIXTURE_NAME: &str = "ALCOMD.DevelopmentFixture";
const FIXTURE_PUBLISHER: &str = "CN=ALCOMD Packaging Test";
const LOGOS: [(&str, &[u8]); 3] = [
    ("StoreLogo.png", include_bytes!("msix/StoreLogo.png")),
    (
        "Square44x44Logo.png",
        include_bytes!("msix/Square44x44Logo.png"),
    ),
    (
        "Square150x150Logo.png",
        include_bytes!("msix/Square150x150Logo.png"),
    ),
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Identity {
    name: String,
    publisher: String,
    publisher_display_name: String,
    package_family_name: String,
}

impl Identity {
    pub(super) fn read(path: &Path) -> anyhow::Result<Self> {
        let (file, _) = alcomd_platform::open_plain_file(path)?;
        let mut data = Vec::new();
        file.take(8193).read_to_end(&mut data)?;
        ensure!(data.len() <= 8192, "MSIX identity file is too large");
        serde_json::from_slice(&data).context("parse the reviewed MSIX identity")
    }

    #[cfg(windows)]
    pub(super) fn fixture() -> anyhow::Result<Self> {
        Ok(Self {
            name: FIXTURE_NAME.into(),
            publisher: FIXTURE_PUBLISHER.into(),
            publisher_display_name: "ALCOMD Packaging Test".into(),
            package_family_name: alcomd_platform::windows_package_family_from_identity(
                FIXTURE_NAME,
                FIXTURE_PUBLISHER,
            )?,
        })
    }

    pub(crate) fn validate(&self, fixture: bool) -> anyhow::Result<()> {
        ensure!(
            (3..=50).contains(&self.name.len())
                && self
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
                && !self.publisher.is_empty()
                && self.publisher.encode_utf16().count() <= 2048
                && self.publisher.trim() == self.publisher
                && !self.publisher.chars().any(char::is_control)
                && !self.publisher_display_name.is_empty()
                && self.publisher_display_name.encode_utf16().count() <= 256
                && self.publisher_display_name.trim() == self.publisher_display_name
                && !self.publisher_display_name.chars().any(char::is_control),
            "invalid MSIX Name, Publisher or PublisherDisplayName"
        );
        if fixture {
            ensure!(
                self.name == FIXTURE_NAME && self.publisher == FIXTURE_PUBLISHER,
                "an MSIX fixture must use the isolated development identity"
            );
        } else {
            ensure!(
                self.name != FIXTURE_NAME && self.publisher != FIXTURE_PUBLISHER,
                "the development identity cannot be used for an MSIX release"
            );
        }
        self.validate_family()
    }

    #[cfg(windows)]
    fn validate_family(&self) -> anyhow::Result<()> {
        let actual =
            alcomd_platform::windows_package_family_from_identity(&self.name, &self.publisher)?;
        ensure!(
            self.package_family_name == actual,
            "MSIX package family differs from its Windows identity"
        );
        Ok(())
    }

    #[cfg(not(windows))]
    fn validate_family(&self) -> anyhow::Result<()> {
        anyhow::bail!("validate the MSIX package family on Windows")
    }

    pub(super) fn family(&self) -> &str {
        &self.package_family_name
    }
}

pub(super) fn msix_version(
    version: &semver::Version,
    development_revision: Option<u16>,
) -> anyhow::Result<String> {
    ensure!(
        (1..=65535).contains(&version.major) && version.minor <= 65535 && version.patch <= 65535,
        "MSIX product version parts must fit in unsigned 16-bit fields"
    );
    ensure!(
        development_revision.is_none_or(|revision| revision != 0 && !version.pre.is_empty()),
        "the MSIX development revision requires a prerelease version"
    );
    Ok(format!(
        "{}.{}.{}.{}",
        version.major,
        version.minor,
        version.patch,
        development_revision.unwrap_or_default()
    ))
}

pub(super) fn export(
    layout: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    identity: &Identity,
    development_revision: Option<u16>,
) -> anyhow::Result<()> {
    let destination = layout.join(PACKAGE_DIRECTORY);
    let assets = destination.join("Assets");
    fs::create_dir(&assets)?;
    for (name, bytes) in LOGOS {
        publish_file(&assets, name, bytes)?;
    }
    publish_file(
        &destination,
        MANIFEST,
        manifest(product, candidate, identity, development_revision)?.as_bytes(),
    )
}

pub(super) fn verify_runtime_family(
    runtime: &Path,
    product: &ProductConfig,
    identity: &Identity,
) -> anyhow::Result<()> {
    for program in [
        &product.binaries.gui,
        &product.binaries.cli,
        &product.binaries.daemon,
        &product.binaries.updater,
    ] {
        let path = runtime.join(format!("{program}.exe"));
        verify_binary_family(&path, identity)
            .with_context(|| format!("review MSIX family in signed {program}"))?;
    }
    Ok(())
}

pub(super) fn verify_binary_family(path: &Path, identity: &Identity) -> anyhow::Result<()> {
    let marker = format!("ALCOMD-MSIX-PACKAGE-FAMILY\0{}\0", identity.family());
    ensure!(
        binary_has_marker(path, marker.as_bytes())?,
        "binary was not compiled for the reviewed MSIX package family"
    );
    Ok(())
}

fn binary_has_marker(path: &Path, marker: &[u8]) -> anyhow::Result<bool> {
    let (mut file, _) = alcomd_platform::open_plain_file(path)?;
    let mut buffer = [0; 65536];
    let size = file.metadata()?.len();
    let mut offset = 0;
    while offset < size {
        let count = (size - offset).min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..count])?;
        if buffer[..count]
            .windows(marker.len())
            .any(|bytes| bytes == marker)
        {
            return Ok(true);
        }
        if offset + count as u64 == size {
            break;
        }
        offset = file.seek(SeekFrom::Current(1 - marker.len() as i64))?;
    }
    Ok(false)
}

fn manifest(
    product: &ProductConfig,
    candidate: &Candidate,
    identity: &Identity,
    development_revision: Option<u16>,
) -> anyhow::Result<String> {
    let name = xml(&identity.name);
    let publisher = xml(&identity.publisher);
    let display = xml(&product.product.display_name);
    let publisher_display = xml(&identity.publisher_display_name);
    let version = msix_version(&candidate.version, development_revision)?;
    let runtime = format!("runtime\\{}", xml(&candidate.version.to_string()));
    let gui = format!("{runtime}\\{}.exe", xml(&product.binaries.gui));
    let cli = format!("{runtime}\\{}.exe", xml(&product.binaries.cli));
    let cli_alias = format!("{}.exe", xml(&product.binaries.cli));
    let data = xml(&product.identity.data_directory);
    let mut protocols = String::new();
    for protocol in [&*product.identity.uri_scheme, "vcc", "alcom"] {
        writeln!(
            protocols,
            r#"                <uap:Extension Category="windows.protocol">
                    <uap:Protocol Name="{}">
                        <uap:DisplayName>{display}</uap:DisplayName>
                    </uap:Protocol>
                </uap:Extension>"#,
            xml(protocol)
        )?;
    }
    let files = [
        (
            product.formats.repository_list_extension.as_str(),
            "Repository list",
        ),
        (
            product.formats.template_extension.as_str(),
            "Project template",
        ),
        (
            product.formats.extension_extension.as_str(),
            "Extension package",
        ),
        ("alcomrepositories", "Repository list"),
        ("alcomtemplate", "Project template"),
    ];
    let mut file_associations = String::new();
    for (imported_ext, label) in files {
        let imported_ext = xml(imported_ext);
        writeln!(
            file_associations,
            r#"                <uap:Extension Category="windows.fileTypeAssociation">
                    <uap:FileTypeAssociation Name="{imported_ext}">
                        <uap:DisplayName>{display} {label}</uap:DisplayName>
                        <uap:SupportedFileTypes>
                            <uap:FileType>.{imported_ext}</uap:FileType>
                        </uap:SupportedFileTypes>
                    </uap:FileTypeAssociation>
                </uap:Extension>"#
        )?;
    }
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
    xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
    xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
    xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
    xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
    xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
    xmlns:virtualization="http://schemas.microsoft.com/appx/manifest/virtualization/windows10"
    IgnorableNamespaces="uap uap3 uap10 desktop rescap virtualization">
    <Identity Name="{name}" Publisher="{publisher}" Version="{version}" ProcessorArchitecture="x64" />
    <Properties>
        <DisplayName>{display}</DisplayName>
        <PublisherDisplayName>{publisher_display}</PublisherDisplayName>
        <Logo>Assets\StoreLogo.png</Logo>
        <virtualization:FileSystemWriteVirtualization>
            <virtualization:ExcludedDirectories>
                <virtualization:ExcludedDirectory>$(KnownFolder:LocalAppData)\{data}</virtualization:ExcludedDirectory>
            </virtualization:ExcludedDirectories>
        </virtualization:FileSystemWriteVirtualization>
    </Properties>
    <Dependencies>
        <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.22000.0" MaxVersionTested="10.0.26100.0" />
    </Dependencies>
    <Resources><Resource Language="en-us" /></Resources>
    <Applications>
        <Application Id="Desktop" Executable="{gui}" EntryPoint="Windows.FullTrustApplication"
            uap10:RuntimeBehavior="packagedClassicApp" uap10:TrustLevel="mediumIL">
            <uap:VisualElements DisplayName="{display}" Description="{display}"
                Square44x44Logo="Assets\Square44x44Logo.png" Square150x150Logo="Assets\Square150x150Logo.png"
                BackgroundColor="transparent" />
            <Extensions>
{protocols}{file_associations}                <uap3:Extension Category="windows.appExecutionAlias" Executable="{cli}" EntryPoint="Windows.FullTrustApplication">
                    <uap3:AppExecutionAlias>
                        <desktop:ExecutionAlias Alias="{cli_alias}" />
                    </uap3:AppExecutionAlias>
                </uap3:Extension>
            </Extensions>
        </Application>
    </Applications>
    <Capabilities>
        <rescap:Capability Name="runFullTrust" />
        <rescap:Capability Name="unvirtualizedResources" />
    </Capabilities>
</Package>
"#
    ))
}

pub(super) fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn verify_asset(
    makeappx: &Path,
    asset: &Path,
    unpacked: &Path,
    expected: &Path,
    candidate: &Candidate,
    variant: Variant<'_>,
    manifest_sha256: [u8; 32],
) -> anyhow::Result<()> {
    let status = Command::new(alcomd_platform::external_filesystem_path(makeappx).as_ref())
        .args(["unpack", "/p"])
        .arg(alcomd_platform::external_filesystem_path(asset).as_ref())
        .arg("/d")
        .arg(alcomd_platform::external_filesystem_path(unpacked).as_ref())
        .arg("/o")
        .status()
        .context("start MakeAppx for offline MSIX inspection")?;
    ensure!(
        status.success(),
        "MakeAppx could not inspect the assembled MSIX"
    );
    let runtime = unpacked.join("runtime").join(candidate.version.to_string());
    ensure!(
        variant.verify(&runtime, candidate)?.manifest_sha256 == manifest_sha256,
        "assembled MSIX differs from the verified product payload"
    );
    let paths = [MANIFEST]
        .into_iter()
        .map(str::to_owned)
        .chain(LOGOS.into_iter().map(|(name, _)| format!("Assets/{name}")));
    for relative in paths {
        let expected = fs::read(expected.join(&relative))?;
        let (actual, _) = alcomd_platform::open_plain_file(&unpacked.join(&relative))?;
        let mut bytes = Vec::new();
        actual
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            expected == bytes,
            "assembled MSIX asset {relative} differs from the reviewed layout"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcomd_updater::distribution::Target;

    #[test]
    fn development_revision_orders_equal_display_versions_without_changing_store_version()
    -> anyhow::Result<()> {
        let prerelease = "4.1.2-beta.7".parse()?;
        assert_eq!(msix_version(&prerelease, Some(17))?, "4.1.2.17");
        assert_eq!(msix_version(&prerelease, Some(18))?, "4.1.2.18");
        assert!(msix_version(&prerelease, Some(0)).is_err());
        let stable = "4.1.2".parse()?;
        assert_eq!(msix_version(&stable, None)?, "4.1.2.0");
        assert!(msix_version(&stable, Some(18)).is_err());
        Ok(())
    }

    #[test]
    fn manifest_uses_the_frozen_store_publisher_display_name() -> anyhow::Result<()> {
        let product: ProductConfig = toml::from_str(include_str!("../../../alcomd.product.toml"))?;
        let candidate = Candidate {
            target: Target::Windows,
            version: product.product.version.parse()?,
            source_commit: "0".repeat(40),
        };
        let identity = &product.windows_msix;
        #[cfg(windows)]
        identity.validate(false)?;
        let source = manifest(&product, &candidate, identity, None)?;
        for extension in product.formats.desktop_extensions() {
            assert!(source.contains(&format!("<uap:FileType>.{extension}</uap:FileType>")));
        }
        for protocol in [product.identity.uri_scheme.as_str(), "vcc", "alcom"] {
            assert!(source.contains(&format!(r#"<uap:Protocol Name="{protocol}">"#)));
        }
        assert!(source.contains(&format!("Name=\"{}\"", xml(&identity.name))));
        assert!(source.contains(&format!("Publisher=\"{}\"", xml(&identity.publisher))));
        assert!(source.contains(&format!(
            "<PublisherDisplayName>{}</PublisherDisplayName>",
            xml(&identity.publisher_display_name)
        )));
        let display = xml(&product.product.display_name);
        assert!(source.contains(&format!("<DisplayName>{display}</DisplayName>")));
        assert!(source.contains(&format!(r#"<uap:VisualElements DisplayName="{display}""#)));
        assert_eq!(source.matches("<Application ").count(), 1);
        assert!(source.contains("<Application Id=\"Desktop\""));
        assert!(source.contains("Category=\"windows.appExecutionAlias\""));
        assert!(source.contains("<desktop:ExecutionAlias Alias=\"alcomd-cli.exe\""));
        Ok(())
    }
}
