//! Opt-in verification of the external release candidates. No extension program is started.
use alcomd_extensions::{
    extract_extension_package, inspect_extension_directory, inspect_extension_package,
};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[test]
#[ignore = "requires the exact paired native extension assets from scripts/test-extension-reissue.py"]
fn check_paired_release_assets() {
    let candidates =
        PathBuf::from(std::env::var_os("ALCOMD_REISSUE_CANDIDATES").expect("candidate directory"));
    let scratch =
        PathBuf::from(std::env::var_os("ALCOMD_REISSUE_SCRATCH").expect("fresh scratch directory"));
    let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../docs/testing/native-extension-reissue.json"
    ))
    .expect("receipt");
    assert_eq!(cases.len(), 2);
    for case in cases {
        let id = case["id"].as_str().expect("id");
        let version = case["version"].as_str().expect("version");
        let stem = id.strip_prefix("com.vrclearn.").expect("first-party ID");
        let archive = candidates
            .join(id)
            .join(format!("{stem}-{version}.alcomdextension"));
        let digest = Sha256::digest(std::fs::read(&archive).expect("read package"));
        assert_eq!(
            alcomd_application::encode_hex(&digest),
            case["candidate"]["archive"]
        );
        let package =
            inspect_extension_package(&archive).expect("inspect manifest and file layout");
        assert_eq!(package.manifest.id, id);
        assert_eq!(package.manifest.version, version);
        assert_eq!(
            alcomd_application::encode_hex(&package.package_digest),
            case["candidate"]["content"]
        );
        assert_eq!(
            alcomd_application::encode_hex(&package.manifest_digest),
            case["candidate"]["manifest"]
        );
        let destination = scratch.join(id);
        let extracted = extract_extension_package(&archive, &destination, None).expect("extract");
        assert_eq!(extracted, package);
        assert_eq!(
            inspect_extension_directory(&destination).expect("inspect directory"),
            package
        );
        if id == alcomd_application::VRCHAT_RESOURCES_ID {
            assert!(package.manifest.backend.is_none());
            assert!(package.pages.is_empty());
            assert_eq!(package.resources.repositories.len(), 2);
            assert_eq!(package.resources.templates.len(), 6);
            let extra = destination
                .join("bin")
                .join(alcomd_extensions::CURRENT_TARGET);
            std::fs::create_dir_all(&extra).expect("isolated undeclared file");
            std::fs::write(extra.join("unlisted.exe"), b"fixture").expect("write test data");
            assert_eq!(
                inspect_extension_directory(&destination)
                    .expect_err("pure resources cannot include programs")
                    .code(),
                alcomd_extensions::PackageErrorCode::ManifestInvalid
            );
        } else {
            let backend = package.manifest.backend.expect("on-demand program");
            assert_eq!(backend.mode, alcomd_application::ExtensionRunMode::OnDemand);
            assert_eq!(package.pages.len(), 1);
            assert_eq!(package.pages[0].id, "presence");
        }
    }
}
