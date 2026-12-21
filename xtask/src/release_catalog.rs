use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use alcomd_updater::{
    decode_hex, hash_exact,
    product_update::{MIRROR_HOSTS, asset_signature_message, validate_update_asset_url},
};
use anyhow::{Context, ensure};
use clap::Parser;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Parser)]
#[command(bin_name = "cargo xtask release-catalog")]
struct Arguments {
    #[arg(long)]
    input: PathBuf,
    #[arg(long)]
    output: PathBuf,
    #[arg(long, conflicts_with = "public_key")]
    prepare: bool,
    #[arg(long, required_unless_present = "prepare")]
    public_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    stable: Option<Release>,
    beta: Option<Release>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Release {
    version: Version,
    published_at: String,
    assets: Vec<Artifact>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Artifact {
    format: Format,
    file: PathBuf,
    signature: Option<String>,
    mirror_url: Option<String>,
    mirror_file: Option<PathBuf>,
    sparkle: Option<Sparkle>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Inno,
    Msi,
    Appimage,
    Deb,
    Dmg,
}

impl Format {
    const fn fields(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Inno => ("windows", "x86_64", "inno", "windows_x86_64_setup.exe"),
            Self::Msi => ("windows", "x86_64", "msi", "windows_x86_64.msi"),
            Self::Appimage => ("linux", "x86_64", "appimage", "linux_x86_64.AppImage"),
            Self::Deb => ("linux", "x86_64", "deb", "linux_amd64.deb"),
            Self::Dmg => ("macos", "aarch64", "dmg", "macos_aarch64.dmg"),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sparkle {
    build: u64,
    ed_signature: String,
}

struct Appcast {
    version: Version,
    official: String,
    mirror: Option<String>,
    sparkle: Sparkle,
    bytes: u64,
}

pub fn run(root: &Path) -> anyhow::Result<()> {
    let args = Arguments::parse_from(std::env::args_os().skip(1));
    let key = args
        .public_key
        .as_deref()
        .map(|value| -> anyhow::Result<_> { Ok(VerifyingKey::from_bytes(&decode_hex(value)?)?) })
        .transpose()?;
    let product: crate::ProductConfig = crate::read_toml(&root.join("alcomd.product.toml"))
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    let inventory: Inventory = serde_json::from_slice(&fs::read(&args.input)?)?;
    let input_root = args.input.parent().unwrap_or_else(|| Path::new("."));
    let repository = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    let mut releases = serde_json::Map::new();
    let mut signing_inputs = BTreeMap::new();
    let mut appcasts = BTreeMap::new();
    for (channel, release) in [("stable", inventory.stable), ("beta", inventory.beta)] {
        let Some(release) = release else { continue };
        ensure!(
            release.version.pre.is_empty() == (channel == "stable")
                && release.version.build.is_empty(),
            "release version does not match {channel}"
        );
        ensure!(
            !release.assets.is_empty(),
            "published release has no assets"
        );
        let mut assets = BTreeMap::new();
        for artifact in release.assets {
            let (platform, arch, format, suffix) = artifact.format.fields();
            let name = format!(
                "{}_{}_{}",
                product.product.family_name, release.version, suffix
            );
            let local = input_root.join(&artifact.file);
            let (size, digest) = fingerprint(&local)?;
            ensure!(
                local.file_name().and_then(|name| name.to_str()) == Some(&name),
                "expected release file {name}"
            );
            let official = format!("{repository}/releases/download/v{}/{name}", release.version);
            let mut entry = json!({"platform": platform, "arch": arch, "format": format, "officialUrl": official});
            if matches!(
                artifact.format,
                Format::Inno | Format::Msi | Format::Appimage | Format::Deb
            ) {
                let message = asset_signature_message(&name, &digest);
                if let Some(key) = &key {
                    let encoded = artifact
                        .signature
                        .as_deref()
                        .context("missing release asset signature")?;
                    ensure!(
                        encoded.len() == 128
                            && encoded
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                        "expected lowercase hexadecimal package signature"
                    );
                    let signature = Signature::from_bytes(&decode_hex(encoded)?);
                    key.verify_strict(&message, &signature)
                        .with_context(|| format!("invalid signature for {name}"))?;
                    entry["signature"] = json!(encoded);
                } else {
                    signing_inputs.insert(format!("{name}.signing-input"), message);
                }
            }
            match (&artifact.mirror_url, &artifact.mirror_file) {
                (Some(url), Some(file)) if key.is_some() => {
                    ensure!(
                        size <= 100_000_000,
                        "Gitee package exceeds the ordinary attachment limit"
                    );
                    let parsed = validate_update_asset_url(url, MIRROR_HOSTS)?;
                    ensure!(
                        parsed.host_str() == Some("gitee.com")
                            && parsed.query().is_none()
                            && parsed.path_segments().and_then(Iterator::last)
                                == Some(name.as_str()),
                        "mirror URL does not match {name}"
                    );
                    ensure!(
                        fingerprint(&input_root.join(file))? == (size, digest),
                        "mirror download differs from {name}"
                    );
                    entry["mirrorUrl"] = json!(url);
                }
                (None, None) | (Some(_), Some(_)) => {}
                _ => {
                    anyhow::bail!("provide both the mirror URL and its anonymously downloaded file")
                }
            }
            match (&artifact.format, artifact.sparkle) {
                (Format::Dmg, Some(sparkle)) => {
                    ensure!(
                        sparkle.build > 0
                            && !sparkle.ed_signature.is_empty()
                            && sparkle
                                .ed_signature
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)),
                        "invalid Sparkle build or EdDSA signature"
                    );
                    appcasts.insert(
                        channel,
                        Appcast {
                            version: release.version.clone(),
                            official,
                            mirror: artifact.mirror_url,
                            sparkle,
                            bytes: size,
                        },
                    );
                }
                (Format::Dmg, None) if key.is_some() => {
                    anyhow::bail!("DMG requires existing Sparkle signing output")
                }
                (_, Some(_)) => anyhow::bail!("only the DMG has Sparkle signing metadata"),
                _ => {}
            }
            ensure!(
                assets.insert(format, entry).is_none(),
                "duplicate {format} asset"
            );
        }
        releases.insert(
            channel.into(),
            json!({
                "version": release.version,
                "publishedAt": release.published_at,
                "assets": assets.into_values().collect::<Vec<Value>>(),
            }),
        );
    }
    if args.prepare {
        fs::create_dir(&args.output)?;
        for (name, message) in signing_inputs {
            fs::write(args.output.join(name), message)?;
        }
        return Ok(());
    }
    let json = serde_json::to_vec_pretty(&json!({"releases": releases}))?;
    ensure!(
        json.len() <= alcomd_updater::product_update::MAX_UPDATE_RESPONSE_BYTES,
        "release catalog exceeds client size limit"
    );
    fs::create_dir(&args.output)?;
    fs::write(args.output.join("manifest.json"), json)?;
    let stable = appcasts.get("stable");
    let beta = appcasts
        .get("beta")
        .filter(|beta| {
            stable.is_none_or(|stable| beta.version.cmp_precedence(&stable.version).is_gt())
        })
        .or(stable);
    for (channel, entry) in [("stable", stable), ("beta", beta)] {
        let directory = args.output.join("sparkle").join(channel);
        fs::create_dir_all(&directory)?;
        // A missing mirror remains absent even when the official feed has a package.
        fs::write(
            directory.join("official.xml"),
            appcast(entry.map(|entry| (entry, entry.official.as_str()))),
        )?;
        if let Some((entry, url)) =
            entry.and_then(|entry| entry.mirror.as_deref().map(|url| (entry, url)))
        {
            fs::write(directory.join("mirror.xml"), appcast(Some((entry, url))))?;
        }
    }
    Ok(())
}

fn fingerprint(path: &Path) -> anyhow::Result<(u64, [u8; 32])> {
    let file =
        fs::File::open(path).with_context(|| format!("open release package {}", path.display()))?;
    let size = file.metadata()?.len();
    ensure!(size > 0, "empty release package");
    Ok((size, hash_exact(file, size)?))
}

fn appcast(entry: Option<(&Appcast, &str)>) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<rss version=\"2.0\" xmlns:sparkle=\"http://www.andymatuschak.org/xml-namespaces/sparkle\"><channel>\n",
    );
    if let Some((entry, url)) = entry {
        let url = url
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;");
        xml.push_str(&format!(
            "<item><title>{0}</title><sparkle:shortVersionString>{0}</sparkle:shortVersionString><sparkle:version>{1}</sparkle:version><enclosure url=\"{2}\" length=\"{3}\" type=\"application/octet-stream\" sparkle:edSignature=\"{4}\"/></item>\n",
            entry.version, entry.sparkle.build, url, entry.bytes, entry.sparkle.ed_signature
        ));
    }
    xml.push_str("</channel></rss>\n");
    xml
}
