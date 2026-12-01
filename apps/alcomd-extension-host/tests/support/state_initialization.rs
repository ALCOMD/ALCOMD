use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use alcomd_updater::distribution::{self, Candidate, Target};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::json;
use sha2::{Digest, Sha256};

const CHILD_ROOT: &str = "ALCOMD_TEST_INITIALIZATION_ROOT";
const CHILD_TEST: &str =
    "state_initialization::subprocess_imports_discord_with_verified_product_host";
const ID: &str = "com.vrclearn.alcomd-discord-presence";

fn target() -> Target {
    #[cfg(windows)]
    let target = Target::Windows;
    #[cfg(target_os = "linux")]
    let target = Target::Linux;
    #[cfg(target_os = "macos")]
    let target = Target::MacOs;
    target
}

fn candidate() -> Candidate {
    Candidate {
        target: target(),
        version: env!("CARGO_PKG_VERSION").parse().expect("product version"),
        source_commit: "0".repeat(40),
    }
}

fn host_name() -> String {
    format!("alcomd-extension-host{}", std::env::consts::EXE_SUFFIX)
}

fn owned_directory(path: &Path) {
    fs::create_dir(path).expect("isolated directory");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("private fixture");
    }
}

fn signed_runtime(root: &Path) -> PathBuf {
    let runtime = root.join("runtime");
    owned_directory(&runtime);
    owned_directory(&runtime.join("extensions"));
    let host = runtime.join(host_name());
    fs::copy(env!("CARGO_BIN_EXE_alcomd-extension-host"), &host).expect("actual host binary");
    for name in [
        "alcomd",
        "alcomd-gui",
        "alcomd-cli",
        "alcomd-mcp",
        "alcomd-bootstrap",
        "alcomd-updater",
        "alcomd-importer",
    ] {
        fs::hard_link(
            &host,
            runtime.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        )
        .expect("synthetic executable roles share one fixture payload");
    }
    for name in ["LICENSE", "THIRD_PARTY_NOTICES.md"] {
        fs::write(
            runtime.join(name),
            b"Isolated signed initialization fixture",
        )
        .expect("fixture notice");
    }
    let template = include_str!(
        "../../../../extensions/first-party/alcomd-extension-discord/alcomd-extension.toml"
    );
    let signing = SigningKey::from_bytes(&[17; 32]);
    let publisher = format!(
        "ed25519-sha256:{}",
        super::hex(&Sha256::digest(signing.verifying_key().to_bytes()))
    );
    let manifest = template.replace(
        "ed25519-sha256:0000000000000000000000000000000000000000000000000000000000000000",
        &publisher,
    );
    let component = include_bytes!(
        "../../../../crates/alcomd-testing/fixtures/m9/background-integration-v1.wasm"
    );
    let content = [
        ("alcomd-extension.toml", manifest.as_bytes()),
        ("component/extension.wasm", component.as_slice()),
    ];
    let package_digest = super::canonical_digest(&content);
    let mut message = b"ALCOMD-EXT-SIGNATURE-V1\0".to_vec();
    message.extend_from_slice(&package_digest);
    let envelope = json!({"formatVersion":1,"algorithm":"ed25519",
        "packageDigest":super::hex(&package_digest),
        "publicKey":super::hex(&signing.verifying_key().to_bytes()),
        "publisherFingerprint":publisher,"signature":super::hex(&signing.sign(&message).to_bytes())});
    let package = runtime.join("extensions/discord.alcomdextension");
    let mut zip = zip::ZipWriter::new(fs::File::create(package).expect("fixture archive"));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in content {
        zip.start_file(name, options).expect("signed archive entry");
        zip.write_all(bytes).expect("signed archive bytes");
    }
    zip.start_file("META-INF/alcomd-signature-v1.json", options)
        .expect("extension signature entry");
    zip.write_all(&serde_json::to_vec(&envelope).expect("extension signature"))
        .expect("signature bytes");
    zip.finish().expect("signed extension archive");
    let bytes =
        distribution::prepare_fixture(&runtime, &candidate()).expect("strict product layout");
    let key = SigningKey::from_bytes(&[31; 32]);
    let mut message = distribution::SIGNATURE_DOMAIN.to_vec();
    message.extend_from_slice(&bytes);
    fs::write(runtime.join(distribution::MANIFEST_NAME), bytes).expect("product manifest");
    fs::write(
        runtime.join(distribution::SIGNATURE_NAME),
        super::hex(&key.sign(&message).to_bytes()),
    )
    .expect("fixture product signature");
    runtime
}

fn bundle(root: &Path) -> PathBuf {
    let path = root.join("bundle");
    owned_directory(&path);
    let state = json!({"schema":1,"projects":[],"unityInstallations":[],"repositories":[],
        "localPackages":[],"templates":[],"discordConfigured":true,
        "discord":{"enabled":false,"projectName":false,"unityVersion":true,"editorCount":true,"customText":"Kept private"},
        "settings":{"locale":"zh-CN","appearanceMode":"dark","appearanceMotion":"reduced","fullscreen":false,
        "handleVccLinks":false,"showPrerelease":false,"hideLocalUserPackages":false,"hideOfficialRepository":false,
        "hideCuratedRepository":false,"backupCompression":"fast","favoriteTemplateIds":[]}});
    let typed: alcomd_import::NativeState =
        serde_json::from_value(state.clone()).expect("native fixture");
    let bytes = serde_json::to_vec(&state).expect("native state bytes");
    fs::write(path.join("state.json"), &bytes).expect("native state");
    fs::write(path.join("manifest.json"), serde_json::to_vec(&json!({
        "schema":1,"createdAt":"2026-12-01T00:00:00Z","records":typed.counts(),
        "files":[{"path":"state.json","size":bytes.len(),"sha256":super::hex(&Sha256::digest(&bytes))}]
    })).expect("native manifest bytes")).expect("native manifest");
    path
}

#[test]
fn standalone_initialization_uses_the_signed_runtime_host_without_a_sibling_host() {
    let fixture = super::TestDirectory::new();
    let root = fs::canonicalize(fixture.path()).expect("fixture canonical path");
    let deployment = root.join("deployment");
    owned_directory(&deployment);
    let runtime = signed_runtime(&deployment);
    bundle(&deployment);
    let executable = deployment.join(format!(
        "initializer-fixture{}",
        std::env::consts::EXE_SUFFIX
    ));
    fs::copy(
        std::env::current_exe().expect("test executable"),
        &executable,
    )
    .expect("standalone initializer test process");
    assert!(!deployment.join(host_name()).exists());
    assert!(
        !root.join(host_name()).exists(),
        "test feature's parent-directory lookup cannot hide this regression"
    );
    let output = Command::new(&executable)
        .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
        .env(CHILD_ROOT, &deployment)
        .env_remove("ALCOMD_TEST_EXTENSION_HOST")
        .output()
        .expect("isolated initializer test child");
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let key = SigningKey::from_bytes(&[31; 32]).verifying_key();
    distribution::verify_fixture(&runtime, &candidate(), &key)
        .expect("read-only product checks preserve all bytes");
    fs::write(runtime.join(distribution::SIGNATURE_NAME), "0".repeat(128))
        .expect("tamper only isolated signature");
    assert!(
        distribution::verify_fixture(&runtime, &candidate(), &key).is_err(),
        "a host path never bypasses product signature verification"
    );
}

#[tokio::test]
#[ignore = "subprocess entrypoint for the standalone initialization host regression"]
async fn subprocess_imports_discord_with_verified_product_host() {
    let root = PathBuf::from(std::env::var_os(CHILD_ROOT).expect("isolated child root"));
    let runtime = root.join("runtime");
    let verified = distribution::verify_fixture(
        &runtime,
        &candidate(),
        &SigningKey::from_bytes(&[31; 32]).verifying_key(),
    )
    .expect("signed product, file identities and platform ownership checks");
    let host = runtime.join(verified.binary("extension_host").expect("signed host role"));
    assert_ne!(
        host.parent(),
        std::env::current_exe().expect("child executable").parent()
    );
    let package = runtime.join("extensions/discord.alcomdextension");
    let archive_sha = super::hex(
        verified
            .file_sha256("extensions/discord.alcomdextension")
            .expect("signed package digest"),
    );
    let destination = root.join("state");
    let options = alcomd_daemon::DiscordImportOptions {
        package: &package,
        package_sha256: &archive_sha,
        host_executable: &host,
        publish_data_dir: &destination,
        consent_digest: None,
    };
    let receipt =
        alcomd_daemon::import_native_state(&root.join("bundle"), &destination, Some(options))
            .await
            .expect("the standalone process uses the explicitly verified runtime host");
    assert_eq!(
        receipt,
        alcomd_daemon::check_native_state(&root.join("bundle"), &destination, Some(options))
            .await
            .expect("reopen preserves the same package, host and privacy preferences")
    );
    assert_eq!(receipt["records"]["discord"], 1);
    let package = alcomd_extensions::inspect_extension_package(&package)
        .expect("signed extension remains intact");
    assert_eq!(package.manifest.id, ID);
    let missing_host = root.join(host_name());
    let missing_host_options = alcomd_daemon::DiscordImportOptions {
        host_executable: &missing_host,
        ..options
    };
    assert!(
        alcomd_daemon::import_native_state(
            &root.join("bundle"),
            &root.join("missing-host-state"),
            Some(missing_host_options)
        )
        .await
        .is_err(),
        "a missing explicit host is rejected without searching other directories"
    );
    let bad_digest = "0".repeat(64);
    let invalid = alcomd_daemon::DiscordImportOptions {
        package_sha256: &bad_digest,
        ..options
    };
    assert!(
        alcomd_daemon::import_native_state(
            &root.join("bundle"),
            &root.join("invalid-state"),
            Some(invalid)
        )
        .await
        .is_err(),
        "an explicit host never bypasses the signed distribution package digest"
    );
}
