use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

use alcomd_platform::{
    external_filesystem_path, open_plain_file, publish_path_no_replace,
    resolve_plain_storage_directory, sync_directory,
};
use alcomd_updater::{
    distribution::{Candidate, format_digest},
    hash_exact,
};
use anyhow::{Context, ensure};

use super::{
    ProductConfig, build, dmg, msi, msix,
    package::{self, Format, Variant},
    publish_file,
};

pub(super) struct PinnedFile {
    pub path: PathBuf,
    pub sha256: String,
}

pub(super) struct Inputs<'a> {
    pub runtime: PathBuf,
    pub output: PathBuf,
    pub format: Format,
    pub packager: PinnedFile,
    pub appimage_runtime: Option<PinnedFile>,
    pub variant: Variant<'a>,
    pub msi_accept_wix_eula: bool,
}

pub(super) fn assemble(
    root: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    inputs: &Inputs<'_>,
) -> anyhow::Result<()> {
    build::native_target(candidate.target)?;
    build::require_signed_source(root, &candidate.source_commit)?;
    ensure!(
        !inputs.variant.is_fixture(),
        "native assets require a release payload"
    );
    ensure!(
        (inputs.format == Format::Appimage) == inputs.appimage_runtime.is_some(),
        "the pinned AppImage outer runtime is required for AppImage assembly only"
    );
    let packager = std::path::absolute(&inputs.packager.path)?;
    resolve_plain_storage_directory(
        packager
            .parent()
            .context("native packager needs a parent")?,
    )?;
    verify_pin(&packager, &inputs.packager.sha256).context("native packager")?;
    let packager_version = windows_packager_version(&packager, inputs.format)?;
    let (source, _) = resolve_plain_storage_directory(&inputs.runtime)?;
    let name = inputs
        .output
        .file_name()
        .context("asset directory needs a name")?;
    let output_parent = inputs
        .output
        .parent()
        .context("asset directory needs a parent")?;
    let (parent, parent_identity) = resolve_plain_storage_directory(output_parent)?;
    ensure!(
        !parent.starts_with(&source),
        "asset directory must be outside the signed runtime"
    );
    let destination = parent.join(name);
    match destination.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => anyhow::bail!("asset directory already exists"),
    }

    let scratch = tempfile::Builder::new()
        .prefix(".alcomd-native-package-")
        .tempdir_in(&parent)?;
    let layout = scratch.path().join("layout");
    let output = scratch.path().join("output");
    fs::create_dir(&output)?;
    let manifest = package::export(
        root,
        &source,
        &layout,
        product,
        candidate,
        inputs.format,
        inputs.variant,
    )?;

    let name = asset_name(product, candidate, inputs.format);
    let asset = output.join(&name);
    let mut command = Command::new(external_filesystem_path(&packager).as_ref());
    command.current_dir(external_filesystem_path(&layout).as_ref());
    match inputs.format {
        Format::Inno => {
            let mut out_dir = std::ffi::OsString::from("/O");
            out_dir.push(external_filesystem_path(&output).as_ref());
            command.arg("/Qp").arg(out_dir).arg("alcomd.iss");
        }
        Format::Msi => {
            if inputs.msi_accept_wix_eula {
                command.args(["build", "-acceptEula", "wix7"]);
            } else {
                command.arg("build");
            }
            command
                .args(["-arch", "x64", "-pdbtype", "none", "-o"])
                .arg(external_filesystem_path(&asset).as_ref())
                .arg(msi::AUTHORING);
        }
        Format::Msix => {
            command
                .args(["pack", "/d", msix::PACKAGE_DIRECTORY, "/p"])
                .arg(external_filesystem_path(&asset).as_ref());
        }
        Format::Appimage => {
            let loader = inputs
                .appimage_runtime
                .as_ref()
                .context("missing AppImage outer runtime")?;
            let staged = scratch.path().join("appimage-runtime");
            build::copy_component(&std::path::absolute(&loader.path)?, &staged)?;
            verify_pin(&staged, &loader.sha256).context("AppImage outer runtime")?;
            // Keep appimagetool's path arguments ASCII even when the staging parent is Unicode.
            command
                .env("ARCH", "x86_64")
                .args([
                    "--appimage-extract-and-run",
                    "--no-appstream",
                    "--runtime-file",
                ])
                .arg("../appimage-runtime")
                .arg("AppDir")
                .arg(Path::new("../output").join(&name));
        }
        Format::Deb => {
            command
                .args(["--root-owner-group", "--build", "deb-root"])
                .arg(&asset);
        }
        Format::Dmg => {
            dmg::create_image(&packager, &layout, &asset, product)?;
        }
    }
    if inputs.format != Format::Dmg {
        let status = command.status().context("start native packager")?;
        ensure!(status.success(), "native packager failed with {status}");
    }
    let mut files = fs::read_dir(&output)?;
    ensure!(
        files
            .next()
            .transpose()?
            .is_some_and(|entry| entry.file_name() == name.as_str())
            && files.next().is_none(),
        "native packager did not create exactly the expected asset"
    );
    let (bytes, digest) = measure_asset(&asset, inputs.format)?;
    if inputs.format == Format::Dmg {
        dmg::verify_image(
            &packager,
            &asset,
            &layout,
            product,
            candidate,
            inputs.variant,
            manifest,
        )?;
    }
    if inputs.format == Format::Msix {
        msix::verify_asset(
            &packager,
            &asset,
            &scratch.path().join("unpacked-msix"),
            &layout.join(msix::PACKAGE_DIRECTORY),
            candidate,
            inputs.variant,
            manifest,
        )?;
    }
    if inputs.format == Format::Msi {
        msi::verify_asset(
            &packager,
            &asset,
            &scratch.path().join("inspected-msi"),
            &layout,
            product,
            candidate,
            msi::Readback {
                variant: inputs.variant,
                accept_wix_eula: inputs.msi_accept_wix_eula,
            },
        )?;
    }
    let mut receipt = serde_json::json!({
        "sourceCommit": candidate.source_commit,
        "target": candidate.target,
        "version": candidate.version.to_string(),
        "format": inputs.format,
        "asset": { "name": name, "bytes": bytes, "sha256": digest },
        "payloadManifestSha256": format_digest(&manifest),
        "payloadSignature": "verified",
        "platformSigning": "not-requested",
        "packagerName": packager.file_name().and_then(|name| name.to_str()),
        "packagerSha256": inputs.packager.sha256,
        "appimageRuntimeSha256": inputs.appimage_runtime.as_ref().map(|file| &file.sha256),
    });
    if let Some(version) = packager_version {
        receipt["packagerVersion"] = serde_json::Value::String(version);
    }
    if let Variant::Msi(Some(inputs)) = inputs.variant {
        receipt["installerPreflightSha256"] = serde_json::json!(inputs.preflight.sha256);
    }
    if let Some(identity) = inputs.variant.msix_identity() {
        receipt["msixPackageFamilyName"] = serde_json::json!(identity.family());
    }
    let mut receipt = serde_json::to_vec_pretty(&receipt)?;
    receipt.push(b'\n');
    publish_file(&output, "asset.json", &receipt)?;
    build::check_source_commit(root, &candidate.source_commit)?;
    ensure!(
        resolve_plain_storage_directory(&parent)?.1 == parent_identity,
        "asset directory parent changed during packaging"
    );
    publish_path_no_replace(&output, &destination)?;
    sync_directory(&parent)?;
    println!("Assembled {name} ({bytes} bytes, SHA-256 {digest})");
    Ok(())
}

pub(super) fn verify_pin(path: &Path, expected: &str) -> anyhow::Result<()> {
    ensure!(
        expected.len() == 64
            && expected
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "invalid SHA-256 pin"
    );
    let (file, _) = open_plain_file(path)?;
    let size = file.metadata()?.len();
    ensure!(
        size > 0 && format_digest(&hash_exact(file, size)?) == expected,
        "input does not match its SHA-256 pin"
    );
    Ok(())
}

pub(super) fn windows_packager_version(
    packager: &Path,
    format: Format,
) -> anyhow::Result<Option<String>> {
    let argument = match format {
        Format::Msi => "--version",
        Format::Msix => "/?",
        _ => return Ok(None),
    };
    let output = Command::new(external_filesystem_path(packager).as_ref())
        .arg(argument)
        .output()
        .context("read Windows package tool version")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match format {
        Format::Msi => {
            let version = stdout.trim();
            let semver = version
                .split_once('+')
                .map_or(version, |(version, _)| version);
            ensure!(
                output.status.success() && semver == msi::WIX_VERSION,
                "MSI requires the pinned WiX {} tool",
                msi::WIX_VERSION
            );
            Ok(Some(version.to_owned()))
        }
        Format::Msix => {
            let version = stdout
                .lines()
                .find_map(|line| line.trim_ascii().strip_prefix("Version "))
                .context("missing MakeAppx version")?;
            ensure!(
                version.starts_with("10.0.26100.")
                    && version.split('.').count() == 4
                    && version
                        .bytes()
                        .all(|byte| byte == b'.' || byte.is_ascii_digit()),
                "MSIX requires MakeAppx from Windows SDK 10.0.26100.0"
            );
            Ok(Some(version.to_owned()))
        }
        _ => unreachable!("only Windows package tools have version switches"),
    }
}

fn asset_name(product: &ProductConfig, candidate: &Candidate, format: Format) -> String {
    let suffix = match format {
        Format::Inno => "windows_x86_64_setup.exe",
        Format::Msi => "windows_x86_64.msi",
        Format::Msix => "windows_x86_64.msix",
        Format::Dmg => "macos_aarch64.dmg",
        Format::Appimage => "linux_x86_64.AppImage",
        Format::Deb => "linux_amd64.deb",
    };
    format!(
        "{}_{}_{suffix}",
        product.product.family_name, candidate.version
    )
}

pub(super) fn measure_asset(asset: &Path, format: Format) -> anyhow::Result<(u64, String)> {
    let (mut file, _) = open_plain_file(asset)?;
    let mut header = [0; 11];
    file.read_exact(&mut header)
        .context("incomplete native package")?;
    let appropriate = match format {
        Format::Inno => header.starts_with(b"MZ"),
        Format::Msi => header.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
        Format::Msix => header.starts_with(b"PK\x03\x04"),
        Format::Appimage => header.starts_with(b"\x7fELF") && &header[8..] == b"AI\x02",
        Format::Deb => header.starts_with(b"!<arch>\n"),
        Format::Dmg => {
            // Apple's UDIF signature begins the 512-byte trailer.
            file.seek(SeekFrom::End(-512))
                .context("incomplete DMG trailer")?;
            let mut magic = [0; 4];
            file.read_exact(&mut magic)?;
            &magic == b"koly"
        }
    };
    ensure!(
        appropriate,
        "native package signature does not match its format"
    );
    OpenOptions::new().write(true).open(asset)?.sync_all()?;
    let size = file.metadata()?.len();
    file.rewind()?;
    Ok((size, format_digest(&hash_exact(file, size)?)))
}
