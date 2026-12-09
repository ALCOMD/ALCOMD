use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use alcomd_updater::distribution::{Candidate, VerifiedRuntime};
use anyhow::{Context, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{ProductConfig, build::copy_component, package::Variant, publish_file};

pub(super) const VOLUME_ROOT: &str = "DmgRoot";
const INFO_PLIST: &str = "Contents/Info.plist";
const ICON_NAME: &str = "icon.icns";
const ICON_PATH: &str = "Contents/Resources/icon.icns";

pub(super) fn bundle_path(volume_parent: &Path, product: &ProductConfig) -> PathBuf {
    volume_parent
        .join(VOLUME_ROOT)
        .join(format!("{}.app", product.identity.install_directory))
}

pub(super) fn runtime_path(
    volume_parent: &Path,
    product: &ProductConfig,
    version: &semver::Version,
) -> PathBuf {
    bundle_path(volume_parent, product)
        .join("Contents/Resources/runtime")
        .join(version.to_string())
}

pub(super) fn gui_entry(bundle: &Path, product: &ProductConfig) -> PathBuf {
    bundle.join("Contents/MacOS").join(&product.binaries.gui)
}

pub(super) fn export(
    root: &Path,
    layout: &Path,
    runtime: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    verified: &VerifiedRuntime,
) -> anyhow::Result<()> {
    let bundle = bundle_path(layout, product);
    let entry = gui_entry(&bundle, product);
    fs::create_dir(bundle.join("Contents/MacOS"))?;
    copy_component(&runtime.join(&product.binaries.gui), &entry)?;
    verified.verify_copy(&product.binaries.gui, &entry)?;

    let tauri = root.join("apps/alcomd-gui/src-tauri");
    copy_component(
        &tauri.join("icons").join(ICON_NAME),
        &bundle.join(ICON_PATH),
    )?;
    let config = fs::read(tauri.join("tauri.macos.conf.json"))?;
    let imports = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "--"])
        .arg(tauri.join("Info.plist"))
        .output()
        .context("read macOS bundle metadata")?;
    ensure!(
        imports.status.success(),
        "invalid macOS Info.plist additions"
    );
    let metadata = metadata(product, &candidate.version, &config, &imports.stdout)?;
    publish_file(
        &bundle.join("Contents"),
        "Info.plist",
        &serde_json::to_vec(&metadata)?,
    )?;
    run(
        Command::new("/usr/bin/plutil")
            .args(["-convert", "xml1", "--"])
            .arg(bundle.join(INFO_PLIST)),
        "encode macOS Info.plist",
    )
}

#[derive(Deserialize)]
struct MacConfig {
    plugins: Plugins,
    bundle: Bundle,
}

#[derive(Deserialize)]
struct Plugins {
    #[serde(rename = "deep-link")]
    deep_link: DeepLink,
}

#[derive(Deserialize)]
struct DeepLink {
    desktop: Desktop,
}

#[derive(Deserialize)]
struct Desktop {
    schemes: Vec<String>,
}

#[derive(Deserialize)]
struct Bundle {
    #[serde(rename = "fileAssociations")]
    file_associations: Vec<Association>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Association {
    ext: Vec<String>,
    name: String,
    content_types: Vec<String>,
    role: String,
    rank: String,
}

fn metadata(
    product: &ProductConfig,
    version: &semver::Version,
    config: &[u8],
    imports: &[u8],
) -> anyhow::Result<Value> {
    let MacConfig { plugins, bundle } = serde_json::from_slice(config)?;
    let mut schemes = plugins.deep_link.desktop.schemes;
    if !schemes.contains(&product.identity.uri_scheme) {
        schemes.insert(0, product.identity.uri_scheme.clone());
    }
    let mut association_types = bundle
        .file_associations
        .iter()
        .map(|association| {
            json!({
                "CFBundleTypeName": association.name,
                "CFBundleTypeExtensions": association.ext,
                "CFBundleTypeRole": association.role,
                "LSHandlerRank": association.rank,
                "LSItemContentTypes": association.content_types,
            })
        })
        .collect::<Vec<_>>();
    let mut exported_types = Vec::new();
    for (extension, label) in [
        (
            &product.formats.repository_list_extension,
            "Repository list",
        ),
        (&product.formats.template_extension, "Project template"),
        (&product.formats.extension_extension, "Extension package"),
    ] {
        let identifier = format!("{}.{}", product.identity.bundle_identifier, extension);
        association_types.push(json!({
            "CFBundleTypeName": label,
            "CFBundleTypeExtensions": [extension],
            "CFBundleTypeRole": "Viewer",
            "LSHandlerRank": "Owner",
            "LSItemContentTypes": [identifier],
        }));
        exported_types.push(json!({
            "UTTypeIdentifier": identifier,
            "UTTypeConformsTo": ["public.data", "public.content"],
            "UTTypeTagSpecification": {"public.filename-extension": [extension]},
        }));
    }
    let short_version = format!("{}.{}.{}", version.major, version.minor, version.patch);
    let mut properties: Map<String, Value> = serde_json::from_slice(imports)?;
    let required = json!({
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": product.product.display_name,
        "CFBundleDocumentTypes": association_types,
        "CFBundleExecutable": product.binaries.gui,
        "CFBundleIconFile": ICON_NAME,
        "CFBundleIdentifier": product.identity.bundle_identifier,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": product.product.display_name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": short_version,
        "CFBundleVersion": short_version,
        "CFBundleURLTypes": [{
            "CFBundleTypeRole": "Viewer",
            "CFBundleURLName": product.identity.bundle_identifier,
            "CFBundleURLSchemes": schemes,
        }],
        "UTExportedTypeDeclarations": exported_types,
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": true,
    });
    for (key, value) in required.as_object().context("missing bundle properties")? {
        ensure!(
            properties.insert(key.clone(), value.clone()).is_none(),
            "macOS Info.plist additions override {key}"
        );
    }
    Ok(Value::Object(properties))
}

pub(super) fn create_image(
    packager: &Path,
    layout: &Path,
    asset: &Path,
    product: &ProductConfig,
) -> anyhow::Result<()> {
    run(
        Command::new(packager)
            .args(["create", "-format", "UDZO", "-fs", "HFS+", "-volname"])
            .arg(&product.product.family_name)
            .arg("-srcfolder")
            .arg(layout.join(VOLUME_ROOT))
            .arg(asset),
        "create macOS disk image",
    )
}

pub(super) fn verify_image(
    packager: &Path,
    asset: &Path,
    layout: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    variant: Variant<'_>,
    manifest: [u8; 32],
) -> anyhow::Result<()> {
    let mount = tempfile::Builder::new()
        .prefix(".alcomd-dmg-mount-")
        .tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let mountpoint = mount.path();
    run(
        Command::new(packager)
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-verify",
                "-mountpoint",
            ])
            .arg(mountpoint)
            .arg(asset),
        "attach macOS disk image read-only",
    )?;
    let checked = (|| -> anyhow::Result<()> {
        let source_bundle = bundle_path(layout, product);
        let bundle = mountpoint.join(source_bundle.file_name().context("missing bundle name")?);
        let runtime = bundle
            .join("Contents/Resources/runtime")
            .join(candidate.version.to_string());
        let verified = variant.verify(&runtime, candidate)?;
        ensure!(
            verified.manifest_sha256 == manifest,
            "DMG runtime manifest changed"
        );
        let gui = gui_entry(&bundle, product);
        verified.verify_copy(&product.binaries.gui, &gui)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            for executable in super::runtime_binaries(product)
                .map(|binary| runtime.join(binary))
                .into_iter()
                .chain([gui])
            {
                ensure!(
                    fs::symlink_metadata(&executable)?.permissions().mode() & 0o7777 == 0o755,
                    "DMG executable permissions changed: {}",
                    executable.display()
                );
            }
        }
        for relative in [INFO_PLIST, ICON_PATH] {
            let expected = fs::read(source_bundle.join(relative))?;
            let (file, _) = alcomd_platform::open_plain_file(&bundle.join(relative))?;
            let mut actual = Vec::new();
            file.take(expected.len() as u64 + 1)
                .read_to_end(&mut actual)?;
            ensure!(
                expected == actual,
                "DMG bundle resource changed: {relative}"
            );
        }
        ensure!(
            fs::read_link(mountpoint.join("Applications"))? == Path::new("/Applications"),
            "DMG Applications shortcut changed"
        );
        Ok(())
    })();
    let detached = run(
        Command::new(packager).arg("detach").arg(mountpoint),
        "detach macOS disk image",
    )
    .with_context(|| format!("DMG mount may remain at {}", mountpoint.display()));
    if detached.is_err() {
        // Keep the mount directory out of TempDir's recursive cleanup on detach failure.
        let _ = mount.keep();
    }
    detached?;
    checked
}

fn run(command: &mut Command, step: &str) -> anyhow::Result<()> {
    let status = command.status().with_context(|| format!("start {step}"))?;
    ensure!(status.success(), "{step} failed ({status})");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_metadata_preserves_launch_services_declarations() -> anyhow::Result<()> {
        let product: ProductConfig = toml::from_str(include_str!("../../../alcomd.product.toml"))?;
        let config = include_bytes!("../../../apps/alcomd-gui/src-tauri/tauri.macos.conf.json");
        let version = "4.0.0-alpha.1".parse()?;
        let imports = br#"{"UTImportedTypeDeclarations":[{"UTTypeIdentifier":"public.data"}]}"#;
        let plist = metadata(&product, &version, config, imports)?;
        assert_eq!(
            plist["CFBundleIdentifier"],
            product.identity.bundle_identifier
        );
        assert_eq!(plist["CFBundleExecutable"], product.binaries.gui);
        assert_eq!(plist["LSMinimumSystemVersion"], "11.0");
        assert_eq!(plist["CFBundleShortVersionString"], "4.0.0");
        assert_eq!(plist["CFBundleVersion"], "4.0.0");
        assert_eq!(
            plist["CFBundleURLTypes"][0]["CFBundleURLSchemes"],
            json!([product.identity.uri_scheme, "vcc", "alcom"])
        );
        assert_eq!(
            plist["CFBundleDocumentTypes"][0]["LSHandlerRank"],
            "Alternate"
        );
        assert_eq!(
            plist["CFBundleDocumentTypes"]
                .as_array()
                .context("missing document types")?
                .len(),
            5
        );
        assert_eq!(
            plist["UTImportedTypeDeclarations"][0]["UTTypeIdentifier"],
            "public.data"
        );
        assert!(
            metadata(
                &product,
                &version,
                config,
                br#"{"CFBundleIdentifier":"other"}"#
            )
            .is_err()
        );
        Ok(())
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "requires the hosted arm64 release executables and hdiutil"]
    fn packaged_dmg_round_trips_the_full_arm64_payload() -> anyhow::Result<()> {
        use alcomd_updater::distribution::{
            MANIFEST_NAME, SIGNATURE_NAME, Target, prepare_fixture,
        };
        use ed25519_dalek::SigningKey;

        use crate::distribution::{
            FIXTURE_KEY, build, create_fixture, native_package, package, runtime_binaries,
            sign_fixture,
        };

        let root = crate::workspace_root();
        let product: ProductConfig = toml::from_str(include_str!("../../../alcomd.product.toml"))?;
        let candidate = Candidate {
            version: product.product.version.parse()?,
            target: Target::MacOs,
            source_commit: "0".repeat(40),
        };
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let fixture = temp.path().join("signed fixture");
        let layout = temp.path().join("layout");
        let asset = temp.path().join("product fixture.dmg");
        fs::create_dir(&fixture)?;
        create_fixture(&fixture, &product, &candidate)?;
        fs::remove_file(fixture.join(MANIFEST_NAME))?;
        fs::remove_file(fixture.join(SIGNATURE_NAME))?;
        for binary in runtime_binaries(&product) {
            fs::remove_file(fixture.join(binary))?;
            copy_component(
                &root.join("target/release").join(binary),
                &fixture.join(binary),
            )?;
        }
        build::check_platform_baseline(
            &root,
            &layout,
            candidate.target,
            runtime_binaries(&product).map(|binary| fixture.join(binary)),
        )?;
        let bytes = prepare_fixture(&fixture, &candidate)?;
        sign_fixture(&fixture, &bytes, &SigningKey::from_bytes(&FIXTURE_KEY))?;

        let manifest = package::export(
            &root,
            &fixture,
            &layout,
            &product,
            &candidate,
            package::Format::Dmg,
            Variant::Fixture,
        )?;
        let hdiutil = Path::new("/usr/bin/hdiutil");
        create_image(hdiutil, &layout, &asset, &product)?;
        verify_image(
            hdiutil,
            &asset,
            &layout,
            &product,
            &candidate,
            Variant::Fixture,
            manifest,
        )?;
        let (size, digest) = native_package::measure_asset(&asset, package::Format::Dmg)?;
        assert!(size > 512);
        println!("Verified arm64 DMG fixture ({size} bytes, SHA-256 {digest})");
        Ok(())
    }
}
