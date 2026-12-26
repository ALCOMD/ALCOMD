use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_DOMAIN, SIGNATURE_NAME, Target, WindowsCrtDigests,
    format_digest, prepare_fixture, prepare_release, verify_fixture, verify_release,
};
use anyhow::{Context, ensure};
use clap::{ArgGroup, Parser};
use ed25519_dalek::{Signer, SigningKey};

use crate::{ProductConfig, read_toml};

mod build;
mod dmg;
#[cfg(test)]
mod hosted;
mod inno;
mod msi;
pub(super) mod msix;
mod native_package;
mod package;

const FIXTURE_KEY: [u8; 32] = [37; 32];

#[derive(Debug, Parser)]
#[command(
    bin_name = "cargo xtask dist",
    about = "Prepare and verify an offline v4 runtime candidate",
    group(ArgGroup::new("action").args(["build", "prepare", "check", "package_layout", "package"]).required(true)),
    group(ArgGroup::new("package_action").args(["package_layout", "package"])),
    group(ArgGroup::new("msix_identity_action").args(["build", "package_layout", "package"]))
)]
struct Arguments {
    #[arg(long, value_enum)]
    target: Target,
    /// Compile and stage an unsigned runtime from a clean source checkout.
    #[arg(long, conflicts_with = "fixture")]
    build: bool,
    /// Write the exact manifest bytes for external signing.
    #[arg(long, requires = "staging")]
    prepare: bool,
    /// Verify the manifest signature and the entire staged runtime.
    #[arg(long)]
    check: bool,
    /// Export signed product packaging inputs or development fixtures.
    #[arg(long, requires_all = ["staging", "format", "output"])]
    package_layout: bool,
    /// Assemble a complete native product asset and an offline build receipt.
    #[arg(long, requires_all = ["staging", "format", "output", "packager", "packager_sha256"], conflicts_with = "fixture")]
    package: bool,
    /// The native ISCC, WiX, MakeAppx, hdiutil, appimagetool or dpkg-deb executable.
    #[arg(long, requires = "package")]
    packager: Option<PathBuf>,
    /// SHA-256 of the exact native packaging executable.
    #[arg(long, requires = "package")]
    packager_sha256: Option<String>,
    /// Development MSIX identity JSON containing name, publisher, publisherDisplayName and packageFamilyName.
    #[arg(long, requires = "msix_identity_action", conflicts_with = "fixture")]
    msix_identity: Option<PathBuf>,
    /// Monotonically increasing Windows revision for same-version MSIX development packages.
    #[arg(long, requires = "package_action", value_parser = clap::value_parser!(u16).range(1..))]
    msix_dev_revision: Option<u16>,
    /// Reviewed macOS Sparkle packaging inputs (JSON, no secrets).
    #[arg(long, requires = "package_action", conflicts_with = "fixture")]
    dmg_sparkle: Option<PathBuf>,
    /// Static installer-only MSI preflight executable from the same candidate.
    #[arg(long, requires_all = ["package_action", "msi_preflight_sha256"], conflicts_with = "fixture")]
    msi_preflight: Option<PathBuf>,
    /// SHA-256 of the reviewed MSI preflight executable.
    #[arg(long, requires = "msi_preflight")]
    msi_preflight_sha256: Option<String>,
    /// Pass the owner's explicit WiX v7 EULA acceptance to this MSI build.
    #[arg(long, requires = "package")]
    msi_accept_wix_eula: bool,
    /// The pinned AppImage outer runtime used during offline assembly.
    #[arg(long, requires_all = ["package", "appimage_runtime_sha256"])]
    appimage_runtime: Option<PathBuf>,
    /// SHA-256 of the exact AppImage outer runtime.
    #[arg(long, requires = "appimage_runtime")]
    appimage_runtime_sha256: Option<String>,
    #[arg(long, value_enum, requires = "msix_identity_action")]
    format: Option<package::Format>,
    /// New directory for the layout or for the assembled asset and receipt.
    #[arg(long, requires = "package_action")]
    output: Option<PathBuf>,
    /// Use development-only trust for a staged or disposable fixture.
    #[arg(long, conflicts_with = "source_sha")]
    fixture: bool,
    /// The runtime staging directory (new for --build, existing otherwise).
    #[arg(long, required_unless_present = "fixture")]
    staging: Option<PathBuf>,
    /// The full source commit supplied by the build pipeline.
    #[arg(long, required_unless_present = "fixture")]
    source_sha: Option<String>,
    /// The x64 vcruntime140.dll from a licensed Visual Studio redistributable directory.
    #[arg(long, requires_all = ["build", "windows_crt_sha256"])]
    windows_crt: Option<PathBuf>,
    /// Pinned SHA-256 of the exact app-local Windows VC runtime DLL.
    #[arg(long, conflicts_with_all = ["fixture", "check", "package_action"])]
    windows_crt_sha256: Option<String>,
    /// The x64 vcruntime140_1.dll from the same Visual Studio redistributable directory.
    #[arg(long, requires_all = ["build", "windows_crt_companion_sha256"])]
    windows_crt_companion: Option<PathBuf>,
    /// Pinned SHA-256 of the exact app-local Windows VC runtime companion DLL.
    #[arg(long, conflicts_with_all = ["fixture", "check", "package_action"])]
    windows_crt_companion_sha256: Option<String>,
}

pub fn run(root: &Path) -> anyhow::Result<()> {
    let args = Arguments::parse_from(std::env::args_os().skip(1));
    let product: ProductConfig =
        read_toml(&root.join("alcomd.product.toml")).map_err(|error| anyhow::anyhow!("{error}"))?;
    let candidate = Candidate {
        target: args.target,
        version: product.product.version.parse()?,
        source_commit: args.source_sha.unwrap_or_else(|| "0".repeat(40)),
    };
    let development_msix = args
        .msix_identity
        .as_deref()
        .map(std::path::absolute)
        .transpose()?
        .as_deref()
        .map(msix::Identity::read)
        .transpose()?;
    let windows_package = matches!(
        args.format,
        Some(package::Format::Inno | package::Format::Msi | package::Format::Msix)
    );
    if development_msix.is_some() {
        ensure!(
            candidate.target == Target::Windows && (args.build || windows_package),
            "an MSIX identity override requires a Windows build or package"
        );
        ensure!(
            !candidate.version.pre.is_empty(),
            "stable Windows builds and packages use the frozen Partner Center identity"
        );
    }
    let reviewed_msix =
        (candidate.target == Target::Windows && !args.fixture && (args.build || windows_package))
            .then(|| development_msix.as_ref().unwrap_or(&product.windows_msix));
    if let Some(identity) = reviewed_msix {
        identity.validate(false)?;
    }
    if args.fixture && args.staging.is_none() {
        let fixture = tempfile::tempdir()?;
        create_fixture(&fixture.path().canonicalize()?, &product, &candidate)?;
        println!(
            "Verified synthetic {} runtime for {:?}",
            candidate.version, args.target
        );
        return Ok(());
    }
    let path = std::path::absolute(args.staging.context("staging directory is required")?)?;
    let crt_digests = match (
        args.windows_crt_sha256.as_deref(),
        args.windows_crt_companion_sha256.as_deref(),
    ) {
        (Some(primary), Some(companion)) => Some(WindowsCrtDigests { primary, companion }),
        (None, None) => None,
        _ => anyhow::bail!("supply both --windows-crt-sha256 and --windows-crt-companion-sha256"),
    };
    if args.package_layout || args.package {
        let output = std::path::absolute(args.output.context("package output is required")?)?;
        let format = args.format.context("package format is required")?;
        ensure!(
            args.msix_dev_revision.is_none() || format == package::Format::Msix,
            "the MSIX development revision is only valid for MSIX packaging"
        );
        ensure!(
            args.msi_preflight.is_none() || format == package::Format::Msi,
            "the preflight executable is only valid for MSI packaging"
        );
        ensure!(
            !args.msi_accept_wix_eula || format == package::Format::Msi,
            "WiX EULA acceptance is only valid for MSI assembly"
        );
        let msi_preflight = match (args.msi_preflight, args.msi_preflight_sha256) {
            (Some(path), Some(sha256)) => Some(native_package::PinnedFile {
                path: std::path::absolute(path)?,
                sha256,
            }),
            _ => None,
        };
        #[cfg(windows)]
        let msix_fixture_identity;
        ensure!(
            args.dmg_sparkle.is_none() || format == package::Format::Dmg,
            "Sparkle inputs are only valid for DMG packaging"
        );
        let sparkle = args
            .dmg_sparkle
            .as_deref()
            .map(dmg::SparkleInputs::read)
            .transpose()?;
        let variant = match format {
            package::Format::Dmg if !args.fixture => package::Variant::Dmg(
                sparkle
                    .as_ref()
                    .context("DMG requires reviewed Sparkle update inputs")?,
            ),
            package::Format::Msi if args.fixture => package::Variant::Msi(None),
            package::Format::Msi => package::Variant::Msi(Some(msi::ReleaseInputs {
                preflight: msi_preflight
                    .as_ref()
                    .context("MSI requires a reviewed static preflight executable and SHA-256")?,
                identity: reviewed_msix
                    .context("MSI requires the reviewed MSIX identity for conflict detection")?,
            })),
            package::Format::Msix if args.fixture => {
                #[cfg(windows)]
                {
                    msix_fixture_identity = msix::Identity::fixture()?;
                    package::Variant::Msix {
                        identity: &msix_fixture_identity,
                        fixture: true,
                        development_revision: args.msix_dev_revision,
                    }
                }
                #[cfg(not(windows))]
                {
                    anyhow::bail!("build the MSIX fixture on Windows")
                }
            }
            package::Format::Msix => package::Variant::Msix {
                identity: reviewed_msix
                    .context("MSIX requires a reviewed Partner Center identity")?,
                fixture: false,
                development_revision: args.msix_dev_revision,
            },
            _ if args.fixture => package::Variant::Fixture,
            _ => package::Variant::Release {
                identity: reviewed_msix,
            },
        };
        if args.package {
            let inputs = native_package::Inputs {
                runtime: path,
                output,
                format,
                packager: native_package::PinnedFile {
                    path: args.packager.context("native packager is required")?,
                    sha256: args
                        .packager_sha256
                        .context("native packager digest is required")?,
                },
                appimage_runtime: args
                    .appimage_runtime
                    .zip(args.appimage_runtime_sha256)
                    .map(|(path, sha256)| native_package::PinnedFile { path, sha256 }),
                variant,
                msi_accept_wix_eula: args.msi_accept_wix_eula,
            };
            native_package::assemble(root, &product, &candidate, &inputs)?;
        } else {
            package::export(root, &path, &output, &product, &candidate, format, variant)?;
        }
    } else if args.build {
        let crt_primary = args.windows_crt.map(std::path::absolute).transpose()?;
        let crt_companion = args
            .windows_crt_companion
            .map(std::path::absolute)
            .transpose()?;
        let crt = match (
            crt_primary.as_deref(),
            crt_companion.as_deref(),
            crt_digests,
        ) {
            (Some(primary), Some(companion), Some(digests)) => Some(build::WindowsInputs {
                primary,
                companion,
                digests,
                msix_family: reviewed_msix.map(msix::Identity::family),
            }),
            (None, None, None) => None,
            _ => anyhow::bail!(
                "supply both --windows-crt and --windows-crt-companion and their SHA-256 pins"
            ),
        };
        build::runtime(root, &path, &product, &candidate, crt)?;
    } else if args.fixture {
        let key = SigningKey::from_bytes(&FIXTURE_KEY);
        if args.prepare {
            let (staging, _) = alcomd_platform::resolve_plain_storage_directory(&path)?;
            sign_fixture(&staging, &prepare_fixture(&staging, &candidate)?, &key)?;
        }
        let digest = verify_fixture(&path, &candidate, &key.verifying_key())?;
        println!(
            "Verified fixture runtime manifest {}",
            format_digest(&digest.manifest_sha256)
        );
    } else if args.prepare {
        let (staging, identity) = alcomd_platform::resolve_plain_storage_directory(&path)?;
        let bytes = prepare_release(&staging, &candidate, crt_digests)?;
        ensure!(
            alcomd_platform::resolve_plain_storage_directory(&staging)?.1 == identity,
            "staging directory changed during manifest preparation"
        );
        publish_manifest(&staging, &bytes)?;
        println!("Prepared {MANIFEST_NAME} for {}", candidate.version);
    } else {
        let verified = verify_release(&path, &candidate)?;
        println!(
            "Verified runtime manifest {}",
            format_digest(&verified.manifest_sha256)
        );
    }
    Ok(())
}

fn publish_manifest(staging: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    publish_file(staging, MANIFEST_NAME, bytes)
}

fn publish_file(staging: &Path, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(staging)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(staging.join(name))?;
    alcomd_platform::sync_directory(staging)?;
    Ok(())
}

fn runtime_binaries(product: &ProductConfig) -> [&str; 4] {
    let binaries = &product.binaries;
    [
        &binaries.daemon,
        &binaries.gui,
        &binaries.cli,
        &binaries.updater,
    ]
}

fn create_fixture(
    root: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
) -> anyhow::Result<()> {
    for base in runtime_binaries(product) {
        let path = root.join(format!("{base}{}", candidate.target.executable_suffix()));
        fs::write(&path, synthetic_executable(candidate.target))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        }
    }
    fs::write(root.join("LICENSE"), b"Synthetic fixture license")?;
    fs::write(
        root.join("THIRD_PARTY_NOTICES.md"),
        b"Synthetic fixture notices",
    )?;
    let bytes = prepare_fixture(root, candidate)?;
    let signing = SigningKey::from_bytes(&FIXTURE_KEY);
    sign_fixture(root, &bytes, &signing)?;
    verify_fixture(root, candidate, &signing.verifying_key())?;
    Ok(())
}

fn sign_fixture(root: &Path, bytes: &[u8], signing: &SigningKey) -> anyhow::Result<()> {
    let signature = fixture_signature(bytes, signing);
    publish_file(root, SIGNATURE_NAME, signature.as_bytes())?;
    publish_manifest(root, bytes)
}

fn fixture_signature(bytes: &[u8], signing: &SigningKey) -> String {
    let mut message = SIGNATURE_DOMAIN.to_vec();
    message.extend_from_slice(bytes);
    format_digest(&signing.sign(&message).to_bytes())
}

fn synthetic_executable(target: Target) -> [u8; 90] {
    let mut bytes = [0; 90];
    match target {
        Target::Windows => {
            bytes[..2].copy_from_slice(b"MZ");
            bytes[60] = 64;
            bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
            bytes[88..90].copy_from_slice(&[0x0b, 0x02]);
        }
        Target::Linux => {
            bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            bytes[18] = 62;
        }
        Target::MacOs => bytes[..8].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1]),
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcomd_updater::distribution::{WINDOWS_CRT_COMPANION_FILE, WINDOWS_CRT_FILE};

    #[test]
    fn native_package_requires_a_packager_pin_and_preserves_layout_export() {
        let common = [
            "dist",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--source-sha",
            "test-sha",
            "--staging",
            "runtime",
            "--format",
            "deb",
            "--output",
            "new-package",
        ];
        let layout = Arguments::try_parse_from(common.into_iter().chain(["--package-layout"]))
            .expect("existing layout invocation");
        assert!(layout.package_layout);
        let assemble = ["--package", "--packager", "native-tool"];
        assert!(Arguments::try_parse_from(common.into_iter().chain(assemble)).is_err());
        let args = Arguments::try_parse_from(
            common
                .into_iter()
                .chain(assemble)
                .chain(["--packager-sha256", "tool-sha"]),
        )
        .expect("native package invocation");
        assert!(args.package && !args.package_layout);
    }

    fn fixture(target: Target) -> anyhow::Result<(tempfile::TempDir, Candidate)> {
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let candidate = Candidate {
            target,
            version: product.product.version.parse()?,
            source_commit: "0".repeat(40),
        };
        create_fixture(root.path(), &product, &candidate)?;
        Ok((root, candidate))
    }

    #[test]
    fn only_the_four_product_executables_are_signed_for_each_platform() -> anyhow::Result<()> {
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        let binaries = &product.binaries;
        assert_eq!(
            runtime_binaries(&product),
            [
                &binaries.daemon,
                &binaries.gui,
                &binaries.cli,
                &binaries.updater,
            ]
        );
        for target in [Target::Windows, Target::Linux, Target::MacOs] {
            let (root, candidate) = fixture(target)?;
            fs::remove_file(root.path().join(MANIFEST_NAME))?;
            fs::remove_file(root.path().join(SIGNATURE_NAME))?;
            let suffix = target.executable_suffix();
            for name in runtime_binaries(&product) {
                let required = root.path().join(format!("{name}{suffix}"));
                let bytes = fs::read(&required)?;
                fs::remove_file(&required)?;
                assert!(prepare_fixture(root.path(), &candidate).is_err());
                fs::write(&required, bytes)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&required, fs::Permissions::from_mode(0o755))?;
                }
            }
            prepare_fixture(root.path(), &candidate)?;
            let extra = root.path().join(format!("plugin{suffix}"));
            fs::copy(root.path().join(format!("{}{suffix}", binaries.cli)), extra)?;
            assert!(prepare_fixture(root.path(), &candidate).is_err());
        }
        Ok(())
    }

    #[test]
    fn inno_authoring_uses_native_maintenance_and_stable_layout() -> anyhow::Result<()> {
        let (source, candidate) = fixture(Target::Windows)?;
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        // Releases sign both app-local DLLs. Include them to exercise the
        // corresponding hash checks in the extracted install worker.
        let mut dll = synthetic_executable(Target::Windows);
        dll[87] = 0x20;
        for name in [WINDOWS_CRT_FILE, WINDOWS_CRT_COMPANION_FILE] {
            fs::write(source.path().join(name), dll)?;
        }
        fs::remove_file(source.path().join(MANIFEST_NAME))?;
        fs::remove_file(source.path().join(SIGNATURE_NAME))?;
        let signing = SigningKey::from_bytes(&FIXTURE_KEY);
        sign_fixture(
            source.path(),
            &prepare_fixture(source.path(), &candidate)?,
            &signing,
        )?;
        let verified = verify_fixture(source.path(), &candidate, &signing.verifying_key())?;
        let layout = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let runtime = layout.path().join("runtime");
        fs::create_dir(&runtime)?;
        for relative in verified.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
            fs::copy(source.path().join(relative), runtime.join(relative))?;
        }
        inno::export(layout.path(), &product, &candidate, &verified)?;
        let script = fs::read_to_string(layout.path().join("alcomd.iss"))?;
        for setting in [
            format!("AppName={}", product.product.display_name),
            format!("UninstallDisplayName={}", product.product.display_name),
            format!("AppVersion={}", candidate.version),
        ] {
            assert!(script.lines().any(|line| line == setting), "{setting}");
        }
        assert!(script.contains("UsePreviousPrivileges=yes"));
        assert!(!script.contains("not RegValueExists(HKA64, Key, Name)"));
        assert!(!script.contains("ms-settings:defaultapps"));
        assert!(!script.contains("UserChoice"));
        assert_eq!(
            script
                .matches("ApplyProtocol(Remove, 'Software\\Classes\\")
                .count(),
            3
        );
        assert!(script.contains("SameInstallationCommand(Current, Gui)"));
        assert!(script.contains("RegValueExists(HKA64, CommandKey, 'DelegateExecute')"));
        assert!(script.contains("Compression=lzma2/ultra\n"));
        assert!(script.contains("SolidCompression=yes"));
        let mut sources = script
            .lines()
            .filter_map(|line| line.strip_prefix(r#"Source: "runtime\"#));
        for early_file in [
            format!("{}.exe", product.binaries.updater),
            WINDOWS_CRT_FILE.to_owned(),
            WINDOWS_CRT_COMPANION_FILE.to_owned(),
        ] {
            assert!(
                sources
                    .next()
                    .is_some_and(|line| line.starts_with(&format!("{early_file}\";")))
            );
        }
        assert!(script.contains("FindPendingBackends(Handle, 0, $80000000, Result, Probes)"));
        assert!(script.contains(&format!(
            "Range.OffsetHigh := {};",
            alcomd_platform::WINDOWS_PENDING_BACKEND_RANGE
        )));
        assert!(script.contains(&format!(r"Path := Root + '\{MANIFEST_NAME}'")));
        assert!(script.contains(" + PendingBackends(Root);"));
        assert!(script.contains(
            "function BackButtonClick(CurPageID: Integer): Boolean;\nbegin\n  ReleaseShutdown;"
        ));
        assert!(script.contains("UsePreviousAppDir=yes"));
        assert!(script.contains("Flags: ignoreversion overwritereadonly"));
        assert!(script.contains("skipifsilent runasoriginaluser"));
        for folder in ["autoprograms", "autodesktop"] {
            assert!(script.contains(&format!(
                "ExpandConstant('{{{folder}}}\\{}.lnk')",
                product.product.display_name
            )));
        }
        assert!(script.contains("if RemoveLocalData then FinishLocalDataCleanup;"));
        assert!(script.contains("SelectUninstallData(UninstallSilent);"));
        assert!(script.contains("RemoveLocalData := False;\n  if Silent then Exit;"));
        assert!(script.contains("CustomMessage('UninstallClearData'), RemoveLocalData)"));
        assert!(script.contains("CheckBox.Checked := Checked;"));
        assert!(script.contains("Checked := CheckBox.Checked;"));
        assert!(script.contains("if RemoveLocalData and not StageCleanupWorker(Root) then"));
        assert!(script.contains("RunCleanupWorker(IsAdminInstallMode)"));
        assert!(script.contains("if Desktop then Args := Args + ' --desktop'"));
        assert!(script.contains("Args := 'clear-uninstalled-data'"));
        assert!(!script.contains("RemoveManagedData"));
        for name in [WINDOWS_CRT_FILE, WINDOWS_CRT_COMPANION_FILE] {
            let digest = format_digest(verified.file_sha256(name).context("signed DLL")?);
            assert!(script.contains(&format!(
                "PlainFileMatches(WorkerDirectory + '\\{name}', '{digest}')"
            )));
        }
        for removed in [
            "active-runtime-v1",
            "PrepareOfflineUpdate",
            "IsRepairInstallation",
            "UninstallRegistrationUnverified",
            "LocalDataCleanupReady",
            "ALCOMDRetireScope",
        ] {
            assert!(
                !script.contains(removed),
                "obsolete Inno transaction: {removed}"
            );
        }
        for binary in runtime_binaries(&product) {
            assert!(script.contains(&format!("CheckProgramFile(Root, '{binary}.exe'")));
        }
        assert_eq!(
            script.matches("Entry := ExpandConstant('{app}');").count(),
            2
        );
        for file in verified.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
            let source = format!(r#"Source: "runtime\{file}"; DestDir: "{{app}}";"#);
            assert_eq!(script.matches(&source).count(), 1, "{source}");
        }
        for protocol in [product.identity.uri_scheme.as_str(), "vcc", "alcom"] {
            assert!(script.contains(&format!("URLAssociations', '{protocol}'")));
            assert!(script.contains(&format!(
                r"ApplyProtocol(Remove, 'Software\Classes\{protocol}',"
            )));
            assert!(script.contains(&format!(
                r"Software\Classes\{}.{protocol}', 'URL Protocol'",
                product.identity.bundle_identifier
            )));
        }
        for extension in product.formats.desktop_extensions() {
            assert!(script.contains(&format!("FileAssociations', '.{extension}'")));
            assert!(script.contains(&format!(
                r"Software\Classes\.{extension}\OpenWithProgids', '{}.{extension}'",
                product.identity.bundle_identifier
            )));
        }
        if let Some(iscc) = std::env::var_os("ALCOMD_TEST_ISCC") {
            let output = std::process::Command::new(iscc)
                .current_dir(alcomd_platform::external_filesystem_path(layout.path()).as_ref())
                .args(["/Qp", "alcomd.iss"])
                .output()?;
            ensure!(
                output.status.success(),
                "Inno template compilation failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(())
    }

    #[test]
    fn msi_layout_has_dual_scope_and_precise_preflight_actions() -> anyhow::Result<()> {
        let (source, candidate) = fixture(Target::Windows)?;
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        let stage = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let layout = stage.path().join("msi-layout");
        let variant = package::Variant::Msi(None);
        let sha256 = package::export(
            &crate::workspace_root(),
            source.path(),
            &layout,
            &product,
            &candidate,
            package::Format::Msi,
            variant,
        )?;
        let copied = layout.join("runtime");
        assert_eq!(variant.verify(&copied, &candidate)?.manifest_sha256, sha256);
        let source = fs::read_to_string(layout.join(msi::AUTHORING))?;
        assert!(source.contains("Scope=\"perUserOrMachine\""));
        assert!(source.contains(&product.identity.windows_msi_upgrade_code));
        assert!(source.contains("Name=\"ALCOMD MSI\""));
        assert!(
            source.contains("Schedule=\"afterInstallInitialize\" AllowSameVersionUpgrades=\"yes\"")
        );
        assert!(
            source.contains("VersionNT64 AND MsiNTProductType = 1 AND ALCOMD_OS_BUILD &gt;= 22000")
        );
        assert!(source.contains(
            "Id=\"OperatingSystemBuild\" Root=\"HKLM\" Bitness=\"always64\" Type=\"raw\""
        ));
        assert!(source.contains("Name=\"CurrentBuildNumber\""));
        assert!(source.contains(r#"Property Id="ALCOMD_DELETE_LOCAL_DATA" Secure="yes" />"#));
        assert!(source.contains(r#"Property Id="ALCOMD_UPDATE" Secure="yes" />"#));
        assert!(
            source.contains(r#"Launch Condition="NOT ALCOMD_UPDATE OR (WIX_UPGRADE_DETECTED AND"#)
        );
        assert!(
            source.contains(r#"Condition="NOT Installed AND NOT ALCOMD_UPDATE AND UILevel = 5""#)
        );
        assert!(source.contains(r#"Dialog="ConfirmUpdate" After="SelectInstallDirectory" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED AND UILevel = 5""#));
        assert!(source.contains(r#"Action="CheckUserInteractive" After="ConfirmUpdate""#));
        assert!(source.contains(r#"Action="PrepareMsiUpdate" After="CheckMachineInteractive" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED AND UILevel = 5""#));
        assert!(source.contains(r#"Action="CheckUpdatePrograms" After="CheckMachineExecute" Condition="ALCOMD_UPDATE AND WIX_UPGRADE_DETECTED""#));
        assert!(source.contains(r#"Property="ALCOMD_DELETE_LOCAL_DATA" CheckBoxValue="1""#));
        assert!(source.contains(r#"Event="NewDialog" Value="RemoveInstalled""#));
        assert!(source.contains(r#"ExeCommand="clear-local-data &quot;[UserSID]&quot;""#));
        assert!(source.contains(r#"Action="ClearLocalData" After="InstallFinalize" Condition="Installed AND REMOVE ~= &quot;ALL&quot; AND ALCOMD_DELETE_LOCAL_DATA = &quot;1&quot; AND NOT UPGRADINGPRODUCTCODE AND NOT WIX_UPGRADE_DETECTED AND NOT REINSTALL AND NOT PATCH"#));
        assert!(source.contains("Dialog=\"RepairInstalled\" Before=\"SelectScope\""));
        assert!(source.contains("Property=\"REINSTALLMODE\" Value=\"amus\""));
        assert!(source.contains("Property=\"REINSTALL\" Value=\"ALL\""));
        assert!(source.contains("Value=\"[ALCOMDROOT]\""));
        for flags in [
            " --interactive",
            " --machine --interactive",
            "",
            " --machine",
        ] {
            assert!(source.contains(&format!(
                "check-msi-installation --version &quot;[ProductVersion]&quot; --product-code &quot;[ProductCode]&quot; --root &quot;[ALCOMDROOT].&quot;{flags}\""
            )));
        }
        assert!(
            source.contains("Dialog=\"SelectInstallDirectory\" After=\"MigrateFeatureStates\"")
        );
        assert!(source.contains("Event=\"SetTargetPath\" Value=\"ALCOMDROOT\""));
        assert!(source.contains("Event=\"SpawnDialog\" Value=\"BrowseInstallDirectory\""));
        assert!(source.contains("Name=\"InstallRoot\" Type=\"string\" Value=\"[ALCOMDROOT]\""));
        assert!(source.contains("Value=\"[ALCOMD_USER_MSI_ROOT]\""));
        assert!(source.contains("Value=\"[ALCOMD_MACHINE_MSI_ROOT]\""));
        assert!(
            source.contains("Id=\"MSIINSTALLPERUSER\"")
                || source.contains("Property=\"MSIINSTALLPERUSER\"")
        );
        assert!(!layout.join("active-runtime-v1").exists());
        assert!(!source.contains("ActiveRuntimeSelector"));
        assert_eq!(
            source.matches("<File Id=").count(),
            variant.verify(&copied, &candidate)?.files().count() + 2
        );
        assert_eq!(
            source
                .matches(r#"Name="PATH" Action="set" Part="last" Value="[ALCOMDROOT]""#)
                .count(),
            2
        );
        assert!(source.contains(r#"WorkingDirectory="ALCOMDROOT""#));
        assert!(source.contains(r#"Id="DesktopFolder""#));
        assert!(source.contains(r#"Id="ProgramMenuFolder""#));
        assert!(source.contains(r#"Property Id="ALCOMD_DESKTOP_ICON" Value="1""#));
        assert!(!source.contains("ms-settings:defaultapps"));
        assert!(!source.contains("UserChoice"));
        assert!(source.contains(r#"Event="Remove" Value="DesktopIcon""#));
        assert!(source.contains(r#"MigrateFeatures="yes""#));
        assert_eq!(
            source
                .matches(r#"<ShortcutProperty Key="System.AppUserModel.ID""#)
                .count(),
            2
        );
        assert_eq!(
            source
                .matches(r#"ExeCommand="verify-msi-shortcut "#)
                .count(),
            2
        );
        assert!(!source.contains(r#"Name="runtime""#));
        assert!(!source.contains(r#"Name="bin""#));
        assert!(source.contains(&product.binaries.updater));
        assert!(source.contains(r#"Key="Software\RegisteredApplications""#));
        for extension in product.formats.desktop_extensions() {
            assert!(source.contains(&format!(r#"Name=".{extension}""#)));
            assert!(source.contains(&format!(
                r#"Key="Software\Classes\.{extension}\OpenWithProgids" Name="{}.{extension}""#,
                product.identity.bundle_identifier
            )));
        }
        for protocol in [product.identity.uri_scheme.as_str(), "vcc", "alcom"] {
            assert!(source.contains(&format!(r#"Name="{protocol}""#)));
            assert!(source.contains(&format!(
                r#"Key="Software\Classes\{protocol}" Name="URL Protocol""#
            )));
            assert!(source.contains(&format!(r#"Key="Software\Classes\{protocol}\shell\open\command" Type="string" Value="&quot;[#"#)));
            assert!(source.contains(&format!(
                r#"Key="Software\Classes\{}.{protocol}" Name="URL Protocol""#,
                product.identity.bundle_identifier
            )));
        }
        assert!(!source.contains("AppDataFolder"));
        Ok(())
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the reviewed static MSI preflight and an authorized WiX 7.0.1"]
    fn windows_wix_assembles_msi_fixture() -> anyhow::Result<()> {
        let wix = PathBuf::from(std::env::var_os("ALCOMD_MSI_TEST_WIX").context("WiX 7.0.1 path")?);
        let preflight = PathBuf::from(
            std::env::var_os("ALCOMD_MSI_TEST_PREFLIGHT").context("static MSI preflight path")?,
        );
        ensure!(
            std::env::var("ALCOMD_MSI_TEST_WIX_EULA").as_deref() == Ok("wix7"),
            "this test requires authorization to pass WiX v7 EULA acceptance"
        );
        assert!(native_package::windows_packager_version(&wix, package::Format::Msi)?.is_some());
        let (source, candidate) = fixture(Target::Windows)?;
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        let stage = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let layout = stage.path().join("msi-layout");
        package::export(
            &crate::workspace_root(),
            source.path(),
            &layout,
            &product,
            &candidate,
            package::Format::Msi,
            package::Variant::Msi(None),
        )?;
        let fixture_preflight = layout.join("preflight.exe");
        fs::remove_file(&fixture_preflight)?;
        build::copy_component(&preflight, &fixture_preflight)?;
        let asset = stage.path().join("ALCOMD-fixture.msi");
        let status = std::process::Command::new(&wix)
            .current_dir(alcomd_platform::external_filesystem_path(&layout).as_ref())
            .args([
                "build",
                "-acceptEula",
                "wix7",
                "-arch",
                "x64",
                "-pdbtype",
                "none",
                "-o",
            ])
            .arg(alcomd_platform::external_filesystem_path(&asset).as_ref())
            .arg(msi::AUTHORING)
            .status()?;
        assert!(status.success(), "WiX fixture assembly failed");
        let (size, digest) = native_package::measure_asset(&asset, package::Format::Msi)?;
        msi::verify_asset(
            &wix,
            &asset,
            &stage.path().join("inspected-msi"),
            &layout,
            &candidate,
            msi::Readback {
                variant: package::Variant::Msi(None),
                accept_wix_eula: true,
            },
        )?;
        save_windows_fixture_asset(&asset)?;
        println!("Verified WiX MSI fixture ({size} bytes, SHA-256 {digest})");
        Ok(())
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires hosted release executables and Windows SDK 10.0.26100.0 MakeAppx"]
    fn windows_sdk_roundtrips_full_msix_fixture() -> anyhow::Result<()> {
        let makeappx = match std::env::var_os("ALCOMD_MAKEAPPX") {
            Some(value) => PathBuf::from(value),
            None => PathBuf::from(
                std::env::var_os("ProgramFiles(x86)").context("Windows SDK programs directory")?,
            )
            .join("Windows Kits/10/bin/10.0.26100.0/x64/makeappx.exe"),
        };
        assert!(
            native_package::windows_packager_version(&makeappx, package::Format::Msix)?.is_some()
        );
        let identity = msix::Identity::fixture()?;
        assert!(identity.validate(false).is_err());
        let variant = package::Variant::Msix {
            identity: &identity,
            fixture: true,
            development_revision: Some(17),
        };
        let stage = tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let layout = stage.path().join("msix-layout");
        let (product, candidate, manifest) =
            hosted::export(&layout, Target::Windows, package::Format::Msix, variant)?;
        let package_dir = layout.join(msix::PACKAGE_DIRECTORY);
        let manifest_text = fs::read_to_string(package_dir.join("AppxManifest.xml"))?;
        assert!(manifest_text.contains("MinVersion=\"10.0.22000.0\""));
        assert!(manifest_text.contains("$(KnownFolder:LocalAppData)\\ALCOMD"));
        assert!(manifest_text.contains("Alias=\"alcomd.exe\""));
        assert_eq!(manifest_text.matches("<Application ").count(), 1);
        assert!(manifest_text.contains("<Application Id=\"Desktop\""));
        assert!(!manifest_text.contains(&product.binaries.updater));
        assert!(
            package_dir
                .join("runtime")
                .join(candidate.version.to_string())
                .join(format!("{}.exe", product.binaries.updater))
                .is_file()
        );
        let asset = stage.path().join("ALCOMD-fixture.msix");
        let status = std::process::Command::new(&makeappx)
            .args(["pack", "/d"])
            .arg(alcomd_platform::external_filesystem_path(&package_dir).as_ref())
            .arg("/p")
            .arg(alcomd_platform::external_filesystem_path(&asset).as_ref())
            .status()?;
        assert!(status.success(), "MakeAppx fixture assembly failed");
        let (size, digest) = native_package::measure_asset(&asset, package::Format::Msix)?;
        msix::verify_asset(
            &makeappx,
            &asset,
            &stage.path().join("unpacked"),
            &package_dir,
            &candidate,
            variant,
            manifest,
        )?;
        save_windows_fixture_asset(&asset)?;
        println!("Verified Windows SDK MSIX fixture ({size} bytes, SHA-256 {digest})");
        hosted::report_size(size);
        Ok(())
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn save_windows_fixture_asset(asset: &Path) -> anyhow::Result<()> {
        if let Some(directory) = std::env::var_os("ALCOMD_WINDOWS_PACKAGING_FIXTURE_OUTPUT") {
            let directory = std::path::absolute(directory)?;
            let (directory, _) = alcomd_platform::resolve_plain_storage_directory(&directory)?;
            let output = directory.join(asset.file_name().context("fixture file name")?);
            build::copy_component(asset, &output)?;
            println!("Retained isolated packaging fixture: {}", output.display());
        }
        Ok(())
    }

    #[test]
    fn package_layout_binds_the_copied_runtime_and_preserves_existing_outputs() -> anyhow::Result<()>
    {
        let root = crate::workspace_root();
        let product: ProductConfig = toml::from_str(include_str!("../../alcomd.product.toml"))?;
        let output = tempfile::tempdir()?;
        let output_root = output.path().canonicalize()?;
        let (stage, candidate) = fixture(Target::Linux)?;
        let stage = stage.path().canonicalize()?;
        let deb = output_root.join("deb");
        let appimage = output_root.join("appimage");
        let inno = output_root.join("inno");
        assert!(
            package::export(
                &root,
                &stage,
                &inno,
                &product,
                &candidate,
                package::Format::Inno,
                package::Variant::Fixture,
            )
            .is_err()
        );
        assert!(!inno.exists());
        for (name, format) in [
            (&deb, package::Format::Deb),
            (&appimage, package::Format::Appimage),
        ] {
            package::export(
                &root,
                &stage,
                name,
                &product,
                &candidate,
                format,
                package::Variant::Fixture,
            )?;
            assert!(
                package::export(
                    &root,
                    &stage,
                    name,
                    &product,
                    &candidate,
                    format,
                    package::Variant::Fixture
                )
                .is_err()
            );
        }
        assert!(deb.join("deb-root/DEBIAN/control").is_file());
        assert!(appimage.join("AppDir/AppRun").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let fixture = format!("{}-dist-fixture", product.product.technical_name);
            let runtime_root = format!("usr/lib/{fixture}/runtime");
            for runtime in [
                deb.join("deb-root").join(&runtime_root),
                appimage
                    .join("AppDir")
                    .join(&runtime_root)
                    .join(candidate.version.to_string()),
            ] {
                for (file, mode) in [
                    (runtime.clone(), 0o755),
                    (runtime.join(&product.binaries.cli), 0o755),
                    (runtime.join(MANIFEST_NAME), 0o644),
                    (runtime.join(SIGNATURE_NAME), 0o644),
                ] {
                    assert_eq!(file.metadata()?.permissions().mode() & 0o7777, mode);
                }
            }
            let app_dir = appimage.join("AppDir");
            for (file, mode) in [
                (app_dir.join("AppRun"), 0o755),
                (app_dir.join(format!("{fixture}.desktop")), 0o644),
                (deb.join("deb-root/DEBIAN/control"), 0o644),
            ] {
                assert_eq!(file.metadata()?.permissions().mode() & 0o7777, mode);
            }
        }
        fs::write(stage.join("LICENSE"), b"modified fixture")?;
        let output = output_root.join("tampered");
        assert!(
            package::export(
                &root,
                &stage,
                &output,
                &product,
                &candidate,
                package::Format::Deb,
                package::Variant::Fixture,
            )
            .is_err()
        );
        assert!(!output.exists());
        Ok(())
    }

    #[test]
    fn verifies_three_target_fixtures() -> anyhow::Result<()> {
        for target in [Target::Windows, Target::Linux, Target::MacOs] {
            fixture(target)?;
        }
        Ok(())
    }

    #[test]
    fn rejects_wrong_trust_candidate_and_changed_file() -> anyhow::Result<()> {
        let (root, mut candidate) = fixture(Target::Windows)?;
        let correct = SigningKey::from_bytes(&[37; 32]).verifying_key();
        let wrong = SigningKey::from_bytes(&[38; 32]).verifying_key();
        let verified = verify_fixture(root.path(), &candidate, &correct)?;
        verified.verify_copy("LICENSE", &root.path().join("LICENSE"))?;
        assert!(
            verified
                .verify_copy("LICENSE", &root.path().join("THIRD_PARTY_NOTICES.md"))
                .is_err()
        );
        assert!(
            verified
                .verify_copy("ABSENT", &root.path().join("LICENSE"))
                .is_err()
        );
        assert!(verify_fixture(root.path(), &candidate, &wrong).is_err());
        candidate.version.patch += 1;
        assert!(verify_fixture(root.path(), &candidate, &correct).is_err());
        candidate.version.patch -= 1;
        candidate.target = Target::Linux;
        assert!(verify_fixture(root.path(), &candidate, &correct).is_err());
        candidate.target = Target::Windows;
        fs::write(root.path().join("LICENSE"), b"Synthetic fixture licensE")?;
        assert!(verify_fixture(root.path(), &candidate, &correct).is_err());
        Ok(())
    }

    #[test]
    fn rejects_duplicate_or_unapproved_contents_even_when_signed() -> anyhow::Result<()> {
        let (root, candidate) = fixture(Target::Windows)?;
        let signing = SigningKey::from_bytes(&[37; 32]);
        let key = signing.verifying_key();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(root.path().join(MANIFEST_NAME))?)?;
        let files = manifest["files"].as_array_mut().context("fixture files")?;
        files.push(files[0].clone());
        let bytes = serde_json::to_vec(&manifest)?;
        fs::write(root.path().join(MANIFEST_NAME), &bytes)?;
        fs::write(
            root.path().join(SIGNATURE_NAME),
            fixture_signature(&bytes, &signing),
        )?;
        assert!(verify_fixture(root.path(), &candidate, &key).is_err());

        let (root, candidate) = fixture(Target::Windows)?;
        fs::write(root.path().join("extra.exe"), b"synthetic")?;
        assert!(verify_fixture(root.path(), &candidate, &key).is_err());
        fs::remove_file(root.path().join("extra.exe"))?;
        fs::create_dir(root.path().join("unowned"))?;
        assert!(verify_fixture(root.path(), &candidate, &key).is_err());
        Ok(())
    }

    #[test]
    fn release_preflight_requires_matching_binary_headers_and_complete_layout() -> anyhow::Result<()>
    {
        let (root, mut candidate) = fixture(Target::Windows)?;
        fs::remove_file(root.path().join(MANIFEST_NAME))?;
        fs::remove_file(root.path().join(SIGNATURE_NAME))?;
        let mut dll = synthetic_executable(Target::Windows);
        dll[87] = 0x20;
        let crt = root.path().join(WINDOWS_CRT_FILE);
        fs::write(&crt, dll)?;
        let crt_hash = format_digest(&alcomd_updater::hash_exact(fs::File::open(&crt)?, 90)?);
        let mut companion_dll = dll;
        companion_dll[2] = 1;
        let companion = root.path().join(WINDOWS_CRT_COMPANION_FILE);
        fs::write(&companion, companion_dll)?;
        let companion_hash = format_digest(&alcomd_updater::hash_exact(
            fs::File::open(&companion)?,
            90,
        )?);
        let pins = WindowsCrtDigests {
            primary: &crt_hash,
            companion: &companion_hash,
        };
        assert!(prepare_release(root.path(), &candidate, Some(pins)).is_err());
        candidate.source_commit = "1".repeat(40);
        let manifest: serde_json::Value =
            serde_json::from_slice(&prepare_release(root.path(), &candidate, Some(pins))?)?;
        let files = manifest["files"].as_array().context("release files")?;
        for (name, digest) in [
            (WINDOWS_CRT_FILE, &crt_hash),
            (WINDOWS_CRT_COMPANION_FILE, &companion_hash),
        ] {
            assert!(
                files
                    .iter()
                    .any(|entry| entry["path"] == name && entry["sha256"] == digest.as_str())
            );
        }
        assert!(prepare_release(root.path(), &candidate, None).is_err());
        let extensions = root.path().join("extensions");
        fs::create_dir(&extensions)?;
        let archive = extensions.join("example.alcomdextension");
        fs::write(&archive, b"synthetic extension archive")?;
        assert!(prepare_release(root.path(), &candidate, Some(pins)).is_err());
        fs::remove_file(archive)?;
        fs::remove_dir(extensions)?;
        let wrong_hash = "1".repeat(64);
        for wrong_pins in [
            WindowsCrtDigests {
                primary: &wrong_hash,
                ..pins
            },
            WindowsCrtDigests {
                companion: &wrong_hash,
                ..pins
            },
        ] {
            assert!(prepare_release(root.path(), &candidate, Some(wrong_pins)).is_err());
        }
        fs::write(&companion, dll)?;
        let identical_pins = WindowsCrtDigests {
            companion: &crt_hash,
            ..pins
        };
        assert!(prepare_release(root.path(), &candidate, Some(identical_pins)).is_err());
        fs::write(&companion, companion_dll)?;
        for (path, valid, primary) in [(&crt, dll, true), (&companion, companion_dll, false)] {
            fs::remove_file(path)?;
            assert!(prepare_release(root.path(), &candidate, Some(pins)).is_err());

            let mut wrong_architecture = valid;
            wrong_architecture[68..70].copy_from_slice(&[0x64, 0xaa]);
            let mut not_a_dll = valid;
            not_a_dll[87] = 0;
            for malformed in [wrong_architecture, not_a_dll] {
                fs::write(path, malformed)?;
                let malformed_hash =
                    format_digest(&alcomd_updater::hash_exact(fs::File::open(path)?, 90)?);
                let malformed_pins = if primary {
                    WindowsCrtDigests {
                        primary: &malformed_hash,
                        ..pins
                    }
                } else {
                    WindowsCrtDigests {
                        companion: &malformed_hash,
                        ..pins
                    }
                };
                assert!(prepare_release(root.path(), &candidate, Some(malformed_pins)).is_err());
            }
            fs::write(path, valid)?;
        }
        let cli = root.path().join("alcomd.exe");
        fs::write(&cli, synthetic_executable(Target::Linux))?;
        assert!(prepare_release(root.path(), &candidate, Some(pins)).is_err());
        fs::remove_file(cli)?;
        assert!(prepare_release(root.path(), &candidate, Some(pins)).is_err());
        Ok(())
    }
}
mod windows_associations;
