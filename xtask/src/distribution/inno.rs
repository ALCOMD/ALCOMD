use std::fmt::Write as _;
use std::path::Path;

use alcomd_platform::{
    WINDOWS_INNO_UNINSTALL_REQUEST, WINDOWS_PENDING_BACKEND_RANGE, WINDOWS_PRODUCT_SIDECARS,
};
use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, Target, VerifiedRuntime, WINDOWS_CRT_FILE,
    format_digest,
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
    for relative in verified.files().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
        ensure!(
            relative.split('/').all(plain_segment),
            "invalid Inno runtime path"
        );
        add_file(
            &mut files,
            &format!("runtime\\{}", relative.replace('/', "\\")),
        )?;
    }
    let cli = format!("{}.exe", product.binaries.cli);
    for entry in [cli.as_str(), WINDOWS_CRT_FILE] {
        add_file(&mut files, &format!("bin\\{entry}"))?;
    }
    let mut check_programs = String::new();
    for name in super::runtime_binaries(product) {
        ensure!(plain_segment(name), "invalid Inno program name");
        writeln!(
            check_programs,
            "  CheckProgramFile(Root, 'runtime\\{name}.exe', Result);"
        )?;
    }
    writeln!(
        check_programs,
        "  CheckProgramFile(Root, 'bin\\{cli}', Result);"
    )?;

    let updater = format!("{}.exe", product.binaries.updater);
    let gui = format!("{}.exe", product.binaries.gui);
    let association_executable = format!(r"{{app}}\runtime\{gui}");
    let mut associations = super::windows_associations::values(product, &association_executable);
    let own_protocol = format!(r"Software\Classes\{scheme}");
    associations.extend([
        super::windows_associations::Value {
            key: own_protocol.clone(),
            name: String::new(),
            data: format!("URL:{} protocol", product.product.display_name),
        },
        super::windows_associations::Value {
            key: own_protocol.clone(),
            name: "URL Protocol".into(),
            data: String::new(),
        },
        super::windows_associations::Value {
            key: format!(r"{own_protocol}\shell\open\command"),
            name: String::new(),
            data: format!("\"{association_executable}\" \"%1\""),
        },
    ]);
    let mut association_calls = String::new();
    for value in associations {
        writeln!(
            association_calls,
            "  ApplyAssociation(Remove, '{}', '{}', ExpandConstant('{}'));",
            value.key.replace('\'', "''"),
            value.name.replace('\'', "''"),
            value.data.replace('\'', "''"),
        )?;
    }
    let updater_digest = verified
        .file_sha256(&updater)
        .context("Updater missing from verified Inno runtime")?;
    let mut root_worker_checks = String::new();
    for file in WINDOWS_PRODUCT_SIDECARS {
        if let Some(digest) = verified.file_sha256(file) {
            write!(
                root_worker_checks,
                " and\n    PlainFileMatches(WorkerDirectory + '\\{file}', '{}')",
                format_digest(digest)
            )?;
        }
    }
    let script = include_str!("inno.iss")
        .replace(
            "@LANGUAGES@",
            include_str!("inno-languages.iss")
                .trim_start_matches('\u{feff}')
                .trim_end(),
        )
        .replace(
            "@INTEGRATION_CODE@",
            include_str!("inno-integration.iss").trim_end(),
        )
        .replace("@ASSOCIATION_CALLS@", association_calls.trim_end())
        .replace("@CHECK_PROGRAMS@", check_programs.trim_end())
        .replace(
            "@WEBVIEW2_CODE@",
            include_str!("inno-webview2.iss").trim_end(),
        )
        .replace(
            "@UNINSTALL_DATA_CODE@",
            include_str!("inno-uninstall-data.iss").trim_end(),
        )
        .replace("@ROOT_WORKER_CHECKS@", &root_worker_checks)
        .replace("@APP_ID@", app_id)
        .replace("@APP_NAME@", &product.product.display_name)
        .replace("@APP_AUMID@", &product.identity.windows_aumid)
        .replace("@APP_PUBLISHER@", &product.product.publisher_name)
        .replace("@HOMEPAGE_URL@", homepage)
        .replace("@APP_VERSION@", &version)
        .replace("@FILE_VERSION@", &file_version)
        .replace("@FAMILY_NAME@", &product.product.family_name)
        .replace("@DATA_DIRECTORY@", &product.identity.data_directory)
        .replace("@BUNDLE_IDENTIFIER@", &product.identity.bundle_identifier)
        .replace("@TEMPLATE_EXTENSION@", template_extension)
        .replace("@BLANK_TEMPLATE_DIGEST@", blank_template)
        .replace("@INSTALL_DIRECTORY@", &product.identity.install_directory)
        .replace("@GUI_NAME@", &product.binaries.gui)
        .replace("@UPDATER_FILE@", &updater)
        .replace("@UPDATER_DIGEST@", &format_digest(updater_digest))
        .replace("@UNINSTALL_REQUEST@", WINDOWS_INNO_UNINSTALL_REQUEST)
        .replace("@PAYLOAD_MANIFEST@", MANIFEST_NAME)
        .replace(
            "@PENDING_BACKEND_RANGE@",
            &WINDOWS_PENDING_BACKEND_RANGE.to_string(),
        )
        .replace("@FILES@", files.trim_end());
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
        "Source: \"{relative}\"; DestDir: \"{{app}}\\{parent}\"; Flags: ignoreversion overwritereadonly"
    )
}
