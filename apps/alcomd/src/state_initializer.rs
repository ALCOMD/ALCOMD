//! Current-format initialization. No source application or old transaction is interpreted here.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use alcomd_platform::{DaemonInstance, DataConfig, IpcConfig};
use alcomd_updater::distribution::{Target, format_digest, verify_installed_release};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{DiscordImportOptions, check_native_state, import_native_state};

const RECORD_LIMIT: u64 = 64 * 1024;
const TREE_LIMIT: u64 = 8 * 1024 * 1024 * 1024;
const INTENT: &str = "state-publication.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    schema: u32,
    transaction_id: Uuid,
    source_request_sha256: String,
    install_scope: InstallScope,
    bundle: PathBuf,
    bundle_manifest_sha256: String,
    product_runtime: PathBuf,
    product_manifest_sha256: String,
    destination: PathBuf,
    receipt: PathBuf,
    discord: Option<Discord>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum InstallScope {
    WindowsCurrentUser,
    WindowsAllUsers,
    Appimage,
    Deb,
    Macos,
}

impl InstallScope {
    fn matches_platform(&self) -> bool {
        matches!(
            (std::env::consts::OS, self),
            ("windows", Self::WindowsCurrentUser | Self::WindowsAllUsers)
                | ("linux", Self::Appimage | Self::Deb)
                | ("macos", Self::Macos)
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Discord {
    package: PathBuf,
    sha256: String,
    consent_digest: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    schema: u32,
    transaction_id: Uuid,
    request_sha256: String,
    source_request_sha256: String,
    bundle_manifest_sha256: String,
    product_manifest_sha256: String,
    destination: PathBuf,
    destination_identity: Vec<u8>,
    state_sha256: String,
    records: BTreeMap<String, usize>,
    data_schema: u32,
    config_schema: u32,
    phase: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Intent {
    request_sha256: String,
    stage: PathBuf,
    publication_sha256: String,
    receipt: Receipt,
}

struct CheckedRequest {
    value: Request,
    bytes: Vec<u8>,
    path: PathBuf,
    root: PathBuf,
    root_identity: Vec<u8>,
    parent_identity: Vec<u8>,
}

fn absolute_plain(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path
                .components()
                .all(|component| !matches!(component, Component::CurDir | Component::ParentDir)),
        "initialization paths must be absolute and normalized"
    );
    Ok(())
}

fn normalize_child(path: &Path) -> Result<PathBuf> {
    absolute_plain(path)?;
    let parent = path.parent().context("initialization path has no parent")?;
    let (parent, _) = alcomd_platform::resolve_plain_storage_directory(parent)?;
    Ok(parent.join(
        path.file_name()
            .context("initialization path has no name")?,
    ))
}

fn read_record(path: &Path) -> Result<Vec<u8>> {
    let file = alcomd_platform::open_owned_installation_record(path)?;
    let size = file.metadata()?.len();
    ensure!(size <= RECORD_LIMIT, "initialization record is too large");
    let mut bytes = Vec::new();
    file.take(RECORD_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == size, "initialization record changed");
    Ok(bytes)
}

fn digest(bytes: &[u8]) -> String {
    format_digest(&Sha256::digest(bytes))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn checked_request(path: &Path, expected_destination: &Path) -> Result<CheckedRequest> {
    absolute_plain(path)?;
    let (root, root_identity) = alcomd_platform::resolve_plain_storage_directory(
        path.parent()
            .context("initialization request has no parent")?,
    )?;
    let path = root.join(path.file_name().context("request has no file name")?);
    let bytes = read_record(&path)?;
    let mut request: Request =
        serde_json::from_slice(&bytes).context("invalid initialization request")?;
    ensure!(
        request.schema == 1
            && !request.transaction_id.is_nil()
            && request.install_scope.matches_platform()
            && valid_digest(&request.source_request_sha256)
            && valid_digest(&request.bundle_manifest_sha256)
            && valid_digest(&request.product_manifest_sha256),
        "invalid initialization request metadata"
    );
    for path in [
        &request.bundle,
        &request.product_runtime,
        &request.destination,
        &request.receipt,
    ] {
        absolute_plain(path)?;
    }
    let (bundle, _) = alcomd_platform::resolve_plain_storage_directory(&request.bundle)?;
    request.bundle = bundle.clone();
    request.destination = normalize_child(&request.destination)?;
    request.receipt = normalize_child(&request.receipt)?;
    request.product_runtime =
        alcomd_platform::resolve_plain_storage_directory(&request.product_runtime)?.0;
    let expected_destination = normalize_child(expected_destination)?;
    ensure!(
        bundle == request.bundle
            && bundle.starts_with(&root)
            && bundle != root
            && request.receipt.parent() == Some(root.as_path())
            && request.receipt != path
            && request
                .receipt
                .file_name()
                .is_some_and(|name| name != INTENT)
            && request.destination == expected_destination
            && !root.starts_with(&request.destination)
            && !request.destination.starts_with(&root)
            && !request.product_runtime.starts_with(&bundle)
            && !bundle.starts_with(&request.product_runtime)
            && !request.product_runtime.starts_with(&request.destination),
        "initialization paths overlap or target a different account"
    );
    alcomd_platform::validate_installation_record_parent(&request.bundle.join("manifest.json"))?;
    let parent = request
        .destination
        .parent()
        .context("state destination has no parent")?;
    alcomd_platform::validate_state_publication_parent(parent)?;
    let (_, parent_identity) = alcomd_platform::resolve_plain_storage_directory(parent)?;
    let manifest = read_bundle_manifest(&request.bundle)?;
    ensure!(
        digest(&manifest) == request.bundle_manifest_sha256,
        "bundle manifest differs from request"
    );
    if let Some(discord) = &mut request.discord {
        absolute_plain(&discord.package)?;
        discord.package = normalize_child(&discord.package)?;
        ensure!(
            discord.package
                == request
                    .product_runtime
                    .join("extensions/discord.alcomdextension")
                && valid_digest(&discord.sha256),
            "extension package is not part of the requested product"
        );
    }
    Ok(CheckedRequest {
        value: request,
        bytes,
        path,
        root,
        root_identity,
        parent_identity,
    })
}

fn read_bundle_manifest(bundle: &Path) -> Result<Vec<u8>> {
    let file = alcomd_platform::open_owned_installation_record(&bundle.join("manifest.json"))?;
    let size = file.metadata()?.len();
    ensure!(size <= 1024 * 1024, "bundle manifest is too large");
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == size, "bundle manifest changed");
    Ok(bytes)
}

impl CheckedRequest {
    fn check(&self) -> Result<()> {
        ensure!(
            alcomd_platform::resolve_plain_storage_directory(&self.root)?.1 == self.root_identity
                && alcomd_platform::resolve_plain_storage_directory(
                    self.value.destination.parent().context("state parent")?
                )?
                .1 == self.parent_identity
                && read_record(&self.path)? == self.bytes
                && digest(&read_bundle_manifest(&self.value.bundle)?)
                    == self.value.bundle_manifest_sha256,
            "initialization inputs or destination parent changed"
        );
        Ok(())
    }

    fn discord<'a>(&'a self, host_executable: &'a Path) -> Option<DiscordImportOptions<'a>> {
        self.value
            .discord
            .as_ref()
            .map(|discord| DiscordImportOptions {
                package: &discord.package,
                package_sha256: &discord.sha256,
                host_executable,
                publish_data_dir: &self.value.destination,
                consent_digest: discord.consent_digest.as_deref(),
            })
    }

    fn verify_product(&self) -> Result<PathBuf> {
        #[cfg(windows)]
        let target = Target::Windows;
        #[cfg(target_os = "linux")]
        let target = Target::Linux;
        #[cfg(target_os = "macos")]
        let target = Target::MacOs;
        let runtime = verify_installed_release(
            &self.value.product_runtime,
            target,
            &env!("CARGO_PKG_VERSION").parse()?,
        )?;
        ensure!(
            format_digest(&runtime.manifest_sha256) == self.value.product_manifest_sha256,
            "product manifest differs from request"
        );
        if let Some(discord) = &self.value.discord {
            ensure!(
                runtime
                    .file_sha256("extensions/discord.alcomdextension")
                    .is_some_and(|expected| format_digest(expected) == discord.sha256),
                "extension package digest differs from product"
            );
        }
        let host = runtime
            .binary("extension_host")
            .context("verified product is missing its extension host")?;
        self.check()?;
        Ok(self.value.product_runtime.join(host))
    }
}

fn record_immutable<T: Serialize>(checked: &CheckedRequest, path: &Path, value: &T) -> Result<()> {
    checked.check()?;
    ensure!(
        path.parent() == Some(checked.root.as_path()),
        "record escaped transaction"
    );
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() as u64 <= RECORD_LIMIT,
        "initialization record is too large"
    );
    let temporary = checked
        .root
        .join(format!(".state-record-{}", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    alcomd_platform::open_owned_installation_record(&temporary)?;
    checked.check()?;
    alcomd_platform::publish_path_no_replace(&temporary, path)?;
    alcomd_platform::sync_directory(&checked.root)?;
    Ok(())
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn tree_digest(root: &Path, publication: bool) -> Result<String> {
    fn visit(
        root: &Path,
        path: &Path,
        depth: usize,
        publication: bool,
        entries: &mut usize,
        bytes: &mut u64,
        hash: &mut Sha256,
    ) -> Result<()> {
        ensure!(depth <= 32, "state tree is too deep");
        alcomd_platform::resolve_plain_storage_directory(path)?;
        let mut children = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            if depth == 0
                && !publication
                && !matches!(
                    child.file_name().to_str(),
                    Some(
                        "config"
                            | "templates"
                            | "extensions"
                            | "package-cache"
                            | "user-package-staging"
                    )
                )
            {
                continue;
            }
            *entries += 1;
            ensure!(*entries <= 100_000, "state tree contains too many entries");
            let path = child.path();
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .context("non-UTF8 state path")?
                .replace('\\', "/");
            hash.update((relative.len() as u64).to_be_bytes());
            hash.update(relative.as_bytes());
            if child.file_type()?.is_dir() {
                hash.update(b"directory\0");
                visit(root, &path, depth + 1, publication, entries, bytes, hash)?;
                if publication {
                    alcomd_platform::sync_directory(&path)?;
                }
            } else {
                let (mut file, identity) = alcomd_platform::open_plain_file(&path)?;
                let size = file.metadata()?.len();
                *bytes = bytes
                    .checked_add(size)
                    .context("state byte count overflow")?;
                ensure!(*bytes <= TREE_LIMIT, "state tree is too large");
                hash.update(b"file\0");
                hash.update(size.to_be_bytes());
                let mut buffer = [0_u8; 64 * 1024];
                let mut read = 0_u64;
                loop {
                    let length = file.read(&mut buffer)?;
                    if length == 0 {
                        break;
                    }
                    read += length as u64;
                    ensure!(read <= size, "state file grew during verification");
                    hash.update(&buffer[..length]);
                }
                ensure!(
                    read == size && alcomd_platform::file_identity_key(&path)? == identity,
                    "state file changed during verification"
                );
                drop(file);
                if publication {
                    alcomd_platform::sync_plain_file(&path, &identity)
                        .context("could not flush initialized state file")?;
                }
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    hash.update(b"ALCOMD initialized state v1\0");
    visit(root, root, 0, publication, &mut 0, &mut 0, &mut hash)?;
    if publication {
        alcomd_platform::sync_directory(root)?;
    }
    Ok(format_digest(&hash.finalize()))
}

async fn state_receipt(
    checked: &CheckedRequest,
    state: &Path,
    host_executable: &Path,
) -> Result<Receipt> {
    let result = check_native_state(
        &checked.value.bundle,
        state,
        checked.discord(host_executable),
    )
    .await?;
    let (_, identity) = alcomd_platform::resolve_plain_storage_directory(state)?;
    Ok(Receipt {
        schema: 1,
        transaction_id: checked.value.transaction_id,
        request_sha256: digest(&checked.bytes),
        source_request_sha256: checked.value.source_request_sha256.clone(),
        bundle_manifest_sha256: checked.value.bundle_manifest_sha256.clone(),
        product_manifest_sha256: checked.value.product_manifest_sha256.clone(),
        destination: checked.value.destination.clone(),
        destination_identity: identity,
        state_sha256: digest(&serde_json::to_vec(&serde_json::json!({
            "bundleManifestSha256": checked.value.bundle_manifest_sha256,
            "readback": result,
            "managedContentSha256": tree_digest(state, false)?,
        }))?),
        records: serde_json::from_value(result["records"].clone())?,
        data_schema: serde_json::from_value(result["dataSchema"].clone())?,
        config_schema: serde_json::from_value(result["configSchema"].clone())?,
        phase: "committed".into(),
    })
}

fn default_destination() -> Result<PathBuf> {
    let database = alcomd_platform::state_database_location(&DataConfig::default())?;
    Ok(database
        .parent()
        .context("state data has no parent")?
        .to_owned())
}

/// Publishes only complete state while holding the same account lock as ordinary Core startup.
pub async fn initialize_state_request(path: &Path) -> Result<serde_json::Value> {
    let _instance = DaemonInstance::acquire(&IpcConfig::default())
        .context("close Core before initializing state")?;
    let checked = checked_request(path, &default_destination()?)?;
    let host_executable = checked.verify_product()?;
    initialize_checked(&checked, &host_executable).await
}

async fn initialize_checked(
    checked: &CheckedRequest,
    host_executable: &Path,
) -> Result<serde_json::Value> {
    let intent_path = checked.root.join(INTENT);
    let intent = if exists(&intent_path)? {
        let intent: Intent = serde_json::from_slice(&read_record(&intent_path)?)?;
        ensure!(
            intent.request_sha256 == digest(&checked.bytes),
            "publication belongs to another request"
        );
        ensure!(
            intent.stage.parent() == Some(checked.root.as_path())
                && intent
                    .stage
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("initialized-")),
            "publication stage escaped transaction"
        );
        intent
    } else {
        ensure!(
            !exists(&checked.value.destination)?,
            "state destination already exists"
        );
        ensure!(
            !exists(&checked.value.receipt)?,
            "receipt exists without a publication record"
        );
        let stage = checked.root.join(format!("initialized-{}", Uuid::new_v4()));
        // Failed attempts are retained in the private transaction root; no unverified tree is deleted.
        import_native_state(
            &checked.value.bundle,
            &stage,
            checked.discord(host_executable),
        )
        .await
        .context("state population failed")?;
        let receipt = state_receipt(checked, &stage, host_executable).await?;
        checked.check()?;
        let intent = Intent {
            request_sha256: digest(&checked.bytes),
            publication_sha256: tree_digest(&stage, true)?,
            stage,
            receipt,
        };
        record_immutable(checked, &intent_path, &intent)?;
        intent
    };
    if !exists(&checked.value.destination)? {
        ensure!(
            tree_digest(&intent.stage, true)? == intent.publication_sha256,
            "staged publication bytes changed"
        );
        ensure!(
            state_receipt(checked, &intent.stage, host_executable).await? == intent.receipt,
            "staged state differs from durable publication intent"
        );
        checked.check()?;
        alcomd_platform::publish_path_no_replace(&intent.stage, &checked.value.destination)?;
        alcomd_platform::sync_directory(&checked.root)?;
        alcomd_platform::sync_directory(
            checked.value.destination.parent().context("state parent")?,
        )?;
    }
    // The directory identity survives the rename and proves that an independent install is never adopted.
    let receipt = state_receipt(checked, &checked.value.destination, host_executable).await?;
    ensure!(
        receipt == intent.receipt,
        "published state does not belong to this initialization"
    );
    checked.check()?;
    if exists(&checked.value.receipt)? {
        let existing: Receipt = serde_json::from_slice(&read_record(&checked.value.receipt)?)?;
        ensure!(existing == receipt, "initialization receipt changed");
    } else {
        record_immutable(checked, &checked.value.receipt, &receipt)?;
    }
    Ok(serde_json::to_value(receipt)?)
}

/// Rechecks product bytes and actual current state; a success flag alone is never trusted.
pub async fn verify_state_request(path: &Path) -> Result<serde_json::Value> {
    let _instance = DaemonInstance::acquire(&IpcConfig::default())
        .context("close Core before verifying initialized state")?;
    let checked = checked_request(path, &default_destination()?)?;
    let host_executable = checked.verify_product()?;
    let expected: Receipt = serde_json::from_slice(&read_record(&checked.value.receipt)?)?;
    let actual = state_receipt(&checked, &checked.value.destination, &host_executable).await?;
    ensure!(
        actual == expected,
        "initialized state differs from committed receipt"
    );
    checked.check()?;
    Ok(serde_json::to_value(actual)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Fixture {
        root: PathBuf,
        request: PathBuf,
        destination: PathBuf,
        host_executable: PathBuf,
    }

    impl Fixture {
        fn new() -> Result<Self> {
            #[cfg(windows)]
            let parent = alcomd_platform::local_app_data_directory()?;
            #[cfg(unix)]
            let parent = fs::canonicalize(std::env::temp_dir())?;
            let root = parent.join(format!("alcomd-initializer-{}", Uuid::new_v4()));
            fs::create_dir(&root)?;
            let transaction = root.join("transaction");
            fs::create_dir(&transaction)?;
            let bundle = transaction.join("bundle");
            fs::create_dir(&bundle)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                for path in [&root, &transaction, &bundle] {
                    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
                }
            }
            let state = json!({
                "schema": 1,
                "projects": [], "unityInstallations": [], "repositories": [],
                "localPackages": [], "templates": [], "discordConfigured": false,
                "discord": {"enabled":false,"projectName":true,"unityVersion":true,"editorCount":true,"customText":""},
                "settings": {"locale":"zh-CN","appearanceMode":"dark","appearanceMotion":"reduced","fullscreen":false,
                    "handleVccLinks":false,"showPrerelease":false,"hideLocalUserPackages":false,
                    "hideOfficialRepository":false,"hideCuratedRepository":false,"backupCompression":"fast","favoriteTemplateIds":[]}
            });
            let typed: alcomd_import::NativeState = serde_json::from_value(state.clone())?;
            let bytes = serde_json::to_vec(&state)?;
            write_private(&bundle.join("state.json"), &bytes)?;
            let manifest = serde_json::to_vec(&json!({
                "schema":1,"createdAt":"2026-12-01T00:00:00Z","records":typed.counts(),
                "files":[{"path":"state.json","size":bytes.len(),"sha256":digest(&bytes)}]
            }))?;
            write_private(&bundle.join("manifest.json"), &manifest)?;
            fs::create_dir(root.join("runtime"))?;
            let destination = root.join("data");
            let request = transaction.join("request.json");
            let scope = match std::env::consts::OS {
                "windows" => "windows-current-user",
                "linux" => "appimage",
                "macos" => "macos",
                _ => unreachable!("supported test platform"),
            };
            write_private(
                &request,
                &serde_json::to_vec(&json!({
                    "schema":1,"transactionId":Uuid::new_v4(),"sourceRequestSha256":"1".repeat(64),
                    "installScope":scope,"bundle":bundle,"bundleManifestSha256":digest(&manifest),
                    "productRuntime":root.join("runtime"),"productManifestSha256":"2".repeat(64),
                    "destination":destination,"receipt":transaction.join("receipt.json")
                }))?,
            )?;
            let host_executable = root.join("runtime").join(format!(
                "alcomd-extension-host{}",
                std::env::consts::EXE_SUFFIX
            ));
            Ok(Self {
                root,
                request,
                destination,
                host_executable,
            })
        }

        fn change(&self, key: &str, value: serde_json::Value) -> Result<()> {
            let mut request: serde_json::Value = serde_json::from_slice(&fs::read(&self.request)?)?;
            request[key] = value;
            fs::write(&self.request, serde_json::to_vec(&request)?)?;
            Ok(())
        }
    }

    fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
        fs::write(path, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[tokio::test]
    async fn initialization_publishes_verified_state_and_retries_exact_receipt() -> Result<()> {
        let fixture = Fixture::new()?;
        let request = checked_request(&fixture.request, &fixture.destination)?;
        let receipt = initialize_checked(&request, &fixture.host_executable).await?;
        assert_eq!(receipt["phase"], "committed");
        assert_eq!(receipt["sourceRequestSha256"], "1".repeat(64));
        assert_eq!(
            receipt,
            initialize_checked(&request, &fixture.host_executable).await?
        );
        assert_eq!(
            receipt,
            serde_json::to_value(
                state_receipt(&request, &fixture.destination, &fixture.host_executable).await?
            )?
        );
        fs::create_dir(fixture.destination.join("runtime"))?;
        fs::write(
            fixture.destination.join("runtime/installed-component"),
            b"product",
        )?;
        fs::write(
            fixture.destination.join("core-installation-v1"),
            b"registration",
        )?;
        assert_eq!(
            receipt,
            initialize_checked(&request, &fixture.host_executable).await?
        );
        let config = fixture.destination.join("config/settings.toml");
        let original = fs::read_to_string(&config)?;
        fs::write(
            &config,
            original.replace("show_prerelease = false", "show_prerelease = true"),
        )?;
        assert!(
            initialize_checked(&request, &fixture.host_executable)
                .await
                .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn recovery_after_publication_before_receipt_preserves_identity_and_rejects_substitution()
    -> Result<()> {
        let fixture = Fixture::new()?;
        let request = checked_request(&fixture.request, &fixture.destination)?;
        let receipt = initialize_checked(&request, &fixture.host_executable).await?;
        fs::remove_file(&request.value.receipt)?;
        assert_eq!(
            initialize_checked(&request, &fixture.host_executable).await?,
            receipt
        );
        fs::rename(&fixture.destination, fixture.root.join("original"))?;
        fs::create_dir(&fixture.destination)?;
        fs::write(fixture.destination.join("sentinel"), b"preserved")?;
        assert!(
            initialize_checked(&request, &fixture.host_executable)
                .await
                .is_err()
        );
        assert_eq!(
            fs::read(fixture.destination.join("sentinel"))?,
            b"preserved"
        );
        Ok(())
    }

    #[tokio::test]
    async fn existing_target_and_partial_unpublished_attempt_are_preserved() -> Result<()> {
        let fixture = Fixture::new()?;
        let request = checked_request(&fixture.request, &fixture.destination)?;
        let partial = request.root.join("initialized-interrupted");
        fs::create_dir(&partial)?;
        fs::write(partial.join("evidence"), b"retained")?;
        initialize_checked(&request, &fixture.host_executable).await?;
        assert_eq!(fs::read(partial.join("evidence"))?, b"retained");
        let independent = Fixture::new()?;
        fs::create_dir(&independent.destination)?;
        fs::write(independent.destination.join("sentinel"), b"existing")?;
        let request = checked_request(&independent.request, &independent.destination)?;
        assert!(
            initialize_checked(&request, &independent.host_executable)
                .await
                .is_err()
        );
        assert_eq!(
            fs::read(independent.destination.join("sentinel"))?,
            b"existing"
        );
        Ok(())
    }

    #[test]
    fn rejects_cross_account_target_and_changed_manifest_or_unknown_request_fields() -> Result<()> {
        let fixture = Fixture::new()?;
        assert!(checked_request(&fixture.request, &fixture.root.join("other-account")).is_err());
        fixture.change("undeclared", json!(true))?;
        assert!(checked_request(&fixture.request, &fixture.destination).is_err());
        let fixture = Fixture::new()?;
        fixture.change("bundleManifestSha256", json!("0".repeat(64)))?;
        assert!(checked_request(&fixture.request, &fixture.destination).is_err());
        Ok(())
    }

    #[test]
    fn rejects_rewritten_request_and_escaping_receipt() -> Result<()> {
        let fixture = Fixture::new()?;
        let request = checked_request(&fixture.request, &fixture.destination)?;
        fixture.change("sourceRequestSha256", json!("3".repeat(64)))?;
        assert!(request.check().is_err());
        fixture.change("receipt", json!(fixture.root.join("outside.json")))?;
        assert!(checked_request(&fixture.request, &fixture.destination).is_err());
        Ok(())
    }
}
