use std::fmt::Write as _;
use std::path::Path;

use alcomd_platform::{
    WINDOWS_INNO_UNINSTALL_REQUEST, WINDOWS_PENDING_BACKEND_RANGE, WINDOWS_PRODUCT_SIDECARS,
};
use alcomd_updater::distribution::{
    Candidate, MANIFEST_NAME, SIGNATURE_NAME, Target, VerifiedRuntime, format_digest,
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
        &product.identity.bundle_identifier,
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

    let updater = format!("{}.exe", product.binaries.updater);
    // WorkerReady extracts these files before installation. Keep them at the
    // start of the solid stream in extraction order, ahead of the large EXEs.
    let mut payload: Vec<_> = verified.files().collect();
    payload.sort_by_key(|file| {
        if *file == updater {
            0
        } else if WINDOWS_PRODUCT_SIDECARS.contains(file) {
            1
        } else {
            2
        }
    });
    let mut files = String::new();
    for relative in payload.into_iter().chain([MANIFEST_NAME, SIGNATURE_NAME]) {
        ensure!(
            relative.split('/').all(plain_segment),
            "invalid Inno runtime path"
        );
        add_file(&mut files, &relative.replace('/', "\\"))?;
    }
    let mut check_programs = String::new();
    for name in super::runtime_binaries(product) {
        ensure!(plain_segment(name), "invalid Inno program name");
        writeln!(
            check_programs,
            "  CheckProgramFile(Root, '{name}.exe', Result);"
        )?;
    }
    let gui = format!("{}.exe", product.binaries.gui);
    let association_executable = format!(r"{{app}}\{gui}");
    let associations = super::windows_associations::values(product, &association_executable);
    let own_protocol = format!(r"Software\Classes\{scheme}");
    let shared_scheme = [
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
    ];
    let mut association_calls = String::new();
    let append = |association_calls: &mut String, value: super::windows_associations::Value| {
        writeln!(
            association_calls,
            "  ApplyAssociation(Remove, '{}', '{}', ExpandConstant('{}'));",
            value.key.replace('\'', "''"),
            value.name.replace('\'', "''"),
            value.data.replace('\'', "''"),
        )
    };
    for value in associations {
        append(&mut association_calls, value)?;
    }
    // The bare scheme key is shared. Seeding it never gates the application-specific candidates.
    writeln!(
        association_calls,
        "  if Remove or not RegKeyExists(HKA64, '{own_protocol}') then begin"
    )?;
    for value in shared_scheme {
        append(&mut association_calls, value)?;
    }
    writeln!(association_calls, "  end;")?;
    let updater_digest = verified
        .file_sha256(&updater)
        .context("Updater missing from verified Inno runtime")?;
    let mut root_worker_checks = String::new();
    let mut copy_cleanup_dlls = String::new();
    for file in WINDOWS_PRODUCT_SIDECARS {
        if let Some(digest) = verified.file_sha256(file) {
            writeln!(
                copy_cleanup_dlls,
                r"  if not FileCopy(Source + '{file}', WorkerDirectory + '\{file}', True) then Exit;"
            )?;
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
        .replace("@BUNDLE_ID@", &product.identity.bundle_identifier)
        .replace("@APP_NAME@", &product.product.display_name)
        .replace("@APP_AUMID@", &product.identity.windows_aumid)
        .replace("@APP_PUBLISHER@", &product.product.publisher_name)
        .replace("@HOMEPAGE_URL@", homepage)
        .replace("@APP_VERSION@", &version)
        .replace("@FILE_VERSION@", &file_version)
        .replace("@FAMILY_NAME@", &product.product.family_name)
        .replace("@COPY_CLEANUP_DLLS@", copy_cleanup_dlls.trim_end())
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
    let destination = match relative.rsplit_once('\\') {
        Some((parent, _)) => format!("{{app}}\\{parent}"),
        None => "{app}".to_owned(),
    };
    writeln!(
        list,
        "Source: \"runtime\\{relative}\"; DestDir: \"{destination}\"; Flags: ignoreversion overwritereadonly"
    )
}
