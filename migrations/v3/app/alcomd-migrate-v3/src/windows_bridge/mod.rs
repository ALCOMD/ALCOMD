use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use alcomd_client::{AlcomdClient, ClientConfig};
use alcomd_platform::{
    DaemonInstance, DataConfig, IpcConfig, WINDOWS_ACTIVE_RUNTIME_RECORD,
    WINDOWS_BRIDGE_EMPTY_PROFILE_PROOF, approve_windows_empty_bridge_profile,
    core_installation_registration, external_filesystem_path, hold_windows_installation,
    local_app_data_directory, open_owned_installation_record,
    open_windows_machine_installation_record, resolve_plain_storage_directory,
    state_database_location, windows_current_account_sid, windows_empty_bridge_activation_proof,
    windows_process_is_elevated,
};
use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};

mod assets;
mod cleanup;
mod cleanup_schema;
mod legacy;
mod native;

use assets::Bundle;

const PRODUCT_INSTALLER: &str = "installer.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WAIT_FOR_V3: Duration = Duration::from_secs(30);
const MAX_RECORD: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Scope {
    CurrentUser,
    AllUsers,
}

impl Scope {
    fn from_frozen_args(mut arguments: impl Iterator<Item = OsString>) -> anyhow::Result<Self> {
        for flag in ["/SP-", "/SILENT", "/NOICONS"] {
            ensure!(
                arguments.next().as_deref() == Some(OsStr::new(flag)),
                "unsupported frozen updater arguments"
            );
        }
        let scope = match arguments.next().as_deref().and_then(OsStr::to_str) {
            Some("/CURRENTUSER") => Self::CurrentUser,
            Some("/ALLUSERS") => Self::AllUsers,
            _ => anyhow::bail!("frozen updater installation scope is missing"),
        };
        ensure!(
            arguments.next().is_none(),
            "unexpected frozen updater argument"
        );
        Ok(scope)
    }

    fn switch(self) -> &'static str {
        match self {
            Self::CurrentUser => "/CURRENTUSER",
            Self::AllUsers => "/ALLUSERS",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::CurrentUser => "current-user",
            Self::AllUsers => "all-users",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::CurrentUser => Self::AllUsers,
            Self::AllUsers => Self::CurrentUser,
        }
    }

    fn program_root(self, local: &Path, install_directory: &str) -> anyhow::Result<PathBuf> {
        let parent = match self {
            Self::CurrentUser => local.join("Programs"),
            Self::AllUsers => PathBuf::from(
                native::registry_value(
                    Self::AllUsers,
                    r"Software\Microsoft\Windows\CurrentVersion",
                    "ProgramFilesDir",
                )?
                .context("native Program Files is unavailable")?,
            ),
        };
        Ok(parent.join(install_directory))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    requester: String,
    scope: Scope,
    source: PathBuf,
    source_sha256: String,
    installation: legacy::Installation,
    product_manifest: String,
    bridge_manifest: String,
    journal_id: uuid::Uuid,
    transfer_credentials: bool,
    retain_discord: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitEvidence {
    plan: Plan,
    challenge: serde_json::Value,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyAccountCleanup {
    confirmed: bool,
    requester: String,
    scope: Scope,
    installation: legacy::Installation,
    cache_identity: Option<Vec<u8>>,
    product_manifest: String,
    bridge_manifest: String,
}

impl Plan {
    fn journal(&self, parent: &Path) -> PathBuf {
        parent.join(format!(".v3-bridge-data-{}", self.journal_id))
    }
}

pub(super) fn run() -> ExitCode {
    match migrate() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            native::notify(
                "ALCOMD could not finish the Windows handoff. Reopen the same verified bridge to resume. If the ALCOMD3 installation remains, it has not been removed.",
            );
            ExitCode::FAILURE
        }
    }
}

fn migrate() -> anyhow::Result<()> {
    let scope = Scope::from_frozen_args(std::env::args_os().skip(1))?;
    ensure!(
        !windows_process_is_elevated()?,
        "start migration under the original unelevated Windows account"
    );
    let bundle = assets::embedded().context("the verified Windows release bundle is missing")?;
    let local = local_app_data_directory()?;
    let (local, _) = resolve_plain_storage_directory(&local)?;
    let data = DataConfig::default();
    let database = state_database_location(&data)?;
    let destination = database
        .parent()
        .context("product data path has no parent")?;
    let data_root = destination
        .parent()
        .context("product data parent is unavailable")?;
    let program_root = scope.program_root(&local, bundle.install_directory)?;
    let program_active = verify_active_program(&bundle, scope, &program_root)?;
    let workspace = data_root.join(format!(
        ".v3-bridge-{}-{}",
        scope.label(),
        bundle.bridge_manifest
    ));
    prepare_dir(&workspace)?;
    let lock_path = workspace.join("transaction.lock");
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x0020_0000)
        .open(lock_path)?;
    let lock_metadata = lock.metadata()?;
    ensure!(
        lock_metadata.is_file() && lock_metadata.file_attributes() & 0x400 == 0,
        "invalid bridge transaction lock"
    );
    let extracted = workspace.join("assets");
    prepare_dir(&extracted)?;
    bundle.populate(&extracted)?;
    let _files = bundle.lock_files(&extracted)?;

    if resume_account_cleanup(&bundle, scope, &workspace, &program_root, destination)? {
        return Ok(());
    }
    if resume_empty_account_cleanup(&bundle, scope, &workspace, &program_root, &local)? {
        return Ok(());
    }

    let old = legacy::detect(scope)?;
    let deadline = Instant::now() + WAIT_FOR_V3;
    while old.running() {
        ensure!(
            Instant::now() < deadline,
            "close the selected v3 installation"
        );
        std::thread::sleep(Duration::from_millis(150));
    }
    let source = legacy::source(&local)?;

    let Some(source) = source else {
        if scope == Scope::AllUsers {
            if !program_active {
                prepare_program_stage(&bundle, scope, &extracted, &program_root)?;
                ensure!(
                    legacy::detect(scope)? == old
                        && !old.running()
                        && legacy::source(&local)?.is_none(),
                    "the selected Windows installation or empty profile changed during handoff"
                );
                write_empty_activation_proof(&workspace, bundle.product_manifest)?;
                finish_program_installation(&bundle, scope, &extracted, &workspace)?;
                ensure!(
                    verify_active_program(&bundle, scope, &program_root)?,
                    "Windows bridge did not select the exact runtime"
                );
            }
            let runtime = program_root.join("runtime").join(bundle.version);
            ensure!(
                legacy::source(&local)?.is_none(),
                "legacy data appeared before the account was initialized"
            );
            approve_windows_empty_bridge_profile(&runtime)?;
        } else if !program_active {
            let status = start_installer(&extracted, scope, &[])?;
            ensure!(
                status == 0 && verify_active_program(&bundle, scope, &program_root)?,
                "the v4 installer did not complete"
            );
        }
        register_account(&bundle, &program_root)?;
        if scope == Scope::CurrentUser {
            verify_installed_core(&bundle)?;
            ensure!(
                legacy::detect(scope)? == old
                    && !old.running()
                    && legacy::source(&local)?.is_none(),
                "the empty v3 account changed before cleanup"
            );
            let record = EmptyAccountCleanup {
                confirmed: true,
                requester: windows_current_account_sid()?,
                scope,
                installation: old,
                cache_identity: cleanup::capture_cache_identity(&local)?,
                product_manifest: bundle.product_manifest.to_owned(),
                bridge_manifest: bundle.bridge_manifest.to_owned(),
            };
            assets::publish_bytes(
                &workspace.join("empty-account-cleanup.json"),
                &serde_json::to_vec(&record)?,
            )?;
            resume_empty_account_cleanup(&bundle, scope, &workspace, &program_root, &local)?;
        }
        return Ok(());
    };
    let requester = windows_current_account_sid()?;
    let (plan, number) = load_or_prepare_plan(
        &bundle, scope, &old, &source, &requester, &workspace, &extracted, data_root,
    )?;
    let journal = plan.journal(data_root);
    let agreed = workspace.join(format!("commit-{number}.json"));
    let committed = record_present(&journal.join("phase-7.json"))?;
    let recorded = read_optional::<CommitEvidence>(&agreed)?;
    if let Some(record) = &recorded {
        ensure!(record.plan == plan, "recorded bridge plan changed");
        check_challenge(&bundle, scope, &serde_json::to_vec(&record.challenge)?)?;
    }
    if program_active && committed && recorded.is_some() {
        register_account(&bundle, &program_root)?;
        verify_installed_core(&bundle)?;
        cleanup::prepare(&plan, number, &workspace)?;
        resume_account_cleanup(&bundle, scope, &workspace, &program_root, destination)?;
        return Ok(());
    }
    let mut instance = None;
    let mut program_lease = None;
    if program_active {
        ensure!(
            scope == Scope::AllUsers,
            "a different v4 installation is already active"
        );
        let runtime = program_root.join("runtime").join(bundle.version);
        program_lease = hold_windows_installation(&runtime.join(bundle.daemon))?;
        ensure!(
            program_lease.is_some(),
            "unable to hold the machine installation"
        );
        instance = Some(
            DaemonInstance::acquire(&IpcConfig::default())
                .context("close this account's Core before migrating")?,
        );
    } else {
        prepare_program_stage(&bundle, scope, &extracted, &program_root)?;
    }

    let migration = extracted.join("migration");
    let launcher = format!("migration/{}", bundle.bootstrap);
    let mut arguments = vec![
        OsString::from("migrate-v3"),
        "--source-root".into(),
        source.clone().into_os_string(),
        "--recovery-executable".into(),
        old.recovery.clone().into_os_string(),
        "--work-directory".into(),
        journal.clone().into_os_string(),
        "--destination".into(),
        destination.as_os_str().to_owned(),
        "--staged-payload".into(),
        migration.clone().into_os_string(),
        "--channel".into(),
        bundle.channel.into(),
        "--install-scope".into(),
        format!("windows-{}", scope.label()).into(),
    ];
    if plan.transfer_credentials {
        arguments.push("--transfer-credentials".into());
    }
    if plan.retain_discord {
        arguments.extend([
            "--discord-consent-digest".into(),
            bundle.discord_sha256.into(),
        ]);
    }
    let recovering = record_present(&journal.join("phase-5.json"))?
        || record_present(&journal.join("phase-6.json"))?
        || committed;
    ensure!(
        !recovering || recorded.is_some(),
        "native commit has no recorded evidence"
    );
    if !recovering {
        ensure!(
            !destination.try_exists()? && !core_installation_registration(&data)?.try_exists()?,
            "the v4 account was already initialized"
        );
        let challenge = run_bridge_tool(&extracted.join(&launcher), &migration, &arguments)?;
        let challenge = check_challenge(&bundle, scope, &challenge)?;
        if let Some(record) = &recorded {
            ensure!(
                record.challenge == challenge,
                "the recorded native data changed"
            );
        }
        ensure!(
            legacy::detect(scope)? == old
                && !old.running()
                && legacy::snapshot(&source)? == plan.source_sha256,
            "the selected v3 installation or account data changed during approval"
        );
        if recorded.is_none() {
            assets::publish_bytes(
                &agreed,
                &serde_json::to_vec(&CommitEvidence {
                    plan: plan.clone(),
                    challenge,
                })?,
            )?;
        }
    }
    let report = format!("health/{}.json", scope.label());
    let signature = format!("health/{}.sig", scope.label());
    arguments.extend([
        "--health-report".into(),
        extracted.join(&report).into_os_string(),
        "--health-signature".into(),
        extracted.join(&signature).into_os_string(),
    ]);
    run_bridge_tool(&extracted.join(&launcher), &migration, &arguments)?;
    ensure!(
        record_present(&journal.join("phase-7.json"))? && destination.is_dir(),
        "native migration did not commit"
    );
    drop(instance);
    if !program_active {
        finish_program_installation(&bundle, scope, &extracted, &journal)?;
    }
    ensure!(
        verify_active_program(&bundle, scope, &program_root)?,
        "Windows bridge did not select the exact runtime"
    );
    register_account(&bundle, &program_root)?;
    drop(program_lease);
    verify_installed_core(&bundle)?;
    cleanup::prepare(&plan, number, &workspace)?;
    resume_account_cleanup(&bundle, scope, &workspace, &program_root, destination)?;
    Ok(())
}

fn resume_account_cleanup(
    bundle: &Bundle,
    scope: Scope,
    workspace: &Path,
    program_root: &Path,
    destination: &Path,
) -> anyhow::Result<bool> {
    let requester = windows_current_account_sid()?;
    let mut pending = None;
    for number in 0..32 {
        if let Some(record) =
            read_optional::<cleanup::AccountCleanup>(&cleanup::record_path(workspace, number))?
        {
            ensure!(
                pending.replace(record).is_none(),
                "multiple v3 account cleanups are pending"
            );
        }
    }
    let Some(record) = pending else {
        return Ok(false);
    };
    let plan = &record.plan;
    let local = resolve_plain_storage_directory(&local_app_data_directory()?)?.0;
    ensure!(
        record.confirmed
            && plan.requester == requester
            && plan.scope == scope
            && plan.source == local.join("ALCOMD3")
            && plan.product_manifest == bundle.product_manifest
            && plan.bridge_manifest == bundle.bridge_manifest
            && read_optional::<Plan>(&workspace.join(format!("plan-{}.json", record.number)))?
                .as_ref()
                == Some(plan),
        "account cleanup does not match the verified migration"
    );
    let evidence =
        read_optional::<CommitEvidence>(&workspace.join(format!("commit-{}.json", record.number)))?
            .context("account cleanup has no committed migration evidence")?;
    ensure!(evidence.plan == *plan, "account cleanup commit changed");
    check_challenge(bundle, scope, &serde_json::to_vec(&evidence.challenge)?)?;
    ensure!(
        record_present(
            &plan
                .journal(
                    destination
                        .parent()
                        .context("product data parent is unavailable")?
                )
                .join("phase-7.json")
        )? && destination.is_dir()
            && verify_active_program(bundle, scope, program_root)?,
        "account cleanup requires the committed active v4 installation"
    );
    register_account(bundle, program_root)?;
    verify_installed_core(bundle)?;
    let complete = workspace.join(format!("cleanup-complete-{}.json", record.number));
    if let Some(previous) = read_optional::<cleanup::AccountCleanup>(&complete)? {
        ensure!(previous == record, "account cleanup receipt changed");
        return Ok(true);
    }
    if scope == Scope::CurrentUser {
        legacy::uninstall_current_user(&plan.installation)?;
    }
    cleanup::apply(&record)?;
    assets::publish_bytes(&complete, &serde_json::to_vec(&record)?)?;
    Ok(true)
}

fn resume_empty_account_cleanup(
    bundle: &Bundle,
    scope: Scope,
    workspace: &Path,
    program_root: &Path,
    local: &Path,
) -> anyhow::Result<bool> {
    let Some(record) =
        read_optional::<EmptyAccountCleanup>(&workspace.join("empty-account-cleanup.json"))?
    else {
        return Ok(false);
    };
    ensure!(
        record.confirmed
            && record.scope == Scope::CurrentUser
            && scope == record.scope
            && record.requester == windows_current_account_sid()?
            && record.product_manifest == bundle.product_manifest
            && record.bridge_manifest == bundle.bridge_manifest
            && legacy::source(local)?.is_none()
            && verify_active_program(bundle, scope, program_root)?,
        "empty v3 cleanup does not match the verified account and active installation"
    );
    register_account(bundle, program_root)?;
    verify_installed_core(bundle)?;
    let complete = workspace.join("empty-account-cleanup-complete.json");
    if let Some(previous) = read_optional::<EmptyAccountCleanup>(&complete)? {
        ensure!(previous == record, "empty v3 cleanup receipt changed");
        return Ok(true);
    }
    legacy::uninstall_current_user(&record.installation)?;
    cleanup::apply_cache(local, record.cache_identity.as_deref())?;
    assets::publish_bytes(&complete, &serde_json::to_vec(&record)?)?;
    Ok(true)
}

fn verify_installed_core(bundle: &Bundle) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let config = ClientConfig::for_installed_core().with_client_name("alcomd-v3-cleanup");
        let mut core = AlcomdClient::connect(config).await?;
        let status = core.system_status().await?;
        ensure!(
            status.product == alcomd_protocol::PRODUCT_FAMILY
                && status.daemon_version == bundle.version
                && status.state == "ready",
            "installed Core did not reopen as the committed v4 candidate"
        );
        Ok(())
    })
}

#[allow(clippy::too_many_arguments)]
fn load_or_prepare_plan(
    bundle: &Bundle,
    scope: Scope,
    old: &legacy::Installation,
    source: &Path,
    requester: &str,
    workspace: &Path,
    extracted: &Path,
    data_root: &Path,
) -> anyhow::Result<(Plan, u32)> {
    for number in 0..32 {
        let path = workspace.join(format!("plan-{number}.json"));
        if let Some(plan) = read_optional::<Plan>(&path)? {
            if record_present(&plan.journal(data_root).join("phase-8.json"))? {
                continue;
            }
            ensure!(
                plan.requester == requester
                    && plan.scope == scope
                    && plan.installation == *old
                    && plan.source == source
                    && plan.source_sha256 == legacy::snapshot(source)?
                    && plan.product_manifest == bundle.product_manifest
                    && plan.bridge_manifest == bundle.bridge_manifest,
                "the source or candidate changed since bridge preparation"
            );
            return Ok((plan, number));
        }
        let reader = format!("migration/{}", bundle.migration_reader);
        let output = run_bridge_tool(
            &extracted.join(reader),
            &extracted.join("migration"),
            &[
                "inventory".into(),
                "--source-root".into(),
                source.as_os_str().into(),
            ],
        )?;
        let inventory: serde_json::Value = serde_json::from_slice(&output)?;
        let _credentials = inventory["repositoryCredentials"]
            .as_u64()
            .context("missing credential inventory count")?;
        let plan = Plan {
            requester: requester.to_owned(),
            scope,
            source: source.to_owned(),
            source_sha256: legacy::snapshot(source)?,
            installation: old.clone(),
            product_manifest: bundle.product_manifest.to_owned(),
            bridge_manifest: bundle.bridge_manifest.to_owned(),
            journal_id: uuid::Uuid::new_v4(),
            transfer_credentials: true,
            retain_discord: true,
        };
        assets::publish_bytes(&path, &serde_json::to_vec(&plan)?)?;
        return Ok((plan, number));
    }
    anyhow::bail!("too many abandoned Windows bridge attempts")
}

fn read_optional<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    let file = match open_owned_installation_record(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
        Ok(file) => file,
    };
    let mut bytes = Vec::new();
    file.take(MAX_RECORD + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_RECORD, "oversized bridge record");
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn record_present(path: &Path) -> anyhow::Result<bool> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
        Ok(_) => {
            let _record = open_owned_installation_record(path)?;
            Ok(true)
        }
    }
}

fn check_challenge(
    bundle: &Bundle,
    scope: Scope,
    bytes: &[u8],
) -> anyhow::Result<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let digest = |key: &str| -> anyhow::Result<String> {
        let bytes: [u8; 32] = serde_json::from_value(value[key].clone())?;
        ensure!(bytes != [0; 32], "missing bridge health digest");
        Ok(assets::format_digest(&bytes))
    };
    ensure!(
        value["schema"] == 1
            && value["productVersion"] == bundle.version
            && value["installScope"] == format!("windows-{}", scope.label())
            && digest("payloadManifestSha256")? == bundle.bridge_manifest
            && value["records"]["projects"].as_u64().is_some(),
        "staged health challenge does not match this migration"
    );
    digest("exportManifestSha256")?;
    digest("nativeContentSha256")?;
    Ok(value)
}

fn verify_active_program(bundle: &Bundle, scope: Scope, root: &Path) -> anyhow::Result<bool> {
    let selector = root.join(WINDOWS_ACTIVE_RUNTIME_RECORD);
    match selector.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let file = match scope {
        Scope::CurrentUser => open_owned_installation_record(&selector)?,
        Scope::AllUsers => open_windows_machine_installation_record(&selector)?,
    };
    let mut bytes = Vec::new();
    file.take(82).read_to_end(&mut bytes)?;
    ensure!(
        bytes == format!("{}\n", bundle.version).as_bytes(),
        "the active Windows selector does not select this candidate"
    );
    bundle.verify_program(
        &root.join("runtime").join(bundle.version),
        scope == Scope::AllUsers,
    )?;
    Ok(true)
}

fn register_account(bundle: &Bundle, program_root: &Path) -> anyhow::Result<()> {
    let runtime = program_root.join("runtime").join(bundle.version);
    let _lease = hold_windows_installation(&runtime.join(bundle.daemon))?
        .context("unable to hold the selected Windows runtime for registration")?;
    run_bridge_tool(
        &runtime.join(bundle.bootstrap),
        &runtime,
        &[
            "register-installed-core".into(),
            "--source-sha".into(),
            bundle.source_commit.into(),
        ],
    )?;
    Ok(())
}

fn prepare_dir(path: &Path) -> anyhow::Result<()> {
    match path.symlink_metadata() {
        Ok(_) => {
            resolve_plain_storage_directory(path)?;
            return Ok(());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = path.parent().context("bridge directory has no parent")?;
    prepare_dir(parent)?;
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    resolve_plain_storage_directory(path)?;
    Ok(())
}

fn prepare_program_stage(
    bundle: &Bundle,
    scope: Scope,
    extracted: &Path,
    program_root: &Path,
) -> anyhow::Result<()> {
    let stage = program_root
        .parent()
        .context("missing Windows program parent")?
        .join(format!(
            ".{}-bridge-{}",
            bundle.install_directory, bundle.product_manifest
        ));
    if !stage.try_exists()? {
        let status = start_installer(
            extracted,
            scope,
            &[format!("/ALCOMDStageFresh={}", bundle.product_manifest).into()],
        )?;
        ensure!(
            status == 1,
            "private Windows bridge staging did not complete"
        );
    }
    bundle.verify_program(&stage, scope == Scope::AllUsers)
}

fn write_empty_activation_proof(workspace: &Path, product_manifest: &str) -> anyhow::Result<()> {
    let proof = workspace.join(WINDOWS_BRIDGE_EMPTY_PROFILE_PROOF);
    let expected = windows_empty_bridge_activation_proof(product_manifest)?;
    if record_present(&proof)? {
        let mut actual = Vec::new();
        open_owned_installation_record(&proof)?
            .take((expected.len() + 1) as u64)
            .read_to_end(&mut actual)?;
        ensure!(
            actual == expected.as_bytes(),
            "empty-profile approval changed"
        );
    } else {
        assets::publish_bytes(&proof, expected.as_bytes())?;
    }
    Ok(())
}

fn finish_program_installation(
    bundle: &Bundle,
    scope: Scope,
    extracted: &Path,
    journal: &Path,
) -> anyhow::Result<()> {
    let mut journal_argument = OsString::from("/ALCOMDBridgeJournal=");
    journal_argument.push(external_filesystem_path(journal).as_os_str());
    let status = start_installer(
        extracted,
        scope,
        &[
            format!("/ALCOMDFinishFresh={}", bundle.product_manifest).into(),
            journal_argument,
        ],
    )?;
    ensure!(status == 0, "Windows bridge activation did not complete");
    Ok(())
}

fn start_installer(root: &Path, scope: Scope, private: &[OsString]) -> anyhow::Result<i32> {
    let installer = root.join(PRODUCT_INSTALLER);
    let mut command = Command::new(external_filesystem_path(&installer).as_os_str());
    command.current_dir(external_filesystem_path(root)).args([
        "/SP-",
        "/SILENT",
        "/NOICONS",
        scope.switch(),
        "/NORESTART",
    ]);
    if !private.is_empty() && scope == Scope::AllUsers {
        command.arg("/ALCOMDScope=all-users");
    }
    command
        .args(private)
        .status()?
        .code()
        .context("Windows setup was interrupted")
}

fn run_bridge_tool(
    program: &Path,
    directory: &Path,
    arguments: &[OsString],
) -> anyhow::Result<Vec<u8>> {
    let output = Command::new(external_filesystem_path(program).as_os_str())
        .current_dir(external_filesystem_path(directory))
        .args(arguments)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    ensure!(
        output.status.success() && output.stdout.len() as u64 <= MAX_RECORD,
        "verified bridge subprocess did not complete"
    );
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_updater_arguments_do_not_accept_extra_or_unverified_install_scope()
    -> anyhow::Result<()> {
        let parse =
            |values: &[&str]| Scope::from_frozen_args(values.iter().copied().map(OsString::from));
        assert_eq!(
            parse(&["/SP-", "/SILENT", "/NOICONS", "/CURRENTUSER"])?,
            Scope::CurrentUser
        );
        assert_eq!(
            parse(&["/SP-", "/SILENT", "/NOICONS", "/ALLUSERS"])?,
            Scope::AllUsers
        );
        for values in [
            vec![],
            vec!["/SP-", "/SILENT", "/NOICONS"],
            vec!["/SP-", "/SILENT", "/NOICONS", "/ALLUSERS", "/DIR=C:\\Other"],
            vec!["/SP-", "/SILENT", "/NOICONS", "/CURRENTUSER", "/ALLUSERS"],
            vec!["/SP-", "/NOICONS", "/SILENT", "/CURRENTUSER"],
        ] {
            assert!(parse(&values).is_err());
        }
        Ok(())
    }

    #[test]
    fn health_challenge_is_bound_to_scope_and_candidate() -> anyhow::Result<()> {
        use serde_json::json;

        let bundle = Bundle {
            version: "4.0.0-alpha.0",
            channel: "beta",
            install_directory: "",
            source_commit: "",
            product_manifest: "",
            bridge_manifest: "3535353535353535353535353535353535353535353535353535353535353535",
            bootstrap: "",
            daemon: "",
            migration_reader: "",
            discord_sha256: "",
            files: &[],
            runtime: &[],
        };
        let mut challenge = json!({
            "schema": 1,
            "productVersion": bundle.version,
            "installScope": "windows-all-users",
            "payloadManifestSha256": ([0x35_u8; 32]),
            "exportManifestSha256": ([0x81_u8; 32]),
            "nativeContentSha256": ([0xa1_u8; 32]),
            "records": {"projects": 7}
        });
        let bytes = serde_json::to_vec(&challenge)?;
        assert_eq!(
            check_challenge(&bundle, Scope::AllUsers, &bytes)?,
            challenge
        );
        assert!(check_challenge(&bundle, Scope::CurrentUser, &bytes).is_err());
        for field in [
            "payloadManifestSha256",
            "exportManifestSha256",
            "nativeContentSha256",
        ] {
            let valid = std::mem::replace(&mut challenge[field], json!([0_u8; 32].to_vec()));
            assert!(
                check_challenge(&bundle, Scope::AllUsers, &serde_json::to_vec(&challenge)?)
                    .is_err()
            );
            challenge[field] = valid;
        }
        Ok(())
    }
}
