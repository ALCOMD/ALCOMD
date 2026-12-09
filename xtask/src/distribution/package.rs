use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use alcomd_platform::{publish_path_no_replace, resolve_plain_storage_directory, sync_directory};
use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, Target, VerifiedRuntime, WINDOWS_CRT_FILE,
    format_digest, verify_fixture, verify_release,
};
use anyhow::{Context, ensure};
use clap::ValueEnum;
use ed25519_dalek::SigningKey;

use super::{FIXTURE_KEY, ProductConfig, build::copy_component, msi, msix, publish_file};

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Format {
    Inno,
    Msi,
    Msix,
    Dmg,
    Appimage,
    Deb,
}

#[derive(Clone, Copy)]
pub(super) enum Variant<'a> {
    Fixture,
    Release {
        identity: Option<&'a msix::Identity>,
    },
    Msi(Option<msi::ReleaseInputs<'a>>),
    Msix {
        identity: &'a msix::Identity,
        fixture: bool,
    },
}

impl<'a> Variant<'a> {
    pub(super) fn is_fixture(self) -> bool {
        matches!(
            self,
            Self::Fixture | Self::Msi(None) | Self::Msix { fixture: true, .. }
        )
    }

    pub(super) fn verify(
        self,
        runtime: &Path,
        candidate: &Candidate,
    ) -> anyhow::Result<VerifiedRuntime> {
        if self.is_fixture() {
            let key = SigningKey::from_bytes(&FIXTURE_KEY).verifying_key();
            verify_fixture(runtime, candidate, &key)
        } else {
            verify_release(runtime, candidate)
        }
    }

    pub(super) fn msix_identity(self) -> Option<&'a msix::Identity> {
        match self {
            Self::Release { identity } => identity,
            Self::Msi(Some(msi::ReleaseInputs { identity, .. })) | Self::Msix { identity, .. } => {
                Some(identity)
            }
            _ => None,
        }
    }
}

pub(super) fn export(
    root: &Path,
    source: &Path,
    output: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    format: Format,
    variant: Variant<'_>,
) -> anyhow::Result<[u8; 32]> {
    let for_fixture = variant.is_fixture();
    ensure!(
        (format == Format::Msi) == matches!(variant, Variant::Msi(_))
            && (format == Format::Msix) == matches!(variant, Variant::Msix { .. }),
        "MSI/MSIX packaging inputs must match the selected format"
    );
    if let Some(identity) = variant.msix_identity() {
        identity.validate(for_fixture)?;
    }
    let target = match format {
        Format::Inno | Format::Msi | Format::Msix => Target::Windows,
        Format::Dmg => Target::MacOs,
        Format::Appimage | Format::Deb => Target::Linux,
    };
    ensure!(
        candidate.target == target,
        "package format does not match target"
    );
    if target == Target::Windows && candidate.version.pre.is_empty() && !for_fixture {
        ensure!(
            variant.msix_identity().is_some(),
            "stable Windows packages require a reviewed Partner Center identity"
        );
    }
    ensure!(
        match format {
            Format::Inno | Format::Msi => true,
            Format::Msix => cfg!(all(target_os = "windows", target_arch = "x86_64")),
            Format::Dmg => cfg!(all(target_os = "macos", target_arch = "aarch64")),
            Format::Appimage | Format::Deb => for_fixture || cfg!(target_os = "linux"),
        },
        "export the package layout on its supported platform"
    );
    let (source, _) = resolve_plain_storage_directory(source)?;
    let verified = variant.verify(&source, candidate)?;
    let name = output
        .file_name()
        .context("package layout must have a name")?;
    let parent = output
        .parent()
        .context("package layout must have a parent")?;
    let (parent, identity) = resolve_plain_storage_directory(parent)?;
    ensure!(
        !parent.starts_with(&source),
        "package layout must be outside the signed runtime"
    );
    let destination = parent.join(name);
    match destination.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => anyhow::bail!("package layout destination already exists"),
    }
    let temporary = tempfile::Builder::new()
        .prefix(".alcomd-packaging-")
        .tempdir_in(&parent)?;
    let layout = temporary.path();
    let fixture = format!("{}-dist-fixture", product.product.technical_name);
    let version = candidate.version.to_string();
    let package = if for_fixture {
        fixture.as_str()
    } else {
        product.product.technical_name.as_str()
    };
    let linux_root = format!("usr/lib/{package}/runtime/{version}");
    let runtime = match format {
        Format::Inno | Format::Msi => layout.join("runtime").join(&version),
        Format::Msix => layout
            .join(msix::PACKAGE_DIRECTORY)
            .join("runtime")
            .join(&version),
        Format::Dmg => super::dmg::runtime_path(layout, product, &candidate.version),
        Format::Appimage => layout.join("AppDir").join(&linux_root),
        Format::Deb => layout.join("deb-root").join(&linux_root),
    };
    fs::create_dir_all(&runtime)?;
    for relative in verified.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
        let path = runtime.join(relative);
        fs::create_dir_all(path.parent().context("runtime file requires a parent")?)?;
        copy_component(&source.join(relative), &path)?;
    }
    ensure!(
        variant.verify(&runtime, candidate)?.manifest_sha256 == verified.manifest_sha256,
        "package copy does not match verified runtime identity"
    );
    if !for_fixture && let Some(identity) = variant.msix_identity() {
        msix::verify_runtime_family(&runtime, product, identity)?;
    }
    let manifest_digest = format_digest(&verified.manifest_sha256);
    if let Variant::Msi(preflight) = variant {
        msi::export(layout, &runtime, product, candidate, &verified, preflight)?;
    } else if let Variant::Msix { identity, .. } = variant {
        msix::export(layout, product, candidate, identity)?;
    } else if for_fixture {
        match format {
            Format::Inno => export_inno(layout, &fixture, &version)?,
            Format::Dmg => {
                super::dmg::export(root, layout, &runtime, product, candidate, &verified)?
            }
            Format::Appimage => export_fixture_appimage(root, layout, &fixture, &manifest_digest)?,
            Format::Deb => export_fixture_deb(layout, &fixture, &candidate.version)?,
            Format::Msi | Format::Msix => unreachable!("validated Windows package variant"),
        }
    } else {
        match format {
            Format::Inno => {
                export_windows_bin(layout, &runtime, product, &verified)?;
                super::inno::export(layout, product, candidate, &verified)?;
            }
            Format::Dmg => {
                super::build::check_platform_baseline(
                    root,
                    layout,
                    candidate.target,
                    super::runtime_binaries(product).map(|binary| runtime.join(binary)),
                )?;
                super::dmg::export(root, layout, &runtime, product, candidate, &verified)?;
            }
            Format::Appimage => export_product_appimage(root, layout, product, &linux_root)?,
            Format::Deb => export_product_deb(
                root,
                layout,
                &runtime,
                product,
                &candidate.version,
                &verified,
            )?,
            Format::Msi | Format::Msix => unreachable!("validated Windows package variant"),
        }
    }
    #[cfg(unix)]
    match format {
        Format::Inno | Format::Msi | Format::Msix => {}
        Format::Dmg => {
            let tree = super::dmg::bundle_path(layout, product);
            let entry = super::dmg::gui_entry(&tree, product);
            set_unix_package_modes(&tree, &runtime, product, Some(&entry))?;
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(
                tree.parent().context("DMG bundle needs a volume root")?,
                fs::Permissions::from_mode(0o755),
            )?;
            std::os::unix::fs::symlink("/Applications", tree.with_file_name("Applications"))?;
        }
        Format::Appimage => {
            let tree = layout.join("AppDir");
            set_unix_package_modes(&tree, &runtime, product, Some(&tree.join("AppRun")))?;
        }
        Format::Deb => {
            let tree = layout.join("deb-root");
            let launcher = (!for_fixture).then(|| tree.join("usr/bin").join(&product.binaries.cli));
            set_unix_package_modes(&tree, &runtime, product, launcher.as_deref())?;
            if !for_fixture {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(
                    tree.join("DEBIAN/preinst"),
                    fs::Permissions::from_mode(0o755),
                )?;
            }
        }
    }

    ensure!(
        resolve_plain_storage_directory(&parent)?.1 == identity,
        "package layout parent changed during export"
    );
    sync_directory(layout)?;
    publish_path_no_replace(layout, &destination)?;
    sync_directory(&parent)?;
    let purpose = if for_fixture { "fixture" } else { "release" };
    println!("Prepared {format:?} packing inputs for {purpose} runtime {manifest_digest}");
    Ok(verified.manifest_sha256)
}

fn export_windows_bin(
    layout: &Path,
    runtime: &Path,
    product: &ProductConfig,
    verified: &VerifiedRuntime,
) -> anyhow::Result<()> {
    let bin = layout.join("bin");
    fs::create_dir(&bin)?;
    let cli = format!(
        "{}{}",
        product.binaries.cli,
        Target::Windows.executable_suffix()
    );
    for relative in [cli.as_str(), WINDOWS_CRT_FILE] {
        let output = bin.join(relative);
        copy_component(&runtime.join(relative), &output)?;
        verified.verify_copy(relative, &output)?;
    }
    sync_directory(&bin)?;
    Ok(())
}

#[cfg(unix)]
fn set_unix_package_modes(
    directory: &Path,
    runtime: &Path,
    product: &ProductConfig,
    launcher: Option<&Path>,
) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    fs::set_permissions(directory, fs::Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            set_unix_package_modes(&path, runtime, product, launcher)?;
        } else {
            ensure!(kind.is_file(), "unexpected entry in package layout");
            let name = entry.file_name();
            let executable = launcher == Some(path.as_path())
                || (directory == runtime
                    && super::runtime_binaries(product)
                        .iter()
                        .any(|binary| name == *binary));
            let mode = if executable { 0o755 } else { 0o644 };
            fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
        }
    }
    Ok(())
}

fn export_inno(layout: &Path, fixture: &str, version: &str) -> anyhow::Result<()> {
    let script = format!(
        r#"[Setup]
AppId={fixture}
AppName=ALCOMD Packaging Fixture
AppVersion={version}
DefaultDirName={{localappdata}}\Temp\{fixture}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Uninstallable=no
CreateUninstallRegKey=no
CloseApplications=no
RestartApplications=no
UsePreviousAppDir=no
OutputBaseFilename={fixture}-{version}

[Files]
Source: "runtime\{version}\*"; DestDir: "{{app}}\runtime\{version}"; Flags: recursesubdirs

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if DirExists(WizardDirValue) or FileExists(WizardDirValue) then
    Result := 'Choose a new directory for the ALCOMD packaging fixture.';
end;
"#
    );
    publish_file(layout, "fixture.iss", script.as_bytes())
}

fn export_fixture_appimage(
    root: &Path,
    layout: &Path,
    fixture: &str,
    manifest_digest: &str,
) -> anyhow::Result<()> {
    let app = layout.join("AppDir");
    let script =
        format!("#!/bin/sh\nprintf '%s\\n' 'ALCOMD packaging fixture {manifest_digest}'\n");
    publish_file(&app, "AppRun", script.as_bytes())?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=ALCOMD Packaging Fixture\nExec=AppRun\nIcon={fixture}\nCategories=Development;\nTerminal=true\nNoDisplay=true\n"
    );
    publish_file(&app, &format!("{fixture}.desktop"), desktop.as_bytes())?;
    copy_component(
        &root.join("apps/alcomd-gui/src-tauri/icons/icon.png"),
        &app.join(format!("{fixture}.png")),
    )
}

fn export_product_appimage(
    root: &Path,
    layout: &Path,
    product: &ProductConfig,
    runtime: &str,
) -> anyhow::Result<()> {
    let app = layout.join("AppDir");
    let updater = &product.binaries.updater;
    let launcher = format!(
        "#!/bin/sh\nworker=\"${{APPDIR:?AppImage mount is unavailable}}/{runtime}/{updater}\"\nexec \"$worker\" start-portable -- \"$@\"\n"
    );
    publish_file(&app, "AppRun", launcher.as_bytes())?;
    let id = &product.identity.linux_desktop_id;
    let name = &product.product.display_name;
    let mime_types = linux_association_mime_types(&app, product)?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=AppRun %u\nIcon={id}\nCategories=Development;\nMimeType={mime_types}\n"
    );
    publish_file(&app, &format!("{id}.desktop"), desktop.as_bytes())?;
    copy_component(
        &root.join("apps/alcomd-gui/src-tauri/icons/icon.png"),
        &app.join(format!("{id}.png")),
    )
}

fn deb_version(version: &semver::Version) -> String {
    let base = format!("{}.{}.{}", version.major, version.minor, version.patch);
    if version.pre.is_empty() {
        format!("{base}-1")
    } else {
        format!("{base}~{}-1", version.pre)
    }
}

fn linux_association_mime_types(tree: &Path, product: &ProductConfig) -> anyhow::Result<String> {
    use std::fmt::Write as _;

    let scheme = &product.identity.uri_scheme;
    let mut entries =
        format!("x-scheme-handler/{scheme};x-scheme-handler/vcc;x-scheme-handler/alcom;");
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
    );
    for extension in product.formats.desktop_extensions() {
        ensure!(
            !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_lowercase()),
            "invalid desktop file extension"
        );
        let mime = format!("application/x-{extension}");
        write!(entries, "{mime};")?;
        writeln!(
            xml,
            "  <mime-type type=\"{mime}\"><glob pattern=\"*.{extension}\"/></mime-type>"
        )?;
    }
    xml.push_str("</mime-info>\n");
    let packages = tree.join("usr/share/mime/packages");
    fs::create_dir_all(&packages)?;
    publish_file(
        &packages,
        &format!("{}.xml", product.identity.linux_desktop_id),
        xml.as_bytes(),
    )?;
    Ok(entries)
}

fn export_fixture_deb(
    layout: &Path,
    fixture: &str,
    version: &semver::Version,
) -> anyhow::Result<()> {
    let control = format!(
        "Package: {fixture}\nVersion: {}\nSection: devel\nPriority: optional\nArchitecture: amd64\nMaintainer: ALCOMD Distribution Testing <noreply@vrclearn.com>\nDescription: ALCOMD packaging fixture\n Contains a signed development runtime for archive verification.\n",
        deb_version(version)
    );
    publish_deb_control(layout, &control)
}

fn export_product_deb(
    root: &Path,
    layout: &Path,
    runtime: &Path,
    product: &ProductConfig,
    version: &semver::Version,
    verified: &VerifiedRuntime,
) -> anyhow::Result<()> {
    let tree = layout.join("deb-root");
    let bin = tree.join("usr/bin");
    fs::create_dir_all(&bin)?;
    let cli = bin.join(&product.binaries.cli);
    copy_component(&runtime.join(&product.binaries.cli), &cli)?;
    verified.verify_copy(&product.binaries.cli, &cli)?;

    let package = &product.product.technical_name;
    let desktop_id = &product.identity.linux_desktop_id;
    let display = &product.product.display_name;
    let mime_types = linux_association_mime_types(&tree, product)?;
    let gui = &product.binaries.gui;
    let applications = tree.join("usr/share/applications");
    fs::create_dir_all(&applications)?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName={display}\nExec=/usr/lib/{package}/runtime/{version}/{gui} %u\nIcon={desktop_id}\nCategories=Development;\nMimeType={mime_types}\n"
    );
    publish_file(
        &applications,
        &format!("{desktop_id}.desktop"),
        desktop.as_bytes(),
    )?;
    let icons = tree.join("usr/share/icons/hicolor/256x256/apps");
    fs::create_dir_all(&icons)?;
    copy_component(
        &root.join("apps/alcomd-gui/src-tauri/icons/128x128@2x.png"),
        &icons.join(format!("{desktop_id}.png")),
    )?;

    let maintainer = &product.product.publisher_name;
    let homepage = &product.product.homepage_url;
    let control = format!(
        "Package: {package}\nVersion: {}\nSection: utils\nPriority: optional\nArchitecture: amd64\nMaintainer: {maintainer} <noreply@vrclearn.com>\nDepends: libc6 (>= 2.34), libcairo2, libdbus-1-3, libgcc-s1, libgdk-pixbuf-2.0-0, libglib2.0-0, libgtk-3-0, libjavascriptcoregtk-4.1-0, libsoup-3.0-0, libwebkit2gtk-4.1-0, desktop-file-utils, shared-mime-info\nHomepage: {homepage}\nDescription: {display} project and package management\n Contains the desktop client, Core and command line interface for Unity projects.\n",
        deb_version(version)
    );
    publish_deb_control(layout, &control)?;
    let preinst = deb_preinst(package, version, &format_digest(&verified.manifest_sha256));
    publish_file(&tree.join("DEBIAN"), "preinst", preinst.as_bytes())
}

fn deb_preinst(package: &str, version: &semver::Version, expected_digest: &str) -> String {
    // dpkg supplies the existing version before unpacking overwrites any files. On removal the
    // package manager owns the program files only. No maintenance script enters account data.
    format!(
        r#"#!/bin/sh
set -eu

[ "$1" = upgrade ] || exit 0

if dpkg --compare-versions "$2" gt "$3"; then
    printf '%s\n' '{package}: downgrading an installed package is unsupported.' >&2
    exit 1
fi

if [ "${{2#*~}}" = "$2" ] && [ "${{3#*~}}" != "$3" ]; then
    printf '%s\n' '{package}: a prerelease cannot upgrade a stable installation. Remove the stable package with your package manager before switching. User data is kept.' >&2
    exit 1
fi

if dpkg --compare-versions "$2" eq "$3"; then
    manifest="${{DPKG_ROOT:-}}/usr/lib/{package}/runtime/{version}/{MANIFEST_NAME}"
    if [ -f "$manifest" ] && [ ! -L "$manifest" ] &&
        checksum=$(sha256sum < "$manifest") && [ "${{checksum%% *}}" = '{expected_digest}' ]; then
        exit 0
    fi
    printf '%s\n' '{package}: cannot verify the same installed payload. Remove the old package with your package manager and try again. User data is kept.' >&2
    exit 1
fi
"#
    )
}

fn publish_deb_control(layout: &Path, control: &str) -> anyhow::Result<()> {
    let metadata = layout.join("deb-root/DEBIAN");
    fs::create_dir(&metadata)?;
    publish_file(&metadata, "control", control.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn deb_preinst_accepts_native_upgrade_and_exact_repair() -> anyhow::Result<()> {
        use std::process::Command;

        match Command::new("dpkg").arg("--version").output() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            result => assert!(result?.status.success()),
        }

        let root = tempfile::tempdir()?;
        let script = root.path().join("preinst");
        let runtime = root.path().join("usr/lib/alcomd/runtime/4.0.0");
        let manifest = runtime.join(MANIFEST_NAME);
        fs::create_dir_all(&runtime)?;
        fs::write(&manifest, b"hello")?;
        let version = "4.0.0".parse()?;
        let digest = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        fs::write(&script, deb_preinst("alcomd", &version, digest))?;
        let run = |arguments: &[&str]| {
            Command::new("sh")
                .arg(&script)
                .args(arguments)
                .env("DPKG_ROOT", root.path())
                .output()
        };

        assert!(run(&["install"])?.status.success());
        assert!(run(&["install", "4.0.0-1", "4.0.0-1"])?.status.success());
        assert!(
            run(&["upgrade", "4.0.0~beta.3-1", "4.0.0-1"])?
                .status
                .success()
        );
        assert!(
            run(&["upgrade", "4.0.0~beta.3-1", "4.0.1~beta.1-1"])?
                .status
                .success()
        );
        assert!(!run(&["upgrade", "4.0.1-1", "4.0.0-1"])?.status.success());
        let rejected = run(&["upgrade", "4.0.0-1", "4.0.1~beta.1-1"])?;
        assert!(!rejected.status.success());
        assert!(String::from_utf8(rejected.stderr)?.contains("stable installation"));
        assert!(run(&["upgrade", "4.0.0-1", "4.0.0-1"])?.status.success());

        fs::write(&manifest, b"different payload")?;
        let rejected = run(&["upgrade", "4.0.0-1", "4.0.0-1"])?;
        assert!(!rejected.status.success());
        assert!(String::from_utf8(rejected.stderr)?.contains("Remove the old package"));
        Ok(())
    }

    #[test]
    fn product_appimage_launcher_starts_portable_without_bridge_route() -> anyhow::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .context("xtask must have a repository root")?;
        let product: ProductConfig =
            toml::from_str(&fs::read_to_string(root.join("alcomd.product.toml"))?)?;
        let layout = tempfile::tempdir_in(root)?;
        fs::create_dir(layout.path().join("AppDir"))?;
        let runtime = "usr/lib/alcomd/runtime/4.0.0";
        export_product_appimage(root, layout.path(), &product, runtime)?;

        let launcher = fs::read_to_string(layout.path().join("AppDir/AppRun"))?;
        assert_eq!(
            launcher,
            format!(
                "#!/bin/sh\nworker=\"${{APPDIR:?AppImage mount is unavailable}}/{runtime}/{}\"\nexec \"$worker\" start-portable -- \"$@\"\n",
                product.binaries.updater
            )
        );
        assert!(!launcher.contains("bridge-v3"));
        let app = layout.path().join("AppDir");
        let desktop_id = &product.identity.linux_desktop_id;
        let desktop = fs::read_to_string(app.join(format!("{desktop_id}.desktop")))?;
        let mime =
            fs::read_to_string(app.join(format!("usr/share/mime/packages/{desktop_id}.xml")))?;
        for protocol in [product.identity.uri_scheme.as_str(), "vcc", "alcom"] {
            assert!(desktop.contains(&format!("x-scheme-handler/{protocol};")));
        }
        for extension in product.formats.desktop_extensions() {
            assert!(desktop.contains(&format!("application/x-{extension};")));
            assert!(mime.contains(&format!(r#"<glob pattern="*.{extension}"/>"#)));
        }
        Ok(())
    }
}
