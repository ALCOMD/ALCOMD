//! Native CI fixtures use the four built programs with development-only trust.
use super::package::{self, Format, Variant};
use anyhow::Context;
use std::{io::Write, path::Path};

use super::{
    Candidate, FIXTURE_KEY, ProductConfig, SigningKey, Target, build, prepare_fixture,
    runtime_binaries, sign_fixture,
};

pub(super) fn export(
    layout: &Path,
    target: Target,
    format: Format,
    variant: Variant<'_>,
) -> anyhow::Result<(ProductConfig, Candidate, [u8; 32])> {
    assert!(variant.is_fixture());
    // Cargo runs unit tests in the current package directory. A shared build cache
    // may contain a test binary compiled with another checkout's CARGO_MANIFEST_DIR.
    let package_dir = std::env::current_dir()?;
    let root = package_dir.parent().context("xtask workspace directory")?;
    let product: ProductConfig =
        toml::from_str(&std::fs::read_to_string(root.join("alcomd.product.toml"))?)?;
    let candidate = Candidate {
        version: product.product.version.parse()?,
        target,
        source_commit: "0".repeat(40),
    };
    let fixture = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let binaries =
        runtime_binaries(&product).map(|name| format!("{name}{}", target.executable_suffix()));
    for name in &binaries {
        build::copy_component(
            &root.join("target/release").join(name),
            &fixture.path().join(name),
        )
        .with_context(|| format!("stage release binary {name}"))?;
    }
    for file in ["LICENSE", "THIRD_PARTY_NOTICES.md"] {
        build::copy_component(&root.join(file), &fixture.path().join(file))
            .with_context(|| format!("stage {file}"))?;
    }
    build::check_platform_baseline(
        root,
        &root.join("target"),
        target,
        binaries.map(|name| fixture.path().join(name)),
    )?;
    let bytes =
        prepare_fixture(fixture.path(), &candidate).context("prepare test package manifest")?;
    sign_fixture(
        fixture.path(),
        &bytes,
        &SigningKey::from_bytes(&FIXTURE_KEY),
    )
    .context("sign test package manifest")?;
    let manifest = package::export(
        root,
        fixture.path(),
        layout,
        &product,
        &candidate,
        format,
        variant,
    )
    .with_context(|| format!("export {format:?} test package layout"))?;
    Ok((product, candidate, manifest))
}

// Size reporting is advisory. Package verification above it remains mandatory.
pub(super) fn report_size(size: u64) {
    if let Some(path) = std::env::var_os("GITHUB_OUTPUT")
        && let Err(error) = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .and_then(|mut output| writeln!(output, "fixture_bytes={size}"))
    {
        eprintln!("Could not report package size: {error}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires hosted release executables and dpkg-deb"]
fn packaged_deb_round_trips_the_full_amd64_payload() -> anyhow::Result<()> {
    use super::native_package;
    use std::process::Command;

    let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let layout = temp.path().join("layout");
    let asset = temp.path().join("fixture.deb");
    let (product, candidate, manifest) =
        export(&layout, Target::Linux, Format::Deb, Variant::Fixture)?;
    assert!(
        Command::new("dpkg-deb")
            .args(["--root-owner-group", "--build"])
            .arg(layout.join("deb-root"))
            .arg(&asset)
            .status()?
            .success()
    );
    let unpacked = temp.path().join("unpacked");
    assert!(
        Command::new("dpkg-deb")
            .arg("--extract")
            .arg(&asset)
            .arg(&unpacked)
            .status()?
            .success()
    );
    let runtime = unpacked
        .join("usr/lib")
        .join(format!("{}-dist-fixture", product.product.technical_name))
        .join("runtime");
    assert_eq!(
        Variant::Fixture
            .verify(&runtime, &candidate)?
            .manifest_sha256,
        manifest
    );
    let (size, digest) = native_package::measure_asset(&asset, Format::Deb)?;
    println!("Verified amd64 DEB fixture ({size} bytes, SHA-256 {digest})");
    report_size(size);
    Ok(())
}
