use std::path::Path;

fn main() {
    let manifest = Path::new("../../alcomd.product.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(manifest).expect("product metadata");
    let mut section = "";
    let mut directory = None;
    let mut installation = None;
    let mut technical_name = None;
    let mut daemon = None;
    let mut bundle = None;
    let mut gui = None;
    let mut cli = None;
    let mut updater = None;
    let mut inno_app_id = None;
    let mut msi_upgrade_code = None;
    let mut msix_package_family = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let field = match (section, key.trim()) {
            ("[identity]", "data_directory") => &mut directory,
            ("[identity]", "install_directory") => &mut installation,
            ("[product]", "technical_name") => &mut technical_name,
            ("[binaries]", "daemon") => &mut daemon,
            ("[identity]", "bundle_identifier") => &mut bundle,
            ("[binaries]", "gui") => &mut gui,
            ("[binaries]", "cli") => &mut cli,
            ("[binaries]", "updater") => &mut updater,
            ("[identity]", "windows_app_id") => &mut inno_app_id,
            ("[identity]", "windows_msi_upgrade_code") => &mut msi_upgrade_code,
            ("[windows_msix]", "packageFamilyName") => &mut msix_package_family,
            _ => continue,
        };
        assert!(field.is_none(), "duplicate product metadata key");
        let value = value
            .trim()
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .expect("quoted product path component");
        let guid = matches!(key.trim(), "windows_app_id" | "windows_msi_upgrade_code");
        if guid {
            let inner = value
                .strip_prefix('{')
                .and_then(|value| value.strip_suffix('}'))
                .expect("braced Windows installation GUID");
            assert!(
                inner.split('-').map(str::len).eq([8, 4, 4, 4, 12])
                    && inner
                        .bytes()
                        .all(|byte| byte == b'-' || byte.is_ascii_hexdigit()),
                "invalid Windows installation GUID"
            );
        } else if key.trim() != "packageFamilyName" {
            assert!(
                !value.is_empty()
                    && value.bytes().all(|byte| byte.is_ascii_alphanumeric()
                        || matches!(byte, b'-' | b'_')
                        || key.trim() == "bundle_identifier" && byte == b'.'),
                "product path component must be a plain name"
            );
        }
        *field = Some(value);
    }
    println!(
        "cargo:rustc-env=ALCOMD_PRODUCT_DIRECTORY={}",
        directory.expect("product identity.data_directory")
    );
    println!(
        "cargo:rustc-env=ALCOMD_DAEMON_NAME={}",
        daemon.expect("product binaries.daemon")
    );
    for (key, value) in [
        ("TECHNICAL_NAME", technical_name),
        ("INSTALL_DIRECTORY", installation),
        ("BUNDLE_ID", bundle),
        ("GUI_NAME", gui),
        ("CLI_NAME", cli),
        ("UPDATER_NAME", updater),
        ("WINDOWS_APP_ID", inno_app_id),
        ("MSI_UPGRADE_CODE", msi_upgrade_code),
    ] {
        println!(
            "cargo:rustc-env=ALCOMD_{key}={}",
            value.expect("product client identity")
        );
    }

    const STORE_FAMILY: &str = "ALCOMD_MSIX_PACKAGE_FAMILY";
    println!("cargo:rerun-if-env-changed={STORE_FAMILY}");
    let development_family = std::env::var_os(STORE_FAMILY);
    let family = match &development_family {
        Some(value) => value.to_str().expect("Unicode MSIX package family"),
        None => msix_package_family.expect("product windows_msix.packageFamilyName"),
    };
    let (name, publisher) = family.rsplit_once('_').expect("MSIX package family");
    assert!(
        (3..=50).contains(&name.len())
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
            && publisher.len() == 13
            && publisher
                .bytes()
                .all(|byte| b"0123456789abcdefghjkmnpqrstvwxyz".contains(&byte)),
        "invalid MSIX package family"
    );
    println!("cargo:rustc-env={STORE_FAMILY}={family}");
}
