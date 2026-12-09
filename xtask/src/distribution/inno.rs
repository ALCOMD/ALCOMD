use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use alcomd_platform::{WINDOWS_INNO_UNINSTALL_REQUEST, WINDOWS_PRODUCT_SIDECARS};
use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, Target, VerifiedRuntime, WINDOWS_CRT_FILE,
    WINDOWS_UPDATE_STAGE_PREFIX, format_digest,
};
use anyhow::{Context, ensure};

use super::{ProductConfig, publish_file};

pub(super) fn export(
    layout: &Path,
    product: &ProductConfig,
    candidate: &Candidate,
    verified: &VerifiedRuntime,
) -> anyhow::Result<()> {
    ensure!(
        candidate.target == Target::Windows,
        "Inno requires a Windows runtime"
    );
    let version = candidate.version.to_string();
    let blank_template = include_str!("../../../specs/templates/blank-archive-sha256.txt").trim();
    let template_extension = &product.formats.template_extension;
    ensure!(
        blank_template.len() == 64
            && blank_template
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            && !template_extension.is_empty()
            && template_extension
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric()),
        "invalid Inno built-in template identity"
    );
    let ver = &candidate.version;
    ensure!(
        [ver.major, ver.minor, ver.patch]
            .iter()
            .all(|&part| u16::try_from(part).is_ok()),
        "Inno version information requires 16-bit numeric components"
    );
    let file_version = format!("{}.{}.{}.0", ver.major, ver.minor, ver.patch);
    let homepage = &product.product.homepage_url;
    ensure!(
        homepage.starts_with("https://")
            && homepage
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._:/".contains(&byte)),
        "invalid Inno product homepage"
    );
    let scheme = &product.identity.uri_scheme;
    ensure!(
        scheme
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
            && scheme.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"+.-".contains(&byte)
            }),
        "invalid Inno URI scheme"
    );
    for value in [
        &product.product.family_name,
        &product.identity.data_directory,
        &product.identity.install_directory,
        &product.identity.windows_aumid,
        &product.binaries.updater,
        &product.binaries.cli,
        &product.binaries.gui,
        &version,
    ] {
        ensure!(plain_segment(value), "invalid Inno product path component");
    }
    for value in [
        &product.product.display_name,
        &product.product.publisher_name,
    ] {
        ensure!(
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte == b' ' || byte.is_ascii_alphanumeric()),
            "invalid Inno product display text"
        );
    }
    let app_id = &product.identity.windows_app_id;
    ensure!(
        app_id.len() == 38
            && app_id.bytes().enumerate().all(|(index, byte)| match index {
                0 => byte == b'{',
                9 | 14 | 19 | 24 => byte == b'-',
                37 => byte == b'}',
                _ => byte.is_ascii_hexdigit(),
            }),
        "invalid Inno AppId"
    );

    let mut files = String::new();
    let mut update_files = String::new();
    let mut uninstall_files = String::new();
    let mut destination_checks = String::new();
    let mut runtime_directories = BTreeSet::new();
    let mut runtime_file_count = 0;
    for relative in verified.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
        ensure!(
            relative.split('/').all(plain_segment),
            "invalid Inno runtime path"
        );
        let relative = relative.replace('/', "\\");
        let installed = format!("runtime\\{version}\\{relative}");
        add_file(&mut files, &installed)?;
        writeln!(
            destination_checks,
            "  CheckInstallDestination(Root + '\\{installed}');"
        )?;
        add_uninstall_file(&mut uninstall_files, &installed)?;
        writeln!(
            update_files,
            "  if not CopyRuntimeFile(Directory, '{relative}') then Exit;"
        )?;
        if let Some((directory, _)) = installed.rsplit_once('\\') {
            runtime_directories.insert(directory.to_owned());
        }
        runtime_file_count += 1;
    }
    for entry in [
        format!("{}.exe", product.binaries.cli),
        WINDOWS_CRT_FILE.into(),
    ] {
        let installed = format!("bin\\{entry}");
        add_file(&mut files, &installed)?;
        writeln!(
            destination_checks,
            "  CheckInstallDestination(Root + '\\{installed}');"
        )?;
        writeln!(
            uninstall_files,
            "Type: files; Name: \"{{app}}\\{installed}\"; Check: IsRebuiltRegistration"
        )?;
    }
    let mut uninstall_directories = String::new();
    for directory in runtime_directories
        .iter()
        .rev()
        .map(String::as_str)
        .chain(["bin", "runtime"])
    {
        writeln!(
            uninstall_directories,
            "  RemoveEmptyProgramDirectory(Root + '\\{directory}');"
        )?;
    }

    let updater = format!("{}.exe", product.binaries.updater);
    let cli = format!("{}.exe", product.binaries.cli);
    let gui = format!("{}.exe", product.binaries.gui);
    let association_executable = format!(r"{{app}}\runtime\{version}\{gui}");
    let mut association_registry = String::new();
    for value in super::windows_associations::values(product, &association_executable) {
        let data = value.data.replace('"', "\"\"");
        let flags = if value.key == r"Software\RegisteredApplications"
            || value.key.ends_with(r"\OpenWithProgids")
        {
            "uninsdeletevalue"
        } else {
            "uninsdeletevalue uninsdeletekeyifempty"
        };
        writeln!(
            association_registry,
            "Root: HKA64; Subkey: \"{}\"; ValueType: string; ValueName: \"{}\"; ValueData: \"{data}\"; Flags: {flags}",
            value.key, value.name
        )?;
    }
    let updater_digest = verified
        .file_sha256(&updater)
        .context("Updater missing from verified Inno runtime")?;
    let gui_digest = verified
        .file_sha256(&gui)
        .context("GUI missing from verified Inno runtime")?;
    let crt_digest = verified
        .file_sha256(WINDOWS_CRT_FILE)
        .context("CRT missing from verified Inno runtime")?;
    let mut root_worker_checks = String::new();
    let mut root_worker_copies = String::new();
    for file in WINDOWS_PRODUCT_SIDECARS {
        if let Some(digest) = verified.file_sha256(file) {
            write!(
                root_worker_checks,
                " and\n    PlainFileMatches(Directory + '\\{file}', '{}')",
                format_digest(digest)
            )?;
            writeln!(
                root_worker_copies,
                "  if not FileCopy(Runtime + '\\{file}', InstallRootWorker + '\\{file}', True) then Exit;"
            )?;
        }
    }
    let script = include_str!("inno.iss")
        .replace("@LANGUAGES@", include_str!("inno-languages.iss").trim_end())
        .replace("@SCOPE_CODE@", include_str!("inno-scope.iss").trim_end())
        .replace(
            "@PROTOCOL_CODE@",
            include_str!("inno-protocol.iss").trim_end(),
        )
        .replace(
            "@WEBVIEW2_CODE@",
            include_str!("inno-webview2.iss").trim_end(),
        )
        .replace(
            "@UNINSTALL_DATA_CODE@",
            include_str!("inno-uninstall-data.iss").trim_end(),
        )
        .replace("@ROOT_WORKER_CHECKS@", &root_worker_checks)
        .replace("@ROOT_WORKER_COPIES@", root_worker_copies.trim_end())
        .replace("@APP_ID@", app_id)
        .replace("@APP_NAME@", &product.product.display_name)
        .replace("@APP_AUMID@", &product.identity.windows_aumid)
        .replace("@APP_PUBLISHER@", &product.product.publisher_name)
        .replace("@HOMEPAGE_URL@", homepage)
        .replace("@URI_SCHEME@", scheme)
        .replace("@GUI_DIGEST@", &format_digest(gui_digest))
        .replace("@APP_VERSION@", &version)
        .replace("@FILE_VERSION@", &file_version)
        .replace("@FAMILY_NAME@", &product.product.family_name)
        .replace("@DATA_DIRECTORY@", &product.identity.data_directory)
        .replace("@TEMPLATE_EXTENSION@", template_extension)
        .replace("@BLANK_TEMPLATE_DIGEST@", blank_template)
        .replace("@INSTALL_DIRECTORY@", &product.identity.install_directory)
        .replace("@GUI_NAME@", &product.binaries.gui)
        .replace("@CLI_FILE@", &cli)
        .replace("@UPDATER_FILE@", &updater)
        .replace("@UPDATER_DIGEST@", &format_digest(updater_digest))
        .replace("@CRT_FILE@", WINDOWS_CRT_FILE)
        .replace("@CRT_DIGEST@", &format_digest(crt_digest))
        .replace("@SOURCE_SHA@", &candidate.source_commit)
        .replace("@MANIFEST_NAME@", MANIFEST_NAME)
        .replace("@UPDATE_STAGE_PREFIX@", WINDOWS_UPDATE_STAGE_PREFIX)
        .replace("@UNINSTALL_REQUEST@", WINDOWS_INNO_UNINSTALL_REQUEST)
        .replace("@RUNTIME_FILE_COUNT@", &runtime_file_count.to_string())
        .replace(
            "@MANIFEST_DIGEST@",
            &format_digest(&verified.manifest_sha256),
        )
        .replace("@UPDATE_FILES@", update_files.trim_end())
        .replace("@DESTINATION_CHECKS@", destination_checks.trim_end())
        .replace("@UNINSTALL_FILES@", uninstall_files.trim_end())
        .replace("@ASSOCIATION_REGISTRY@", association_registry.trim_end())
        .replace("@UNINSTALL_DIRECTORIES@", uninstall_directories.trim_end())
        .replace("@FILES@", files.trim_end());
    publish_file(
        layout,
        "active-runtime-v1",
        format!("{version}\n").as_bytes(),
    )?;
    publish_file(layout, "LICENSE", include_bytes!("../../../LICENSE"))?;
    publish_file(
        layout,
        "ChineseSimplified.isl",
        include_bytes!("inno-translations/ChineseSimplified.isl"),
    )?;
    publish_file(
        layout,
        "setup.ico",
        include_bytes!("../../../apps/alcomd-gui/src-tauri/icons/icon.ico"),
    )?;
    publish_file(layout, "alcomd.iss", format!("\u{feff}{script}").as_bytes())
}

fn plain_segment(value: &str) -> bool {
    !value.is_empty()
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn add_file(list: &mut String, relative: &str) -> std::fmt::Result {
    let (parent, _) = relative
        .rsplit_once('\\')
        .expect("package file has a directory");
    writeln!(
        list,
        "Source: \"{relative}\"; DestDir: \"{{app}}\\{parent}\"; Flags: ignoreversion; Check: IsFreshInstallation"
    )
}

fn add_uninstall_file(list: &mut String, relative: &str) -> std::fmt::Result {
    writeln!(
        list,
        "Type: files; Name: \"{{app}}\\{relative}\"; Check: IsUpdateInstallation"
    )
}
