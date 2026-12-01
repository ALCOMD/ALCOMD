//! Assembles a self-contained, source-agnostic product deployment executable.

use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use alcomd_platform::{publish_path_no_replace, resolve_plain_storage_directory, sync_directory};
use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, Target, format_digest, verify_release,
};
use anyhow::{Context, ensure};

use super::{ProductConfig, build, native_package, package::Format, publish_file};

pub(super) struct Inputs {
    pub runtime: PathBuf,
    pub installer: PathBuf,
    pub installer_sha256: String,
    pub format: Format,
}

pub(super) fn package(
    root: &Path,
    output: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    inputs: &Inputs,
) -> anyhow::Result<()> {
    let format = match (candidate.target, inputs.format) {
        (Target::Windows, Format::Inno) => "inno",
        (Target::Linux, Format::Appimage) => "appimage",
        (Target::Linux, Format::Deb) => "deb",
        (Target::MacOs, Format::Dmg) => "dmg",
        _ => anyhow::bail!(
            "product bridge requires the native platform's complete product installer"
        ),
    };
    let triple = build::native_target(candidate.target)?;
    build::require_signed_source(root, &candidate.source_commit)?;
    let (runtime, _) = resolve_plain_storage_directory(&std::path::absolute(&inputs.runtime)?)?;
    let release = verify_release(&runtime, candidate)?;
    let installer = std::path::absolute(&inputs.installer)?;
    let (_, installer_digest) = native_package::measure_asset(&installer, inputs.format)?;
    ensure!(
        installer_digest == inputs.installer_sha256,
        "installer differs from the reviewed bytes"
    );
    let (parent, identity) =
        resolve_plain_storage_directory(output.parent().context("bridge output needs a parent")?)?;
    let output = parent.join(output.file_name().context("bridge output needs a name")?);
    ensure!(
        !output.try_exists()? && !parent.starts_with(&runtime),
        "bridge output must be new and outside the runtime"
    );
    let work = tempfile::tempdir_in(&parent)?;
    let stage = work.path().join("inputs");
    fs::create_dir(&stage)?;
    let build_root = root.join("target");
    alcomd_platform::prepare_storage_directory(&build_root)?;
    let mut cargo = Command::new("cargo");
    cargo.args([
        "build",
        "--locked",
        "--release",
        "--target",
        &triple,
        "--package",
        "alcomd",
        "--features",
        "state-initializer",
        "--bin",
        "alcomd-state-initializer",
    ]);
    static_windows_crt(&mut cargo, candidate.target);
    build::run(
        cargo,
        root,
        &build_root,
        "current-format state initializer build",
    )?;
    let suffix = candidate.target.executable_suffix();
    let initializer_name = format!("alcomd-state-initializer{suffix}");
    let initializer = build_root
        .join(&triple)
        .join("release")
        .join(&initializer_name);
    build::check_platform_baseline(root, &build_root, candidate.target, [initializer.clone()])?;
    let installer_name = format!(
        "installer.{}",
        match inputs.format {
            Format::Inno => "exe",
            Format::Appimage => "AppImage",
            Format::Deb => "deb",
            Format::Dmg => "dmg",
            _ => unreachable!(),
        }
    );
    let mut components = String::new();
    let mut index = 0;
    for relative in release.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
        let expected = if let Some(expected) = release.file_sha256(relative) {
            format_digest(expected)
        } else {
            hash(&runtime.join(relative))?
        };
        embed(
            &stage,
            &runtime.join(relative),
            &format!("runtime/{relative}"),
            &expected,
            &mut components,
            &mut index,
        )?;
    }
    embed(
        &stage,
        &installer,
        &installer_name,
        &installer_digest,
        &mut components,
        &mut index,
    )?;
    embed(
        &stage,
        &initializer,
        &initializer_name,
        &hash(&initializer)?,
        &mut components,
        &mut index,
    )?;
    let input = work.path().join("embedded-product.rs");
    fs::write(
        &input,
        format!(
            "Bundle {{ format: {format:?}, product_manifest_sha256: {:?}, installer: {installer_name:?}, initializer: {initializer_name:?}, application_bundle: {:?}, files: &[{components}] }}",
            format_digest(&release.manifest_sha256),
            format!("{}.app", product.product.family_name)
        ),
    )?;
    let mut cargo = Command::new("cargo");
    cargo
        .args([
            "build",
            "--locked",
            "--release",
            "--target",
            &triple,
            "--package",
            "alcomd-bootstrap",
            "--features",
            "product-bridge",
            "--bin",
            "alcomd-product-bridge",
        ])
        .env("ALCOMD_PRODUCT_BRIDGE_INPUT", &input);
    static_windows_crt(&mut cargo, candidate.target);
    build::run(
        cargo,
        root,
        &build_root,
        "self-contained product bridge build",
    )?;
    let asset = build_root
        .join(&triple)
        .join("release")
        .join(format!("alcomd-product-bridge{suffix}"));
    let (file, _) = alcomd_platform::open_plain_file(&asset)?;
    let bytes = file.metadata()?.len();
    let limit = if candidate.target == Target::Windows {
        256 * 1024 * 1024
    } else {
        512 * 1024 * 1024
    };
    ensure!(
        bytes > 0 && bytes <= limit,
        "product bridge exceeds the approved asset limit"
    );
    let result = work.path().join("output");
    fs::create_dir(&result)?;
    let name = format!(
        "alcomd-product-bridge-{}-{format}{suffix}",
        candidate.version
    );
    build::copy_component(&asset, &result.join(&name))?;
    build::check_platform_baseline(root, &build_root, candidate.target, [result.join(&name)])?;
    let receipt = serde_json::json!({
        "schema": 1, "sourceCommit": candidate.source_commit, "productVersion": candidate.version,
        "format": format, "productManifestSha256": format_digest(&release.manifest_sha256),
        "asset": name, "bytes": bytes, "sha256": hash(&asset)?, "installerSha256": installer_digest,
        "initializerSha256": hash(&initializer)?, "applicationLayerSignature": "pending-external-signing"
    });
    publish_file(
        &result,
        "bridge-build.json",
        &serde_json::to_vec_pretty(&receipt)?,
    )?;
    build::check_source_commit(root, &candidate.source_commit)?;
    ensure!(
        resolve_plain_storage_directory(&parent)?.1 == identity,
        "bridge output parent changed"
    );
    publish_path_no_replace(&result, &output)?;
    sync_directory(&parent)?;
    println!("Prepared self-contained {format} product bridge for external signing");
    Ok(())
}

fn embed(
    stage: &Path,
    source: &Path,
    relative: &str,
    expected: &str,
    components: &mut String,
    index: &mut usize,
) -> anyhow::Result<()> {
    let copied = stage.join(format!("file-{index}"));
    *index += 1;
    build::copy_component(source, &copied)?;
    ensure!(
        hash(&copied)? == expected,
        "bridge input changed while copying"
    );
    let mut header = [0; 4];
    let (mut file, _) = alcomd_platform::open_plain_file(&copied)?;
    let executable = file.read_exact(&mut header).is_ok()
        && (header.starts_with(b"MZ")
            || header == *b"\x7fELF"
            || header == [0xcf, 0xfa, 0xed, 0xfe]);
    writeln!(
        components,
        "EmbeddedFile {{ path: {relative:?}, sha256: {expected:?}, executable: {executable}, bytes: include_bytes!({:?}) }},",
        copied.to_str().context("non-Unicode bridge build path")?
    )?;
    Ok(())
}

fn hash(path: &Path) -> anyhow::Result<String> {
    let (file, _) = alcomd_platform::open_plain_file(path)?;
    let bytes = file.metadata()?.len();
    Ok(format_digest(&alcomd_updater::hash_exact(file, bytes)?))
}

fn static_windows_crt(command: &mut Command, target: Target) {
    if target == Target::Windows {
        // Both standalone entries must start before any app-local runtime can be installed.
        let mut flags = std::env::var("CARGO_ENCODED_RUSTFLAGS")
            .map(|value| value.split('\x1f').map(str::to_owned).collect::<Vec<_>>())
            .unwrap_or_else(|_| {
                std::env::var("RUSTFLAGS")
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            });
        flags.extend(["-C".into(), "target-feature=+crt-static".into()]);
        command
            .env_remove("RUSTFLAGS")
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_inputs_are_pinned_and_preserve_the_source() -> anyhow::Result<()> {
        let work = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let source = work.path().join("source");
        let stage = work.path().join("inputs");
        fs::create_dir(&stage)?;
        fs::write(&source, b"reviewed product file")?;
        let expected = hash(&source)?;
        let mut index = 0;
        let mut components = String::new();
        embed(
            &stage,
            &source,
            "runtime/LICENSE",
            &expected,
            &mut components,
            &mut index,
        )?;
        assert_eq!(fs::read(&source)?, b"reviewed product file");
        assert!(components.contains(&expected));
        assert!(components.contains("runtime/LICENSE"));
        fs::write(&source, b"changed product file")?;
        assert!(
            embed(
                &stage,
                &source,
                "runtime/LICENSE",
                &expected,
                &mut components,
                &mut index
            )
            .is_err()
        );
        Ok(())
    }
}
