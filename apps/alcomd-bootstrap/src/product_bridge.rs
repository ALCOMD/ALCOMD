use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use alcomd_platform::{
    file_identity_key, open_owned_installation_record, publish_path_no_replace,
    resolve_plain_storage_directory, sync_directory, validate_installation_record_parent,
};
use alcomd_updater::distribution::{Target, format_digest, verify_installed_release};
use anyhow::{Context, ensure};
use clap::Parser;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const RECORD_LIMIT: u64 = 64 * 1024;

#[cfg(any(target_os = "macos", test))]
#[path = "product_bridge/macos_publication.rs"]
mod macos_publication;

#[derive(Parser)]
struct Arguments {
    #[arg(long, required_unless_present = "macos_publish")]
    request: Option<PathBuf>,
    /// Internal publication-only worker; never initializes account state.
    #[arg(long, hide = true, conflicts_with = "request")]
    macos_publish: Option<String>,
    /// Recheck the same committed state without deploying or initializing anything.
    #[arg(long)]
    verify_only: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    schema: u32,
    transaction_id: uuid::Uuid,
    bundle: PathBuf,
    bundle_manifest_sha256: String,
    product_manifest_sha256: String,
    destination: PathBuf,
    receipt: PathBuf,
    install_scope: String,
    #[serde(default)]
    install_destination: Option<PathBuf>,
    #[serde(default)]
    expected_installation_sha256: Option<String>,
    #[serde(default)]
    discord_consent_digest: Option<String>,
}

struct Bundle {
    format: &'static str,
    product_manifest_sha256: &'static str,
    installer: &'static str,
    initializer: &'static str,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    application_bundle: &'static str,
    files: &'static [EmbeddedFile],
}

struct EmbeddedFile {
    path: &'static str,
    sha256: &'static str,
    executable: bool,
    bytes: &'static [u8],
}

#[cfg(any(unix, test))]
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProgramPublication {
    schema: u32,
    transaction_id: uuid::Uuid,
    product_manifest_sha256: String,
    destination: PathBuf,
    stage: PathBuf,
    staged_identity: Vec<u8>,
    original_identity: Option<Vec<u8>>,
    original_sha256: Option<String>,
}

fn embedded() -> Option<Bundle> {
    include!(concat!(env!("OUT_DIR"), "/product_bridge_input.rs"))
}

pub(super) fn run() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    if let Some(input) = arguments.macos_publish {
        #[cfg(target_os = "macos")]
        return macos_publication::worker(&input);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = input;
            anyhow::bail!("application publication worker is unavailable on this host");
        }
    }
    #[cfg(target_os = "macos")]
    macos_publication::require_ordinary_account()?;
    let request_path = arguments
        .request
        .context("deployment request is required")?;
    let input = read_record(&request_path)?;
    let mut request: Request = serde_json::from_slice(&input)?;
    let bundle = embedded().context("product bridge has no verified distribution input")?;
    ensure!(
        request.schema == 1,
        "unsupported product deployment request"
    );
    ensure!(
        request.product_manifest_sha256 == bundle.product_manifest_sha256,
        "product deployment request names another signed product"
    );
    let transaction = request_path
        .parent()
        .context("missing transaction parent")?;
    let (transaction, transaction_identity) = resolve_plain_storage_directory(transaction)?;
    validate_installation_record_parent(&request_path)?;
    request.bundle = resolve_plain_storage_directory(&request.bundle)?.0;
    request.receipt = normalize_child(&request.receipt)?;
    request.destination = normalize_child(&request.destination)?;
    ensure!(
        request.bundle.parent() == Some(transaction.as_path())
            && request.receipt.parent() == Some(transaction.as_path())
            && request.receipt != request_path
            && !request.destination.starts_with(&transaction)
            && !transaction.starts_with(&request.destination),
        "deployment paths overlap or leave the private transaction"
    );
    let (format, target) = match request.install_scope.as_str() {
        "windows-current-user" | "windows-all-users" if cfg!(windows) => ("inno", Target::Windows),
        "appimage" if cfg!(target_os = "linux") => ("appimage", Target::Linux),
        "deb" if cfg!(target_os = "linux") => ("deb", Target::Linux),
        "macos" if cfg!(target_os = "macos") => ("dmg", Target::MacOs),
        _ => anyhow::bail!("deployment scope does not match this host"),
    };
    ensure!(
        format == bundle.format,
        "deployment format does not match the request"
    );
    #[cfg(windows)]
    ensure!(
        !alcomd_platform::windows_process_is_elevated()?,
        "product deployment must start under the original ordinary account"
    );
    let extracted = transaction.join("product-deployment");
    private_directory(&extracted)?;
    let mut names = BTreeSet::new();
    let mut guards = Vec::new();
    for file in bundle.files {
        ensure!(
            valid_relative(file.path) && names.insert(file.path),
            "invalid embedded product path"
        );
        ensure!(
            digest(file.bytes) == file.sha256,
            "embedded product component changed"
        );
        let path = extracted.join(file.path);
        private_tree(
            path.parent().context("component parent is absent")?,
            &extracted,
        )?;
        publish_bytes(&path, file.bytes, file.executable)?;
        let guard = open_owned_installation_record(&path)?;
        ensure!(
            hash_file(&guard)? == file.sha256,
            "extracted product component changed"
        );
        guards.push(guard);
    }
    verify_extracted_files(&extracted, &names, 0)?;
    let runtime = extracted.join("runtime");
    let verified = verify_installed_release(&runtime, target, &env!("CARGO_PKG_VERSION").parse()?)?;
    ensure!(
        format_digest(&verified.manifest_sha256) == bundle.product_manifest_sha256,
        "extracted product signature differs from the requested product"
    );
    let initializer_request = transaction.join("initializer-request.json");
    let initializer_receipt = transaction.join("initializer-receipt.json");
    let mut normalized = serde_json::to_value(&request)?;
    let fields = normalized
        .as_object_mut()
        .context("invalid deployment request")?;
    fields.remove("installDestination");
    fields.remove("expectedInstallationSha256");
    fields.remove("discordConsentDigest");
    let discord = if let Some(consent) = request.discord_consent_digest.as_deref() {
        let name = "extensions/discord.alcomdextension";
        let expected = format_digest(
            verified
                .file_sha256(name)
                .context("signed extension package missing")?,
        );
        ensure!(
            consent == expected,
            "extension consent names another signed package"
        );
        serde_json::json!({"package": runtime.join(name), "sha256": expected, "consentDigest": consent})
    } else {
        serde_json::Value::Null
    };
    fields.insert("discord".into(), discord);
    fields.insert("productRuntime".into(), serde_json::to_value(&runtime)?);
    fields.insert(
        "receipt".into(),
        serde_json::to_value(&initializer_receipt)?,
    );
    fields.insert("sourceRequestSha256".into(), digest(&input).into());
    let bytes = serde_json::to_vec(&normalized)?;
    publish_bytes(&initializer_request, &bytes, false)?;
    let initializer = extracted.join(bundle.initializer);
    let recheck = || -> anyhow::Result<()> {
        ensure!(
            read_record(&request_path)? == input
                && resolve_plain_storage_directory(&transaction)?.1 == transaction_identity,
            "deployment request or transaction directory changed"
        );
        Ok(())
    };
    recheck()?;
    if arguments.verify_only || request.receipt.try_exists()? {
        verify_deployment(&request, &input, target)?;
        return run_process(
            &initializer,
            &[
                "verify".as_ref(),
                "--request".as_ref(),
                initializer_request.as_os_str(),
            ],
        );
    }
    run_process(
        &initializer,
        &[
            "initialize".as_ref(),
            "--request".as_ref(),
            initializer_request.as_os_str(),
        ],
    )?;
    let mut receipt: serde_json::Value =
        serde_json::from_slice(&read_record(&initializer_receipt)?)?;
    ensure!(
        receipt["sourceRequestSha256"] == digest(&input)
            && receipt["requestSha256"] == digest(&bytes)
            && receipt["transactionId"] == request.transaction_id.to_string(),
        "initialization receipt does not bind this deployment"
    );
    recheck()?;
    let installed_runtime = install(&bundle, &request, &extracted, &runtime, &recheck)?;
    let installed = verify_runtime(
        &installed_runtime,
        target,
        request.install_scope == "appimage",
    )?;
    ensure!(
        installed.manifest_sha256 == verified.manifest_sha256,
        "installed product differs from verified input"
    );
    let fields = receipt
        .as_object_mut()
        .context("invalid initializer receipt")?;
    fields.insert("phase".into(), "installed".into());
    fields.insert(
        "installedRuntime".into(),
        serde_json::to_value(&installed_runtime)?,
    );
    fields.insert(
        "installedRuntimeIdentity".into(),
        serde_json::to_value(file_identity_key(&installed_runtime)?)?,
    );
    fields.insert(
        "installedManifestSha256".into(),
        bundle.product_manifest_sha256.into(),
    );
    fields.insert("installScope".into(), request.install_scope.clone().into());
    fields.insert(
        "installDestination".into(),
        serde_json::to_value(&request.install_destination)?,
    );
    ensure!(
        read_record(&request_path)? == input,
        "deployment request changed"
    );
    ensure!(
        resolve_plain_storage_directory(&transaction)?.1 == transaction_identity,
        "deployment transaction directory changed"
    );
    publish_bytes(&request.receipt, &serde_json::to_vec(&receipt)?, false)?;
    drop(guards);
    Ok(())
}

fn install(
    bundle: &Bundle,
    request: &Request,
    extracted: &Path,
    _runtime: &Path,
    recheck: &dyn Fn() -> anyhow::Result<()>,
) -> anyhow::Result<PathBuf> {
    let installer = extracted.join(bundle.installer);
    #[cfg(windows)]
    {
        let scope = if request.install_scope == "windows-all-users" {
            "/ALLUSERS"
        } else {
            "/CURRENTUSER"
        };
        recheck()?;
        run_process(
            &installer,
            &[
                "/SP-".as_ref(),
                "/SILENT".as_ref(),
                "/NOICONS".as_ref(),
                "/NORESTART".as_ref(),
                scope.as_ref(),
            ],
        )?;
        let data = alcomd_platform::DataConfig::default();
        let bootstrap = alcomd_platform::windows_inno_core_bootstrap(&data)?
            .context("installed product has no account Bootstrap")?;
        let (installed, identity) = resolve_plain_storage_directory(
            bootstrap
                .parent()
                .context("installed Bootstrap has no runtime")?,
        )?;
        let verified = verify_runtime(&installed, Target::Windows, false)?;
        ensure!(
            format_digest(&verified.manifest_sha256) == bundle.product_manifest_sha256,
            "installed product differs from the requested product"
        );
        let manifest = bundle
            .files
            .iter()
            .find(|file| {
                file.path == format!("runtime/{}", alcomd_updater::distribution::MANIFEST_NAME)
            })
            .context("embedded product manifest is absent")?;
        let source = installed_source_commit(
            &installed,
            bundle.product_manifest_sha256,
            manifest.bytes.len().try_into()?,
        )?;
        recheck()?;
        let status = windows_registration_command(&bootstrap, &installed, &source).status()?;
        ensure!(status.success(), "installed Core registration failed");
        let executable = alcomd_platform::registered_core_executable(&data)?
            .context("installed product did not register this account's Core")?;
        verify_registered_runtime(&installed, &identity, &executable)?;
        return Ok(installed);
    }
    #[cfg(target_os = "linux")]
    {
        if request.install_scope == "deb" {
            recheck()?;
            run_process(
                Path::new("/usr/bin/pkexec"),
                &[
                    "/usr/bin/apt-get".as_ref(),
                    "install".as_ref(),
                    "--assume-yes".as_ref(),
                    "--no-remove".as_ref(),
                    "--".as_ref(),
                    installer.as_os_str(),
                ],
            )?;
            let installed = Path::new("/usr/lib")
                .join(alcomd_platform::CORE_EXECUTABLE_NAME)
                .join("runtime")
                .join(env!("CARGO_PKG_VERSION"));
            run_process(
                &installed.join(alcomd_platform::CORE_EXECUTABLE_NAME),
                &["register-installation".as_ref()],
            )?;
            return Ok(installed);
        }
        let destination = request
            .install_destination
            .as_deref()
            .context("portable deployment needs a destination")?;
        alcomd_platform::PortableImage::check_destination(destination)?;
        let expected = request
            .expected_installation_sha256
            .as_deref()
            .context("portable deployment needs original file evidence")?;
        let parent = destination
            .parent()
            .context("portable destination has no parent")?;
        let stage_root = parent.join(format!(".alcomd-product-{}", request.transaction_id));
        private_directory(&stage_root)?;
        let stage = stage_root.join("installation.AppImage");
        let intent_path = extracted
            .parent()
            .context("missing transaction")?
            .join("program-publication.json");
        let intent = if intent_path.try_exists()? {
            let previous: ProgramPublication = serde_json::from_slice(&read_record(&intent_path)?)?;
            ensure!(
                previous.schema == 1
                    && previous.transaction_id == request.transaction_id
                    && previous.product_manifest_sha256 == request.product_manifest_sha256
                    && previous.destination == destination
                    && previous.stage == stage
                    && previous.original_sha256.as_deref() == Some(expected),
                "program publication belongs to another transaction"
            );
            previous
        } else {
            publish_bytes(&stage, &fs::read(&installer)?, true)?;
            let original = alcomd_platform::PortableImage::open_for_update(destination)?;
            ensure!(
                hash_file(original.file())? == expected,
                "portable installation changed before publication"
            );
            let value = ProgramPublication {
                schema: 1,
                transaction_id: request.transaction_id,
                product_manifest_sha256: request.product_manifest_sha256.clone(),
                destination: destination.to_owned(),
                stage: stage.clone(),
                staged_identity: file_identity_key(&stage)?,
                original_identity: Some(file_identity_key(destination)?),
                original_sha256: Some(expected.to_owned()),
            };
            publish_bytes(&intent_path, &serde_json::to_vec(&value)?, false)?;
            value
        };
        let staged = alcomd_platform::PortableImage::open_for_update(&stage)?;
        let installed = alcomd_platform::PortableImage::open_for_update(destination)?;
        let actual = hash_file(installed.file())?;
        let new = bundle
            .files
            .iter()
            .find(|file| file.path == bundle.installer)
            .context("embedded installer is absent")?
            .sha256;
        if portable_publication_needs_exchange(
            &intent,
            &file_identity_key(destination)?,
            &actual,
            &file_identity_key(&stage)?,
            &hash_file(staged.file())?,
            new,
        )? {
            recheck()?;
            installed.exchange_for_update(&staged)?;
        }
        // The normal AppImage entry authenticates and registers the complete runtime.
        let mut command = Command::new(destination);
        command
            .arg("--start-core")
            .env_remove("APPDIR")
            .env_remove("APPIMAGE");
        command
            .spawn()
            .context("cannot activate installed portable Core")?;
        let data = alcomd_platform::DataConfig::default();
        let installed = alcomd_platform::linux_portable_runtime(&data)?;
        wait_for_portable_core_registration(&data, &installed, || {
            verify_runtime(&installed, Target::Linux, true).map(|_| ())
        })?;
        return Ok(installed);
    }
    #[cfg(target_os = "macos")]
    {
        return install_macos(bundle, request, extracted, &installer);
    }
    #[allow(unreachable_code)]
    {
        let _ = (bundle, request, installer);
        anyhow::bail!("unsupported product deployment host")
    }
}

#[cfg(windows)]
fn installed_source_commit(
    runtime: &Path,
    expected_manifest_sha256: &str,
    manifest_limit: u64,
) -> anyhow::Result<String> {
    let bytes = alcomd_updater::read_limited(
        &runtime.join(alcomd_updater::distribution::MANIFEST_NAME),
        manifest_limit,
    )?;
    ensure!(
        digest(&bytes) == expected_manifest_sha256,
        "installed product manifest changed after verification"
    );
    let manifest: serde_json::Value = serde_json::from_slice(&bytes)?;
    Ok(manifest["sourceCommit"]
        .as_str()
        .context("verified product manifest has no source commit")?
        .to_owned())
}

#[cfg(windows)]
fn windows_registration_command(bootstrap: &Path, runtime: &Path, source: &str) -> Command {
    let mut command = Command::new(bootstrap);
    command
        .current_dir(runtime)
        .args(["register-installed-core", "--source-sha", source])
        .env_remove("ALCOMD_MCP_CLIENT_CREDENTIAL");
    command
}

#[cfg(windows)]
fn verify_registered_runtime(
    installed: &Path,
    identity: &[u8],
    executable: &Path,
) -> anyhow::Result<()> {
    let (registered, registered_identity) = resolve_plain_storage_directory(
        executable
            .parent()
            .context("installed Core has no runtime")?,
    )?;
    ensure!(
        registered == installed
            && registered_identity == identity
            && resolve_plain_storage_directory(installed)?.1 == identity,
        "another runtime owns the Core registration"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn wait_for_portable_core_registration(
    data: &alcomd_platform::DataConfig,
    installed: &Path,
    mut verify: impl FnMut() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    loop {
        if verify().is_ok() && alcomd_platform::check_linux_core_registration(data, installed)? {
            return Ok(());
        }
        ensure!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "portable product did not become ready"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

#[cfg(target_os = "macos")]
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MacPreparation {
    schema: u32,
    transaction_id: uuid::Uuid,
    product_manifest_sha256: String,
    destination: PathBuf,
    parent_identity: Vec<u8>,
    stage_nonce: uuid::Uuid,
    stage_root: PathBuf,
    stage_root_identity: Vec<u8>,
    stage: PathBuf,
    stage_identity: Vec<u8>,
}

#[cfg(target_os = "macos")]
fn validate_mac_preparation(
    value: &MacPreparation,
    request: &Request,
    destination: &Path,
    parent: &Path,
    parent_identity: &[u8],
) -> anyhow::Result<()> {
    ensure!(
        value.schema == 1
            && value.transaction_id == request.transaction_id
            && value.product_manifest_sha256 == request.product_manifest_sha256
            && value.destination == destination
            && value.parent_identity == parent_identity
            && value.stage_root
                == macos_publication::stage_root_at(
                    parent,
                    request.transaction_id,
                    value.stage_nonce
                )
            && value.stage == value.stage_root.join("application.app"),
        "application preparation changed or belongs to another transaction"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_macos(
    bundle: &Bundle,
    request: &Request,
    extracted: &Path,
    installer: &Path,
) -> anyhow::Result<PathBuf> {
    let destination = request
        .install_destination
        .as_deref()
        .context("application deployment needs a destination")?;
    let parent = destination
        .parent()
        .context("application destination has no parent")?;
    let (_, parent_identity) = resolve_plain_storage_directory(parent)?;
    let transaction = extracted.parent().context("missing transaction")?;
    let intent_path = transaction.join("program-publication.json");
    // A mounted volume is not part of the strict extracted-payload inventory.
    let mount = transaction.join("product-image-mount");
    let (installer_guard, installer_identity) = alcomd_platform::open_plain_file(installer)?;
    let expected_installer = bundle
        .files
        .iter()
        .find(|file| file.path == bundle.installer)
        .context("embedded application image is absent")?
        .sha256;
    ensure!(
        hash_file(&installer_guard)? == expected_installer,
        "application image changed before mounting"
    );
    mount_product_image(installer, &mount, &installer_identity)?;
    let result = (|| -> anyhow::Result<PathBuf> {
        let source = mount.join(bundle.application_bundle);
        resolve_plain_storage_directory(&source)?;
        let previous = if intent_path.try_exists()? {
            let intent: ProgramPublication = serde_json::from_slice(&read_record(&intent_path)?)?;
            ensure!(
                intent.schema == 1
                    && intent.transaction_id == request.transaction_id
                    && intent.product_manifest_sha256 == request.product_manifest_sha256
                    && intent.destination == destination
                    && intent.stage.parent().and_then(Path::parent) == Some(parent)
                    && intent.original_identity.is_none()
                    && intent.original_sha256.is_none(),
                "application publication belongs to another transaction"
            );
            Some(intent)
        } else {
            None
        };
        let preparation_path = transaction.join("application-preparation.json");
        if destination.try_exists()? {
            let intent = previous.context("application destination already exists")?;
            let preparation: MacPreparation =
                serde_json::from_slice(&read_record(&preparation_path)?)?;
            validate_mac_preparation(&preparation, request, destination, parent, &parent_identity)?;
            ensure!(
                intent.stage == preparation.stage
                    && intent.staged_identity == preparation.stage_identity
                    && file_identity_key(destination)? == preparation.stage_identity,
                "application destination was taken over"
            );
            verify_application_copy(&source, destination)?;
            let installed = verify_macos_application(destination, bundle.product_manifest_sha256)?;
            if preparation.stage_root.try_exists()? {
                ensure!(
                    file_identity_key(&preparation.stage_root)? == preparation.stage_root_identity,
                    "published application stage root was replaced"
                );
                if macos_publication::needs_authorized_recovery(&preparation)? {
                    macos_publication::publish(bundle, &preparation)?;
                } else {
                    // remove_dir rejects unknown entries; never recursively clean a resumed tree.
                    fs::remove_dir(&preparation.stage_root)?;
                    sync_directory(parent)?;
                }
            }
            run_process(
                &installed.join(alcomd_platform::CORE_EXECUTABLE_NAME),
                &["register-installation".as_ref()],
            )?;
            return Ok(installed);
        }
        let preparation = if preparation_path.try_exists()? {
            let value: MacPreparation = serde_json::from_slice(&read_record(&preparation_path)?)?;
            validate_mac_preparation(&value, request, destination, parent, &parent_identity)?;
            let authorized_recovery =
                previous.is_some() && macos_publication::needs_authorized_recovery(&value)?;
            ensure!(
                file_identity_key(&value.stage_root)? == value.stage_root_identity
                    && (authorized_recovery
                        || file_identity_key(&value.stage)? == value.stage_identity),
                "application preparation changed or belongs to another transaction"
            );
            value
        } else {
            // A crash before this ownership record leaves an unclaimed private tree; it is never deleted or adopted.
            let stage_nonce = uuid::Uuid::new_v4();
            let stage_root =
                macos_publication::stage_root_at(parent, request.transaction_id, stage_nonce);
            use std::os::unix::fs::DirBuilderExt;
            match fs::DirBuilder::new().mode(0o700).create(&stage_root) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                    macos_publication::validate_destination(bundle, destination)?;
                    macos_publication::create_stage(&stage_root, &parent_identity)?;
                }
                Err(error) => return Err(error.into()),
            }
            private_directory(&stage_root)?;
            let stage = stage_root.join("application.app");
            fs::DirBuilder::new().mode(0o700).create(&stage)?;
            private_directory(&stage)?;
            let value = MacPreparation {
                schema: 1,
                transaction_id: request.transaction_id,
                product_manifest_sha256: request.product_manifest_sha256.clone(),
                destination: destination.to_owned(),
                parent_identity: parent_identity.clone(),
                stage_nonce,
                stage_root_identity: file_identity_key(&stage_root)?,
                stage_identity: file_identity_key(&stage)?,
                stage_root,
                stage,
            };
            publish_bytes(&preparation_path, &serde_json::to_vec(&value)?, false)?;
            value
        };
        if let Some(intent) = &previous {
            ensure!(
                intent.stage == preparation.stage
                    && intent.staged_identity == preparation.stage_identity,
                "application stage differs from its publication record"
            );
            if macos_publication::needs_authorized_recovery(&preparation)? {
                macos_publication::publish(bundle, &preparation)?;
                ensure!(
                    file_identity_key(destination)? == preparation.stage_identity,
                    "recovered application publication changed identity"
                );
                verify_application_copy(&source, destination)?;
                let installed =
                    verify_macos_application(destination, bundle.product_manifest_sha256)?;
                run_process(
                    &installed.join(alcomd_platform::CORE_EXECUTABLE_NAME),
                    &["register-installation".as_ref()],
                )?;
                return Ok(installed);
            }
        } else {
            // ditto may resume a copy only into the exact directory recorded before the first copy.
            run_process(
                Path::new("/usr/bin/ditto"),
                &[source.as_os_str(), preparation.stage.as_os_str()],
            )?;
        }
        ensure!(
            file_identity_key(&preparation.stage)? == preparation.stage_identity,
            "application stage changed during copy"
        );
        verify_application_copy(&source, &preparation.stage)?;
        verify_macos_application(&preparation.stage, bundle.product_manifest_sha256)?;
        let intent = ProgramPublication {
            schema: 1,
            transaction_id: request.transaction_id,
            product_manifest_sha256: request.product_manifest_sha256.clone(),
            destination: destination.to_owned(),
            stage: preparation.stage.clone(),
            staged_identity: preparation.stage_identity.clone(),
            original_identity: None,
            original_sha256: None,
        };
        publish_bytes(&intent_path, &serde_json::to_vec(&intent)?, false)?;
        ensure!(
            resolve_plain_storage_directory(parent)?.1 == parent_identity,
            "application parent changed before publication"
        );
        match publish_path_no_replace(&preparation.stage, destination) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                macos_publication::publish(bundle, &preparation)?;
            }
            Err(error) => return Err(error.into()),
        }
        if preparation.stage_root.try_exists()? {
            sync_directory(&preparation.stage_root)?;
        }
        sync_directory(parent)?;
        ensure!(
            file_identity_key(destination)? == preparation.stage_identity,
            "published application identity changed"
        );
        let installed = verify_macos_application(destination, bundle.product_manifest_sha256)?;
        if preparation.stage_root.try_exists()?
            && file_identity_key(&preparation.stage_root)? == preparation.stage_root_identity
        {
            fs::remove_dir(&preparation.stage_root)?;
            sync_directory(parent)?;
        }
        run_process(
            &installed.join(alcomd_platform::CORE_EXECUTABLE_NAME),
            &["register-installation".as_ref()],
        )?;
        Ok(installed)
    })();
    // A failed detach remains recoverable at the recorded mountpoint and is never silently reported as success.
    let detached = detach_product_image(installer, &mount, &installer_identity);
    match (result, detached) {
        (Ok(runtime), Ok(())) => Ok(runtime),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => {
            Err(error.context("application installed but verified image could not be detached"))
        }
    }
}

#[cfg(target_os = "macos")]
fn verify_macos_application(application: &Path, manifest: &str) -> anyhow::Result<PathBuf> {
    let runtime = application
        .join("Contents/Resources/runtime")
        .join(env!("CARGO_PKG_VERSION"));
    let verified =
        verify_installed_release(&runtime, Target::MacOs, &env!("CARGO_PKG_VERSION").parse()?)?;
    ensure!(
        format_digest(&verified.manifest_sha256) == manifest,
        "application is not the verified product"
    );
    let gui = verified
        .binary("gui")
        .context("signed product GUI is absent")?;
    let name = gui.to_str().context("non-Unicode GUI name")?;
    verified.verify_copy(name, &application.join("Contents/MacOS").join(&gui))?;
    Ok(runtime)
}

#[cfg(target_os = "macos")]
fn verify_application_copy(source: &Path, destination: &Path) -> anyhow::Result<()> {
    fn inventory(
        root: &Path,
        path: &Path,
        depth: usize,
        output: &mut std::collections::BTreeMap<String, Option<String>>,
    ) -> anyhow::Result<()> {
        ensure!(
            depth < 24 && output.len() <= 4096,
            "application copy inventory exceeds its limit"
        );
        resolve_plain_storage_directory(path)?;
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .context("non-Unicode application path")?
                .to_owned();
            if entry.file_type()?.is_dir() {
                output.insert(relative, None);
                inventory(root, &path, depth + 1, output)?;
            } else {
                let (file, _) = alcomd_platform::open_plain_file(&path)?;
                ensure!(
                    file.metadata()?.len() <= 512 * 1024 * 1024,
                    "application file exceeds its limit"
                );
                output.insert(relative, Some(hash_file(&file)?));
            }
        }
        Ok(())
    }
    let mut expected = std::collections::BTreeMap::new();
    let mut actual = std::collections::BTreeMap::new();
    inventory(source, source, 0, &mut expected)?;
    inventory(destination, destination, 0, &mut actual)?;
    ensure!(
        expected == actual,
        "copied application differs from the verified image"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn image_mount_is_verified(
    installer: &Path,
    mount: &Path,
    expected_identity: &[u8],
) -> anyhow::Result<bool> {
    ensure!(
        file_identity_key(installer)? == expected_identity,
        "application image identity changed"
    );
    let info = Command::new("/usr/bin/hdiutil")
        .args(["info", "-plist"])
        .output()?;
    ensure!(
        info.status.success() && info.stdout.len() <= 1024 * 1024,
        "cannot read bounded system disk-image inventory"
    );
    let mut converter = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    converter
        .stdin
        .take()
        .context("system plist converter has no input")?
        .write_all(&info.stdout)?;
    let output = converter.wait_with_output()?;
    ensure!(
        output.status.success() && output.stdout.len() <= 2 * 1024 * 1024,
        "cannot convert system disk-image inventory"
    );
    let info: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let mut found = false;
    for image in info["images"]
        .as_array()
        .context("system disk-image inventory lacks images")?
    {
        let entities = image["system-entities"].as_array();
        let matching_mount = entities
            .into_iter()
            .flatten()
            .filter_map(|entity| entity["mount-point"].as_str())
            .any(|path| normalize_child(Path::new(path)).is_ok_and(|path| path == mount));
        let matching_image = image["image-path"].as_str().is_some_and(|path| {
            alcomd_platform::open_plain_file(Path::new(path))
                .is_ok_and(|(_, identity)| identity == expected_identity)
        });
        if matching_mount || matching_image {
            ensure!(
                !found && matching_mount && matching_image && image["writeable"] == false,
                "system mount is writable or belongs to a different image or mountpoint"
            );
            found = true;
        }
    }
    Ok(found)
}

#[cfg(target_os = "macos")]
fn mount_product_image(
    installer: &Path,
    mount: &Path,
    expected_identity: &[u8],
) -> anyhow::Result<()> {
    if image_mount_is_verified(installer, mount, expected_identity)? {
        return Ok(());
    }
    private_directory(mount)?;
    ensure!(
        fs::read_dir(mount)?.next().is_none(),
        "unmounted image directory contains unowned entries"
    );
    run_process(
        Path::new("/usr/bin/hdiutil"),
        &[
            "attach".as_ref(),
            "-readonly".as_ref(),
            "-nobrowse".as_ref(),
            "-noautoopen".as_ref(),
            "-verify".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            installer.as_os_str(),
        ],
    )?;
    ensure!(
        image_mount_is_verified(installer, mount, expected_identity)?,
        "new disk-image mount could not be verified"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn detach_product_image(
    installer: &Path,
    mount: &Path,
    expected_identity: &[u8],
) -> anyhow::Result<()> {
    ensure!(
        image_mount_is_verified(installer, mount, expected_identity)?,
        "refusing to detach an unverified disk image"
    );
    run_process(
        Path::new("/usr/bin/hdiutil"),
        &["detach".as_ref(), mount.as_os_str()],
    )?;
    ensure!(
        !image_mount_is_verified(installer, mount, expected_identity)?,
        "verified disk image remains mounted"
    );
    Ok(())
}

fn run_process(executable: &Path, args: &[&std::ffi::OsStr]) -> anyhow::Result<()> {
    let status = Command::new(executable)
        .args(args)
        .env_remove("ALCOMD_MCP_CLIENT_CREDENTIAL")
        .status()?;
    ensure!(
        status.success(),
        "product subprocess did not finish successfully"
    );
    Ok(())
}

#[cfg(any(target_os = "linux", test))]
fn portable_publication_needs_exchange(
    intent: &ProgramPublication,
    destination_identity: &[u8],
    destination_sha256: &str,
    stage_identity: &[u8],
    stage_sha256: &str,
    new_sha256: &str,
) -> anyhow::Result<bool> {
    if destination_identity == intent.staged_identity {
        ensure!(
            destination_sha256 == new_sha256
                && Some(stage_sha256) == intent.original_sha256.as_deref()
                && Some(stage_identity) == intent.original_identity.as_deref(),
            "published portable program changed"
        );
        Ok(false)
    } else {
        ensure!(
            Some(destination_identity) == intent.original_identity.as_deref()
                && Some(destination_sha256) == intent.original_sha256.as_deref()
                && stage_identity == intent.staged_identity
                && stage_sha256 == new_sha256,
            "portable installation changed after approval"
        );
        Ok(true)
    }
}

fn verify_runtime(
    path: &Path,
    target: Target,
    portable: bool,
) -> anyhow::Result<alcomd_updater::distribution::VerifiedRuntime> {
    let version = env!("CARGO_PKG_VERSION").parse()?;
    #[cfg(target_os = "linux")]
    if portable {
        return alcomd_updater::distribution::verify_portable_runtime(path, &version);
    }
    let _ = portable;
    verify_installed_release(path, target, &version)
}

fn verify_deployment(request: &Request, input: &[u8], target: Target) -> anyhow::Result<()> {
    let receipt: serde_json::Value = serde_json::from_slice(&read_record(&request.receipt)?)?;
    ensure!(
        receipt["schema"] == 1
            && receipt["phase"] == "installed"
            && receipt["transactionId"] == request.transaction_id.to_string()
            && receipt["sourceRequestSha256"] == digest(input)
            && receipt["productManifestSha256"] == request.product_manifest_sha256
            && receipt["installedManifestSha256"] == request.product_manifest_sha256
            && receipt["installScope"] == request.install_scope,
        "deployment receipt belongs to another request"
    );
    let runtime: PathBuf = serde_json::from_value(receipt["installedRuntime"].clone())?;
    let (runtime, identity) = resolve_plain_storage_directory(&runtime)?;
    ensure!(
        receipt["installedRuntimeIdentity"] == serde_json::to_value(identity)?,
        "installed runtime identity changed"
    );
    let product = verify_runtime(&runtime, target, request.install_scope == "appimage")?;
    ensure!(
        format_digest(&product.manifest_sha256) == request.product_manifest_sha256,
        "installed product changed"
    );
    let core =
        alcomd_platform::registered_core_executable(&alcomd_platform::DataConfig::default())?
            .context("installed Core registration is missing")?;
    ensure!(
        core.parent()
            .is_some_and(|parent| resolve_plain_storage_directory(parent)
                .is_ok_and(|(parent, _)| parent == runtime)),
        "another runtime owns the Core registration"
    );
    Ok(())
}

fn normalize_child(path: &Path) -> anyhow::Result<PathBuf> {
    ensure!(
        path.is_absolute()
            && path
                .components()
                .all(|part| !matches!(part, Component::CurDir | Component::ParentDir)),
        "deployment path is not absolute and normalized"
    );
    let parent =
        resolve_plain_storage_directory(path.parent().context("deployment path has no parent")?)?.0;
    Ok(parent.join(path.file_name().context("deployment path has no name")?))
}

fn valid_relative(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && !value.contains(['\\', ':'])
        && value
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn verify_extracted_files(
    root: &Path,
    expected: &BTreeSet<&str>,
    depth: usize,
) -> anyhow::Result<()> {
    fn visit(
        root: &Path,
        directory: &Path,
        observed: &mut BTreeSet<String>,
        depth: usize,
    ) -> anyhow::Result<()> {
        ensure!(depth < 16, "product deployment path is too deep");
        resolve_plain_storage_directory(directory)?;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(root, &path, observed, depth + 1)?;
            } else {
                alcomd_platform::open_plain_file(&path)?;
                ensure!(
                    observed.len() < 4096,
                    "product deployment contains too many files"
                );
                observed.insert(
                    path.strip_prefix(root)?
                        .to_str()
                        .context("non-Unicode product path")?
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    let mut observed = BTreeSet::new();
    visit(root, root, &mut observed, depth)?;
    ensure!(
        observed
            .iter()
            .map(String::as_str)
            .eq(expected.iter().copied()),
        "product deployment has unexpected files"
    );
    Ok(())
}

fn private_directory(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    #[cfg(windows)]
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    resolve_plain_storage_directory(path)?;
    validate_installation_record_parent(&path.join(".probe"))?;
    Ok(())
}

fn private_tree(path: &Path, root: &Path) -> anyhow::Result<()> {
    ensure!(
        path.starts_with(root),
        "component parent escapes product directory"
    );
    if path == root {
        return Ok(());
    }
    private_tree(path.parent().context("missing component ancestor")?, root)?;
    private_directory(path)
}

fn publish_bytes(path: &Path, bytes: &[u8], executable: bool) -> anyhow::Result<()> {
    match open_owned_installation_record(path) {
        Ok(file) => {
            ensure!(
                hash_file(&file)? == digest(bytes),
                "transaction artifact changed"
            );
            return Ok(());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path.parent().context("artifact needs a parent")?;
    validate_installation_record_parent(path)?;
    let identity = resolve_plain_storage_directory(parent)?.1;
    let stage = parent.join(format!(".deploy-{}", uuid::Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if executable { 0o700 } else { 0o600 });
    }
    let mut file = options.open(&stage)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    ensure!(
        resolve_plain_storage_directory(parent)?.1 == identity,
        "artifact parent changed"
    );
    publish_path_no_replace(&stage, path)?;
    sync_directory(parent)?;
    let _ = executable;
    Ok(())
}

fn read_record(path: &Path) -> anyhow::Result<Vec<u8>> {
    ensure!(path.is_absolute(), "deployment request must be absolute");
    let mut bytes = Vec::new();
    open_owned_installation_record(path)?
        .take(RECORD_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= RECORD_LIMIT,
        "deployment record is too large"
    );
    Ok(bytes)
}

fn hash_file(file: &fs::File) -> anyhow::Result<String> {
    Ok(format_digest(&alcomd_updater::hash_exact(
        file.try_clone()?,
        file.metadata()?.len(),
    )?))
}

fn digest(bytes: &[u8]) -> String {
    format_digest(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    mod windows_registration {
        include!("product_bridge/windows_registration_tests.rs");
    }

    #[cfg(target_os = "linux")]
    mod linux_registration {
        include!("product_bridge/linux_registration_tests.rs");
    }

    #[test]
    fn embedded_paths_cannot_escape_the_product_root() {
        for invalid in [
            "",
            "/runtime",
            "../runtime",
            "runtime/../secret",
            "a\\b",
            "C:/runtime",
            "runtime//file",
        ] {
            assert!(!valid_relative(invalid));
        }
        assert!(valid_relative(
            "runtime/extensions/presence.alcomdextension"
        ));
    }

    #[test]
    fn portable_publication_recovers_exchange_without_accepting_another_installation()
    -> anyhow::Result<()> {
        let intent = ProgramPublication {
            schema: 1,
            transaction_id: uuid::Uuid::new_v4(),
            product_manifest_sha256: "1".repeat(64),
            destination: "application".into(),
            stage: "stage".into(),
            staged_identity: vec![2],
            original_identity: Some(vec![1]),
            original_sha256: Some("original".into()),
        };
        assert!(portable_publication_needs_exchange(
            &intent,
            &[1],
            "original",
            &[2],
            "current",
            "current"
        )?);
        assert!(!portable_publication_needs_exchange(
            &intent,
            &[2],
            "current",
            &[1],
            "original",
            "current"
        )?);
        assert!(
            portable_publication_needs_exchange(
                &intent,
                &[3],
                "current",
                &[1],
                "original",
                "current"
            )
            .is_err()
        );
        assert!(
            portable_publication_needs_exchange(
                &intent,
                &[2],
                "current",
                &[1],
                "changed",
                "current"
            )
            .is_err()
        );
        assert!(
            portable_publication_needs_exchange(
                &intent,
                &[1],
                "original",
                &[3],
                "current",
                "current"
            )
            .is_err()
        );
        Ok(())
    }
}
