//! Selects an update from the release catalog and authenticates the downloaded package.

use std::path::Path;

use anyhow::{Context, anyhow, ensure};
use ed25519_dalek::Signature;
use semver::Version;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::distribution::Target;
use crate::{Channel, PRODUCT, decode_hex, release_trust};

mod desktop;
pub use desktop::{
    desktop_update_failed, desktop_update_storage_location, prepare_desktop_update_storage,
    record_desktop_update_failure,
};

pub const RELEASE_CATALOG_PATH: &str = "/api/v1/updates/manifest.json";
pub const MAX_UPDATE_RESPONSE_BYTES: usize = 64 * 1024;
pub const ASSET_SIGNATURE_DOMAIN: &[u8] = b"ALCOMD release asset v1\0";
pub const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_URL_BYTES: usize = 2048;
pub const OFFICIAL_HOSTS: &[&str] = &["github.com", "release-assets.githubusercontent.com"];
pub const MIRROR_HOSTS: &[&str] = &["gitee.com", "foruda.gitee.com"];

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "camelCase")]
pub enum DownloadPreference {
    #[default]
    OfficialOnly,
    PreferOfficial,
    PreferMirror,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum UpdateFormat {
    Inno,
    Msi,
    Deb,
    Appimage,
}

impl UpdateFormat {
    const fn target(self) -> Target {
        match self {
            Self::Inno | Self::Msi => Target::Windows,
            Self::Appimage | Self::Deb => Target::Linux,
        }
    }

    const fn identity(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Inno => ("windows", "x86_64", "inno"),
            Self::Msi => ("windows", "x86_64", "msi"),
            Self::Deb => ("linux", "x86_64", "deb"),
            Self::Appimage => ("linux", "x86_64", "appimage"),
        }
    }

    const fn asset_suffix(self) -> &'static str {
        match self {
            Self::Inno => "windows_x86_64_setup.exe",
            Self::Msi => "windows_x86_64.msi",
            Self::Deb => "linux_amd64.deb",
            Self::Appimage => "linux_x86_64.AppImage",
        }
    }

    #[cfg(windows)]
    pub fn for_windows(channel: alcomd_platform::WindowsInstallChannel) -> Option<Self> {
        use alcomd_platform::WindowsInstallChannel;
        match channel {
            WindowsInstallChannel::Inno => Some(Self::Inno),
            WindowsInstallChannel::Msi => Some(Self::Msi),
            WindowsInstallChannel::Msix => None,
        }
    }
}

pub fn deb_version(version: &Version) -> String {
    let base = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if version.pre.is_empty() {
        format!("{base}-1")
    } else {
        format!("{base}~{}-1", version.pre)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateStream {
    pub channel: Channel,
    pub target: Target,
    pub format: UpdateFormat,
}

pub struct UpdateRequest<'a> {
    pub stream: UpdateStream,
    pub installed_version: &'a Version,
    pub preference: DownloadPreference,
}

pub struct UpdateOffer {
    version: Version,
    stream: UpdateStream,
    asset: UpdateAsset,
}

impl UpdateOffer {
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn channel(&self) -> Channel {
        self.stream.channel
    }

    pub fn format(&self) -> UpdateFormat {
        self.stream.format
    }

    pub fn asset(&self) -> &UpdateAsset {
        &self.asset
    }
}

pub struct UpdateAsset {
    name: String,
    official: Url,
    mirror: Option<Url>,
    signature: Signature,
}

impl UpdateAsset {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn urls(&self, preference: DownloadPreference) -> [Option<&Url>; 2] {
        match preference {
            DownloadPreference::OfficialOnly => [Some(&self.official), None],
            DownloadPreference::PreferOfficial => [Some(&self.official), self.mirror.as_ref()],
            DownloadPreference::PreferMirror if self.mirror.is_some() => {
                [self.mirror.as_ref(), Some(&self.official)]
            }
            DownloadPreference::PreferMirror => [Some(&self.official), None],
        }
    }

    pub fn verify_digest(&self, digest: &[u8; 32]) -> anyhow::Result<()> {
        release_trust()?
            .verify_strict(
                &asset_signature_message(&self.name, digest),
                &self.signature,
            )
            .context("product update package signature is invalid")
    }

    pub fn verify_file(&self, path: &Path) -> anyhow::Result<VerifiedPackage> {
        let (file, _) = alcomd_platform::open_plain_file(path)?;
        let bytes = file.metadata()?.len();
        ensure!(
            (1..=MAX_ASSET_BYTES).contains(&bytes),
            "invalid update package size"
        );
        let sha256 = crate::hash_exact(file, bytes)?;
        self.verify_digest(&sha256)?;
        Ok(VerifiedPackage { bytes, sha256 })
    }
}

pub struct VerifiedPackage {
    pub bytes: u64,
    pub sha256: [u8; 32],
}

pub fn asset_signature_message(name: &str, digest: &[u8; 32]) -> Vec<u8> {
    let mut message = Vec::with_capacity(ASSET_SIGNATURE_DOMAIN.len() + name.len() + 33);
    message.extend_from_slice(ASSET_SIGNATURE_DOMAIN);
    message.extend_from_slice(name.as_bytes());
    message.push(0);
    message.extend_from_slice(digest);
    message
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    releases: Channels,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Channels {
    stable: Option<Release>,
    beta: Option<Release>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Release {
    version: String,
    published_at: String,
    assets: Vec<CatalogAsset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CatalogAsset {
    platform: String,
    arch: String,
    format: String,
    official_url: String,
    mirror_url: Option<String>,
    signature: Option<String>,
}

#[derive(Deserialize)]
struct Product {
    product: ProductName,
}

#[derive(Deserialize)]
struct ProductName {
    family_name: String,
    homepage_url: String,
}

fn metadata() -> anyhow::Result<ProductName> {
    Ok(toml::from_str::<Product>(PRODUCT)
        .context("invalid embedded product metadata")?
        .product)
}

pub fn product_update_origin() -> anyhow::Result<Url> {
    Url::parse(&metadata()?.homepage_url).context("invalid embedded product update origin")
}

pub fn select_update(
    bytes: &[u8],
    request: &UpdateRequest<'_>,
) -> anyhow::Result<Option<UpdateOffer>> {
    ensure!(
        bytes.len() <= MAX_UPDATE_RESPONSE_BYTES,
        "release catalog exceeds size limit"
    );
    ensure!(
        request.stream.target == request.stream.format.target(),
        "update target and format differ"
    );
    let catalog: Catalog = serde_json::from_slice(bytes).context("invalid release catalog")?;
    let (platform, arch, format) = request.stream.format.identity();
    let mut selected: Option<UpdateOffer> = None;
    let channels = [
        (Channel::Stable, catalog.releases.stable),
        (Channel::Beta, catalog.releases.beta),
    ];
    for (channel, release) in channels {
        if channel == Channel::Beta && request.stream.channel == Channel::Stable {
            continue;
        }
        let Some(release) = release else { continue };
        ensure!(
            release.version.len() <= 80,
            "invalid release version length"
        );
        let version = Version::parse(&release.version).context("invalid release version")?;
        ensure!(
            version.to_string() == release.version
                && version.build.is_empty()
                && (version.pre.is_empty() == (channel == Channel::Stable)),
            "release version does not match its channel"
        );
        chrono::DateTime::parse_from_rfc3339(&release.published_at)
            .context("invalid release date")?;
        if version.cmp_precedence(request.installed_version).is_le()
            || selected
                .as_ref()
                .is_some_and(|offer| version.cmp_precedence(offer.version()).is_le())
        {
            continue;
        }
        let mut candidates = release.assets.into_iter().filter(|entry| {
            entry.platform == platform && entry.arch == arch && entry.format == format
        });
        let Some(entry) = candidates.next() else {
            continue;
        };
        ensure!(candidates.next().is_none(), "duplicate release package");
        let name = format!(
            "{}_{}_{}",
            metadata()?.family_name,
            version,
            request.stream.format.asset_suffix()
        );
        let official = validate_package_url(&entry.official_url, OFFICIAL_HOSTS, &name)?;
        let mirror = entry
            .mirror_url
            .as_deref()
            .map(|url| validate_package_url(url, MIRROR_HOSTS, &name))
            .transpose()?;
        let signature = entry
            .signature
            .context("update package signature is missing")?;
        ensure!(
            signature.len() == 128
                && signature
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid update package signature encoding"
        );
        let signature = Signature::from_bytes(&decode_hex(&signature)?);
        selected = Some(UpdateOffer {
            version,
            stream: request.stream,
            asset: UpdateAsset {
                name,
                official,
                mirror,
                signature,
            },
        });
    }
    Ok(selected)
}

fn validate_package_url(value: &str, hosts: &[&str], name: &str) -> anyhow::Result<Url> {
    let url = validate_update_asset_url(value, hosts)?;
    ensure!(
        url.query().is_none() && url.path_segments().and_then(Iterator::last) == Some(name),
        "release download URL does not match the package name"
    );
    Ok(url)
}

pub struct InstalledProductUpdater {
    installed_version: Version,
    stream: UpdateStream,
}

impl InstalledProductUpdater {
    pub fn new(format: UpdateFormat, installed_version: &str) -> anyhow::Result<Self> {
        let installed_version: Version = installed_version.parse()?;
        let channel = if installed_version.pre.is_empty() {
            Channel::Stable
        } else {
            Channel::Beta
        };
        Ok(Self {
            installed_version,
            stream: UpdateStream {
                channel,
                target: format.target(),
                format,
            },
        })
    }

    pub fn request(&self, preference: DownloadPreference) -> UpdateRequest<'_> {
        UpdateRequest {
            stream: self.stream,
            installed_version: &self.installed_version,
            preference,
        }
    }

    pub fn staged_offer(&self, body: &[u8], version: &str) -> anyhow::Result<UpdateOffer> {
        let offer = select_update(body, &self.request(DownloadPreference::OfficialOnly))?
            .context("no applicable staged update")?;
        ensure!(
            offer.version().to_string() == version,
            "staged version changed"
        );
        Ok(offer)
    }

    #[cfg(windows)]
    pub fn launch_windows_installer(
        &self,
        offer: &UpdateOffer,
        storage: &Path,
        installation: &alcomd_platform::WindowsDesktopInstallation,
    ) -> anyhow::Result<(std::process::Child, std::fs::File)> {
        ensure!(
            Some(self.stream.format) == UpdateFormat::for_windows(installation.channel)
                && offer.format() == self.stream.format,
            "update package does not match the installed format"
        );
        ensure!(
            !alcomd_platform::windows_process_is_elevated()?,
            "open the desktop application without administrator privileges to launch the update"
        );
        let (storage, _) = alcomd_platform::resolve_plain_storage_directory(storage)?;
        let asset = storage.join(offer.asset().name());
        let held = alcomd_platform::hold_windows_release_asset(&asset)?;
        offer.asset().verify_file(&asset)?;
        let child = windows_installer_command(&asset, installation)?
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("Windows could not start the verified installation package")?;
        // Windows Installer opens the MSI after CreateProcess returns.
        Ok((child, held))
    }
}

#[cfg(windows)]
fn windows_installer_command(
    asset: &Path,
    installation: &alcomd_platform::WindowsDesktopInstallation,
) -> anyhow::Result<std::process::Command> {
    use alcomd_platform::{WindowsInstallChannel, external_filesystem_path};
    use std::process::Command;
    match installation.channel {
        WindowsInstallChannel::Inno => {
            let mut directory = std::ffi::OsString::from("/DIR=");
            directory.push(external_filesystem_path(&installation.location).as_os_str());
            let mut cmd = Command::new(asset);
            cmd.current_dir(asset.parent().context("missing installer directory")?)
                .arg(if installation.all_users {
                    "/ALLUSERS"
                } else {
                    "/CURRENTUSER"
                })
                .arg(directory);
            Ok(cmd)
        }
        WindowsInstallChannel::Msi => {
            let executable = alcomd_platform::windows_installer_executable()?;
            let mut cmd = Command::new(&executable);
            cmd.current_dir(executable.parent().context("missing system directory")?)
                .arg("/i")
                .arg(external_filesystem_path(asset).as_os_str())
                .args(["/norestart", "ALCOMD_UPDATE=1"]);
            if installation.all_users {
                cmd.arg("ALLUSERS=1");
            } else {
                cmd.args(["ALLUSERS=2", "MSIINSTALLPERUSER=1"]);
            }
            Ok(cmd)
        }
        WindowsInstallChannel::Msix => anyhow::bail!("Microsoft Store manages this installation"),
    }
}

#[cfg(target_os = "linux")]
pub fn accept_portable_product_update(
    bytes: &[u8],
    asset: &Path,
    channel: Channel,
    installed_version: &Version,
) -> anyhow::Result<(UpdateOffer, VerifiedPackage)> {
    let offer = select_update(
        bytes,
        &UpdateRequest {
            stream: UpdateStream {
                channel,
                target: Target::Linux,
                format: UpdateFormat::Appimage,
            },
            installed_version,
            preference: DownloadPreference::OfficialOnly,
        },
    )?
    .context("no applicable AppImage update")?;
    let verified = offer.asset().verify_file(asset)?;
    Ok((offer, verified))
}

/// Checks an absolute asset URL against the approved host list. Apply this to
/// every resolved redirect before requesting it.
pub fn validate_update_asset_url(raw: &str, allowed_hosts: &[&str]) -> anyhow::Result<Url> {
    let authority = raw
        .strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .ok_or_else(|| anyhow!("product update asset URL must use HTTPS"))?;
    ensure!(
        raw.len() <= MAX_URL_BYTES
            && !authority.is_empty()
            && !authority.contains('@')
            && raw
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte))
            && raw.split('%').skip(1).all(|tail| tail
                .as_bytes()
                .get(..2)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))),
        "invalid product update asset URL"
    );
    let url = Url::parse(raw).map_err(|_| anyhow!("invalid product update asset URL"))?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.port_or_known_default() == Some(443)
            && url.host_str().is_some_and(|host| {
                allowed_hosts
                    .iter()
                    .any(|allowed| host.eq_ignore_ascii_case(allowed))
            }),
        "product update asset URL violates the download policy"
    );
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    fn catalog(version: &str, mirror: bool, signature: String) -> Vec<u8> {
        let file = format!("ALCOMD_{version}_windows_x86_64_setup.exe");
        let mut asset = json!({
            "platform": "windows", "arch": "x86_64", "format": "inno",
            "officialUrl": format!("https://github.com/ALCOMD/ALCOMD/releases/download/v{version}/{file}"),
            "signature": signature,
        });
        if mirror {
            asset["mirrorUrl"] = json!(format!(
                "https://gitee.com/test/releases/releases/download/v{version}/{file}"
            ));
        }
        serde_json::to_vec(&json!({"releases": {"stable": {
            "version": version, "publishedAt": "2026-12-11T00:00:00Z", "assets": [asset]
        }}}))
        .expect("serialize release fixture")
    }

    #[test]
    fn msi_selects_only_the_signed_native_package_from_a_mixed_release() -> anyhow::Result<()> {
        let key = SigningKey::from_bytes(&[19; 32]);
        let name = "ALCOMD_4.0.1_windows_x86_64.msi";
        let digest = Sha256::digest(b"MSI fixture").into();
        let signature = key.sign(&asset_signature_message(name, &digest));
        let mut release: serde_json::Value =
            serde_json::from_slice(&catalog("4.0.1", false, "00".repeat(64)))?;
        let assets = &mut release["releases"]["stable"]["assets"];
        assets.as_array_mut().expect("assets").push(json!({
            "platform": "windows", "arch": "x86_64", "format": "msi",
            "officialUrl": format!("https://github.com/ALCOMD/ALCOMD/releases/download/v4.0.1/{name}"),
            "signature": crate::distribution::format_digest(&signature.to_bytes()),
        }));
        let updater = InstalledProductUpdater::new(UpdateFormat::Msi, "4.0.0")?;
        let body = serde_json::to_vec(&release)?;
        let offer = updater.staged_offer(&body, "4.0.1")?;
        assert_eq!(offer.format(), UpdateFormat::Msi);
        assert_eq!(offer.asset().name(), name);
        let public = key.verifying_key();
        public.verify_strict(
            &asset_signature_message(name, &digest),
            &offer.asset().signature,
        )?;
        let exe = InstalledProductUpdater::new(UpdateFormat::Inno, "4.0.0")?
            .staged_offer(&body, "4.0.1")?;
        assert!(
            public
                .verify_strict(
                    &asset_signature_message(exe.asset().name(), &digest),
                    &offer.asset().signature
                )
                .is_err()
        );
        assert!(updater.staged_offer(&body, "4.0.2").is_err());
        assert!(
            InstalledProductUpdater::new(UpdateFormat::Msi, "4.0.1")?
                .staged_offer(&body, "4.0.1")
                .is_err()
        );
        for invalid in [
            json!({"signature": null}),
            json!({"officialUrl": "https://github.com/ALCOMD/ALCOMD/releases/download/v4.0.1/ALCOMD_4.0.1_windows_x86_64_setup.exe"}),
        ] {
            let mut changed = release.clone();
            for (key, value) in invalid.as_object().expect("fixture") {
                changed["releases"]["stable"]["assets"][1][key] = value.clone();
            }
            assert!(
                updater
                    .staged_offer(&serde_json::to_vec(&changed)?, "4.0.1")
                    .is_err()
            );
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn msi_handoff_preserves_scope_and_path_without_a_shell_or_silent_install() -> anyhow::Result<()>
    {
        use alcomd_platform::{WindowsDesktopInstallation, WindowsInstallChannel};
        // The external path adapter only normalizes existing paths with a verified identity.
        let folder = std::env::temp_dir().join(format!("更新 & 下载 {}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder)?;
        let file = folder.join("package.msi");
        std::fs::File::create_new(&file)?;
        let canonical = file.canonicalize()?;
        let asset = canonical.as_path();
        let expected_path = canonical
            .to_str()
            .expect("fixture path")
            .strip_prefix(r"\\?\")
            .expect("canonical local file");
        let mut installation = WindowsDesktopInstallation {
            channel: WindowsInstallChannel::Msi,
            location: folder.canonicalize()?,
            all_users: false,
        };
        for all_users in [false, true] {
            installation.all_users = all_users;
            let cmd = windows_installer_command(asset, &installation)?;
            let system_installer = alcomd_platform::windows_installer_executable()?;
            assert!(system_installer.is_absolute());
            assert_eq!(cmd.get_program(), system_installer.as_os_str());
            assert_eq!(cmd.get_current_dir(), system_installer.parent());
            let mut args = vec!["/i", expected_path, "/norestart", "ALCOMD_UPDATE=1"];
            if all_users {
                args.push("ALLUSERS=1");
            } else {
                args.extend(["ALLUSERS=2", "MSIINSTALLPERUSER=1"]);
            }
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), args);
        }
        installation.channel = WindowsInstallChannel::Msix;
        assert!(windows_installer_command(asset, &installation).is_err());
        assert_eq!(UpdateFormat::for_windows(installation.channel), None);
        installation.channel = WindowsInstallChannel::Inno;
        let exe = asset.with_file_name("setup.exe");
        let cmd = windows_installer_command(&exe, &installation)?;
        assert_eq!(cmd.get_program(), exe.as_os_str());
        let dir_arg = format!(
            "/DIR={}",
            Path::new(expected_path)
                .parent()
                .expect("directory")
                .display()
        );
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["/ALLUSERS", dir_arg.as_str()]
        );
        std::fs::remove_file(file)?;
        std::fs::remove_dir(folder)?;
        Ok(())
    }

    #[test]
    fn staged_offer_requires_confirmed_newer_version_and_native_format() -> anyhow::Result<()> {
        let body = catalog("4.0.1", false, "00".repeat(64));
        let updater = InstalledProductUpdater::new(UpdateFormat::Inno, "4.0.0")?;
        assert_eq!(
            updater.staged_offer(&body, "4.0.1")?.asset().name(),
            "ALCOMD_4.0.1_windows_x86_64_setup.exe"
        );
        assert!(updater.staged_offer(&body, "4.0.2").is_err());
        assert!(
            InstalledProductUpdater::new(UpdateFormat::Inno, "4.0.1")?
                .staged_offer(&body, "4.0.1")
                .is_err()
        );
        assert!(
            InstalledProductUpdater::new(UpdateFormat::Appimage, "4.0.0")?
                .staged_offer(&body, "4.0.1")
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn selects_one_candidate_and_does_not_change_its_signature_when_switching_sources() {
        let key = SigningKey::from_bytes(&[37; 32]);
        let digest = Sha256::digest(b"original fixture").into();
        let signature = key.sign(&asset_signature_message(
            "ALCOMD_4.0.1_windows_x86_64_setup.exe",
            &digest,
        ));
        let catalog = catalog(
            "4.0.1",
            true,
            crate::distribution::format_digest(&signature.to_bytes()),
        );
        let installed = Version::parse("4.0.0").expect("installed fixture version");
        let request = UpdateRequest {
            stream: UpdateStream {
                channel: Channel::Stable,
                target: Target::Windows,
                format: UpdateFormat::Inno,
            },
            installed_version: &installed,
            preference: DownloadPreference::OfficialOnly,
        };
        let offer = select_update(&catalog, &request)
            .expect("valid release fixture")
            .expect("newer release candidate");
        let asset = offer.asset();
        let hosts = |preference| {
            asset
                .urls(preference)
                .map(|url| url.and_then(Url::host_str))
        };
        assert_eq!(
            hosts(DownloadPreference::OfficialOnly),
            [Some("github.com"), None]
        );
        assert_eq!(
            hosts(DownloadPreference::PreferOfficial),
            [Some("github.com"), Some("gitee.com")]
        );
        assert_eq!(
            hosts(DownloadPreference::PreferMirror),
            [Some("gitee.com"), Some("github.com")]
        );
        let public: VerifyingKey = key.verifying_key();
        assert!(
            public
                .verify_strict(
                    &asset_signature_message(asset.name(), &digest),
                    &asset.signature
                )
                .is_ok()
        );
        let tampered = Sha256::digest(b"modified fixture").into();
        assert!(
            public
                .verify_strict(
                    &asset_signature_message(asset.name(), &tampered),
                    &asset.signature
                )
                .is_err()
        );
        assert!(
            public
                .verify_strict(
                    &asset_signature_message("another.exe", &digest),
                    &asset.signature
                )
                .is_err()
        );
        let same_version = UpdateRequest {
            installed_version: offer.version(),
            ..request
        };
        assert!(
            select_update(&catalog, &same_version)
                .expect("valid same-version fixture")
                .is_none()
        );
    }
}
