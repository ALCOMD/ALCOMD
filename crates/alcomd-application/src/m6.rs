use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{
    AccessContext, ExtensionLocalization, IdempotencyKey, OperationId, PlanId, PrincipalId,
    ResourceKey, ResourceLockCoordinator, Revision,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionInstallationTerms {
    pub title: String,
    pub text: String,
}
impl ExtensionInstallationTerms {
    pub fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && self.title.chars().count() <= 128
            && !self.title.chars().any(char::is_control)
            && !self.text.trim().is_empty()
            && self.text.len() <= 16_384
            && !self
                .text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionSourceKind {
    NotApplicable,
    LocalOwnerSelected,
    RemoteExtensionSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDesiredState {
    InstalledDisabled,
    Enabled,
    Uninstalling,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionQuarantineState {
    Clear,
    Quarantined,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionRuntimeState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDataDisposition {
    RetainData,
    DeleteData,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionDataChoice {
    Reuse,
    Fresh,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionRunMode {
    OnDemand,
    FollowCore,
    FollowGui,
    FollowCli,
    FollowMcp,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionBackend {
    pub mode: ExtensionRunMode,
    pub targets: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPageDeclaration {
    pub id: String,
    pub title: String,
    pub components: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionPresentation {
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localizations: BTreeMap<String, ExtensionLocalization>,
}

impl ExtensionPresentation {
    pub fn from_verified_manifest(
        display_name: &str,
        description: Option<&str>,
        localizations: &BTreeMap<String, ExtensionLocalization>,
    ) -> Self {
        Self {
            display_name: display_name.to_owned(),
            description: description.map(str::to_owned),
            localizations: if crate::vpm_localization::fits_serialized(localizations) {
                localizations.clone()
            } else {
                BTreeMap::new()
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPackageEvidence {
    pub author: String,
    pub repository_keys: BTreeMap<String, String>,
    pub template_digests: BTreeMap<String, [u8; 32]>,
    pub source_kind: ExtensionSourceKind,
    pub source_locator: String,
    pub source_identity: Vec<u8>,
    pub extension_id: String,
    pub version: String,
    pub presentation: ExtensionPresentation,
    pub api_major: u32,
    pub profile_version: u32,
    pub package_digest: [u8; 32],
    pub manifest_digest: [u8; 32],

    pub archive_digest: [u8; 32],
    pub backend: Option<ExtensionBackend>,
    pub pages: Vec<ExtensionPageDeclaration>,
    pub installation_terms: Option<ExtensionInstallationTerms>,
    pub remote_source: Option<crate::ExtensionRemoteSourceEvidence>,
    pub mcp_tools: Vec<crate::ToolDeclaration>,
    pub cli_commands: Vec<crate::ToolDeclaration>,
    pub resources: ExtensionResourcePreview,
}

pub const VRCHAT_RESOURCES_ID: &str = "com.vrclearn.alcomd-vrchat-resources";
pub const VRCHAT_RESOURCES_SOURCE: &str = "https://alcomd.github.io/alcomd-vrchat-resources/com.vrclearn.alcomd-vrchat-resources/index.json";

impl ExtensionPackageEvidence {
    /// The index selection and package bytes are verified separately by the source adapter.
    pub fn eligible_for_onboarding(&self) -> bool {
        self.extension_id == VRCHAT_RESOURCES_ID
            && self.source_kind == ExtensionSourceKind::RemoteExtensionSource
            && self.remote_source.as_ref().is_some_and(|source| {
                source.url == VRCHAT_RESOURCES_SOURCE && source.version == self.version
            })
            && !self
                .version
                .split('+')
                .next()
                .unwrap_or_default()
                .contains('-')
            && self.api_major == 1
            && self.installation_terms.is_none()
            && self.backend.is_none()
            && self.pages.is_empty()
            && self.cli_commands.is_empty()
            && self.mcp_tools.is_empty()
            && !(self.resources.repositories.is_empty() && self.resources.templates.is_empty())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionResourcePreview {
    pub repositories: Vec<String>,
    pub templates: Vec<String>,
}

#[derive(Default)]
pub struct ExtensionResources {
    pub repositories: Vec<(String, String)>,
    pub templates: Vec<(String, crate::ProjectTemplateDeclaration)>,
    pub archive_guard: Option<tokio::sync::OwnedMutexGuard<()>>,
}

pub struct ExtensionEnableEvidence {
    pub package_digest: [u8; 32],
    pub onboarding: bool,
    pub recover: bool,
    pub resources: ExtensionResources,
}

pub fn valid_extension_resource_key(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 64
        && bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn canonical_extension_repository_url(value: &str) -> Option<String> {
    if !value.starts_with("https://") || value.len() > 2048 || value.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then(|| url.into())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRecord {
    pub mode_override: Option<ExtensionRunMode>,
    pub extension_id: String,
    pub version: String,
    pub presentation: ExtensionPresentation,
    pub api_major: u32,
    pub package_digest: [u8; 32],
    pub desired_state: ExtensionDesiredState,
    pub quarantine_state: ExtensionQuarantineState,
    pub runtime_state: ExtensionRuntimeState,
    pub lifecycle_generation: Revision,
    pub revision: Revision,
    pub evidence: ExtensionPackageEvidence,
    pub data_directory_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionCursor {
    last_extension_id: String,
}

impl ExtensionCursor {
    pub fn new(last_extension_id: String) -> Result<Self, M6Error> {
        if !valid_extension_id(&last_extension_id) {
            return Err(M6Error::new(M6ErrorCode::InvalidInput));
        }
        Ok(Self { last_extension_id })
    }

    #[must_use]
    pub fn last_extension_id(&self) -> &str {
        &self.last_extension_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionPage {
    pub extensions: Vec<ExtensionRecord>,
    pub next_cursor: Option<ExtensionCursor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPlanRecord {
    pub plan_id: PlanId,
    pub owner: PrincipalId,
    pub action: String,
    pub state: String,
    pub evidence: ExtensionPackageEvidence,
    pub expected_revision: Option<Revision>,
    pub data_disposition: Option<ExtensionDataDisposition>,
    pub plan_fingerprint: [u8; 32],
    pub apply_operation_id: Option<OperationId>,
    pub enable: bool,
    pub data_choice: Option<ExtensionDataChoice>,
    pub onboarding: bool,
    pub data_directory_id: String,
    pub previous_package_digest: Option<[u8; 32]>,
    pub previous_evidence: Option<Box<ExtensionPackageEvidence>>,
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionInstallPlanDraft {
    pub evidence: ExtensionPackageEvidence,
    pub expected_revision: Option<Revision>,
    pub plan_fingerprint: [u8; 32],
    pub enable: bool,
    pub data_choice: Option<ExtensionDataChoice>,
    pub onboarding: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionUninstallPlanDraft {
    pub extension: ExtensionRecord,
    pub data_disposition: ExtensionDataDisposition,
    pub plan_fingerprint: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApplyOutcome {
    pub operation_id: OperationId,
    pub replayed: bool,
    pub schedule: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtensionJournalState {
    Intent,
    Completed,
}

impl ExtensionJournalState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Intent => "intent",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtensionJournalPhase {
    SourceVerified,
    ArchiveVerified,
    StagingComplete,
    PublishIntent,
    PackagePublished,
    Draining,
    BackendStopped,
    PackageBackupIntent,
    PackageMovedToBackup,
    DataDeleteIntent,
    DataDeleted,
    StateCommitIntent,
    StateCommitted,
    CleanupComplete,
}

impl ExtensionJournalPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SourceVerified => "source_verified",
            Self::ArchiveVerified => "archive_verified",
            Self::StagingComplete => "staging_complete",
            Self::PublishIntent => "publish_intent",
            Self::PackagePublished => "package_published",
            Self::Draining => "draining",
            Self::BackendStopped => "backend_stopped",
            Self::PackageBackupIntent => "package_backup_intent",
            Self::PackageMovedToBackup => "package_moved_to_backup",
            Self::DataDeleteIntent => "data_delete_intent",
            Self::DataDeleted => "data_deleted",
            Self::StateCommitIntent => "state_commit_intent",
            Self::StateCommitted => "state_committed",
            Self::CleanupComplete => "cleanup_complete",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionFilesystemJournalEntry {
    pub operation_id: OperationId,
    pub step: u64,
    pub plan_id: PlanId,
    pub extension_id: String,
    pub action: String,
    pub phase: ExtensionJournalPhase,
    pub state: ExtensionJournalState,
    pub evidence_json: String,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionInstance {
    pub extension_id: String,
    pub instance_id: String,
    pub lifecycle_generation: Revision,
    pub package_digest: [u8; 32],
    pub daemon_epoch: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionStartContext {
    pub instance: ExtensionInstance,
    pub executable: String,
    pub data_directory: String,
    pub mode: ExtensionRunMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionRuntimeTarget {
    pub owner: PrincipalId,
    pub extension_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionCrashDecision {
    pub target: ExtensionRuntimeTarget,
    pub restart_delay_ms: Option<u64>,
    pub quarantined: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtensionStopReason {
    Crashed,
    Disabled,
    DaemonShutdown,
    Uninstalling,
    Updating,
    Maintenance,
    Idle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum M6ErrorCode {
    InvalidInput,
    PermissionDenied,
    ManifestInvalid,
    PackageInvalid,
    PackageUntrusted,
    AlreadyInstalled,
    NotInstalled,
    ProjectNotFound,
    Busy,
    DataChoiceRequired,
    TimedOut,
    Cancelled,
    ApiUnsupported,
    SourceInvalid,
    SourceUnavailable,
    IntegrityMismatch,
    DownloadTooLarge,
    InstanceStale,
    ResourceLimit,
    Crashed,
    Quarantined,
    PlanStale,
    RecoveryRequired,
    RevisionConflict,
    IdempotencyConflict,
    StoreUnavailable,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct M6Error {
    code: M6ErrorCode,
    context: crate::TechnicalErrorContext,
    diagnostic_id: Option<String>,
}

impl M6Error {
    #[must_use]
    pub fn new(code: M6ErrorCode) -> Self {
        Self {
            code,
            context: crate::TechnicalErrorContext::default(),
            diagnostic_id: None,
        }
    }
    #[must_use]
    pub const fn code(&self) -> M6ErrorCode {
        self.code
    }
    #[must_use]
    pub fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.context = self.context.with_source(source);
        self
    }
    #[must_use]
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.context = self.context.with_path(path);
        self
    }
    #[must_use]
    pub fn path(&self) -> Option<&str> {
        self.context.path.as_deref()
    }
    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.context = self.context.with_reason(reason);
        self
    }
    #[must_use]
    pub fn with_diagnostic_id(mut self, id: String) -> Self {
        self.diagnostic_id = Some(id);
        self
    }
    #[must_use]
    pub fn diagnostic_id(&self) -> Option<&str> {
        self.diagnostic_id.as_deref()
    }
    fn ensure_diagnostic_id(mut self) -> (Self, String) {
        let id = self
            .diagnostic_id
            .clone()
            .unwrap_or_else(|| crate::OperationId::new().to_string());
        self.diagnostic_id = Some(id.clone());
        (self, id)
    }
}

impl std::fmt::Display for M6Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "request failed: {:?}", self.code)?;
        if let Some(path) = self.path() {
            write!(formatter, " at {path}")?;
        }
        Ok(())
    }
}
impl std::error::Error for M6Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context.source_error()
    }
}

pub trait M6PackageAdapter: Clone + Send + Sync + 'static {
    fn inspect_source(
        &self,
        url: String,
    ) -> impl Future<Output = Result<crate::ExtensionSourcePreview, M6Error>> + Send;
    fn prepare_source(
        &self,
        url: String,
        version: String,
        fingerprint: String,
    ) -> impl Future<Output = Result<crate::ExtensionPreparedSource, M6Error>> + Send;
    fn inspect(
        &self,
        source_kind: ExtensionSourceKind,
        path: String,
    ) -> impl Future<Output = Result<ExtensionPackageEvidence, M6Error>> + Send;

    fn verify_installed(
        &self,
        record: ExtensionRecord,
        live_locator: String,
    ) -> impl Future<Output = Result<Option<String>, M6Error>> + Send;
    fn verify_activation(
        &self,
        evidence: ExtensionPackageEvidence,
        live_locator: String,
    ) -> impl Future<Output = Result<ExtensionResources, M6Error>> + Send;
    fn data_directory(&self, directory_id: &str) -> Result<String, M6Error>;
    fn install(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> impl Future<Output = Result<String, M6Error>> + Send;

    fn uninstall(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;

    fn cleanup(
        &self,
        operation_id: OperationId,
        plan: ExtensionPlanRecord,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
}

impl ExtensionRecord {
    pub fn effective_mode(&self) -> Option<ExtensionRunMode> {
        self.evidence
            .backend
            .as_ref()
            .map(|backend| self.mode_override.unwrap_or(backend.mode))
    }
}

pub trait M6RuntimeAdapter: Clone + Send + Sync + 'static {
    fn daemon_epoch(&self) -> String;
    fn start(
        &self,
        context: ExtensionStartContext,
        commit: impl Future<Output = Result<(), M6Error>> + Send,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn stop(
        &self,
        extension_id: String,
        reason: ExtensionStopReason,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn running(&self, extension_id: &str)
    -> impl Future<Output = Option<ExtensionInstance>> + Send;
    fn poll(&self) -> impl Future<Output = Vec<(ExtensionInstance, ExtensionStopReason)>> + Send;
    fn follows(&self, mode: ExtensionRunMode) -> bool;
    fn shutdown(
        &self,
        installation_maintenance: bool,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
}
pub trait M6Store: crate::ProgressStore + Clone + Send + Sync + 'static {
    fn list_extensions(
        &self,
        owner: PrincipalId,
        cursor: Option<ExtensionCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<ExtensionPage, M6Error>> + Send;
    fn get_extension(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> impl Future<Output = Result<ExtensionRecord, M6Error>> + Send;
    fn live_package_locator(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> impl Future<Output = Result<String, M6Error>> + Send;

    fn get_evidence(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> impl Future<Output = Result<ExtensionPackageEvidence, M6Error>> + Send;
    fn follower_targets(
        &self,
    ) -> impl Future<Output = Result<Vec<ExtensionRuntimeTarget>, M6Error>> + Send;
    fn set_run_mode(
        &self,
        instance: ExtensionInstance,
        mode: ExtensionRunMode,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn direct_receipt(
        &self,
        owner: PrincipalId,
        request: DirectExtensionRequest,
    ) -> impl Future<Output = Result<Option<ExtensionApplyOutcome>, M6Error>> + Send;
    fn accept_direct(
        &self,
        owner: PrincipalId,
        request: DirectExtensionRequest,
        draft: ExtensionInstallPlanDraft,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionApplyOutcome, M6Error>> + Send;
    fn create_install_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionInstallPlanDraft,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionPlanRecord, M6Error>> + Send;
    fn create_uninstall_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionUninstallPlanDraft,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionPlanRecord, M6Error>> + Send;
    fn accept_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionApplyOutcome, M6Error>> + Send;
    fn installation_source(
        &self,
        owner: PrincipalId,
        expected: ExtensionRecord,
    ) -> impl Future<Output = Result<Option<crate::ExtensionInstallationSource>, M6Error>> + Send;
    fn get_plan(
        &self,
        plan_id: PlanId,
    ) -> impl Future<Output = Result<ExtensionPlanRecord, M6Error>> + Send;
    fn begin_apply(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionPlanRecord, M6Error>> + Send;
    fn append_filesystem_journal(
        &self,
        entry: ExtensionFilesystemJournalEntry,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn next_filesystem_journal_step(
        &self,
        operation_id: OperationId,
    ) -> impl Future<Output = Result<u64, M6Error>> + Send;
    fn filesystem_journal_has_phase(
        &self,
        operation_id: OperationId,
        phase: ExtensionJournalPhase,
    ) -> impl Future<Output = Result<bool, M6Error>> + Send;
    fn recover_operations(
        &self,
        now_ms: u64,
    ) -> impl Future<Output = Result<Vec<OperationId>, M6Error>> + Send;
    fn finish_install(
        &self,
        operation_id: OperationId,
        live_locator: String,
        resources: ExtensionResources,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn finish_uninstall(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn complete_operation(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn fail_operation(
        &self,
        operation_id: OperationId,
        code: M6ErrorCode,
        diagnostic_id: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;

    fn set_desired(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
        enable: Option<ExtensionEnableEvidence>,
    ) -> impl Future<Output = Result<ExtensionRecord, M6Error>> + Send;
    fn prepare_instance(
        &self,
        owner: PrincipalId,
        extension_id: String,
        daemon_epoch: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionInstance, M6Error>> + Send;
    fn mark_instance_running(
        &self,
        instance: ExtensionInstance,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn mark_instance_stopped(
        &self,
        extension_id: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), M6Error>> + Send;
    fn record_instance_crash(
        &self,
        instance: ExtensionInstance,
        reason: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<ExtensionCrashDecision, M6Error>> + Send;
    fn recover_instances(
        &self,
        daemon_epoch: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<Vec<ExtensionRuntimeTarget>, M6Error>> + Send;
}

#[derive(Serialize)]
pub enum DirectExtensionSource {
    Local(String),
    Remote {
        url: String,
        version: String,
        fingerprint: Option<String>,
    },
}

#[derive(Serialize)]
pub enum DirectExtensionAction {
    Install {
        enable: bool,
    },
    Update {
        extension_id: String,
        revision: Option<Revision>,
    },
}

#[derive(Clone)]
pub struct DirectExtensionRequest {
    pub update: bool,
    pub key: IdempotencyKey,
    pub fingerprint: [u8; 32],
}

pub enum ExtensionPackageSource {
    Local(String),
    Remote {
        url: String,
        version: String,
        fingerprint: String,
    },
}

#[derive(Default)]
pub struct ExtensionInstallOptions {
    pub enable: bool,
    pub onboarding: bool,
    pub data_choice: Option<ExtensionDataChoice>,
    pub update: Option<(String, Revision)>,
}
pub struct ExtensionEnableChange {
    pub expected: Revision,
    pub key: IdempotencyKey,
    pub enabled: bool,
    pub onboarding: bool,
    pub recover: bool,
}

fn fingerprint(value: &impl Serialize) -> Result<[u8; 32], M6Error> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(value)
        .map_err(|e| M6Error::new(M6ErrorCode::InvalidInput).with_source(e))?;
    Ok(Sha256::digest(bytes).into())
}

fn client(access: &AccessContext) -> Result<(), M6Error> {
    access
        .is_interactive_client()
        .then_some(())
        .ok_or_else(|| M6Error::new(M6ErrorCode::PermissionDenied))
}

type ScheduledRestarts = Arc<tokio::sync::Mutex<BTreeMap<String, (u64, PrincipalId)>>>;
pub struct M6Application<S: M6Store, P: M6PackageAdapter, R: M6RuntimeAdapter> {
    pub(crate) store: S,
    pub(crate) packages: P,
    pub(crate) runtime: R,
    locks: Arc<ResourceLockCoordinator>,
    retries: ScheduledRestarts,
}

impl<S: M6Store, P: M6PackageAdapter, R: M6RuntimeAdapter> Clone for M6Application<S, P, R> {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            packages: self.packages.clone(),
            runtime: self.runtime.clone(),
            locks: Arc::clone(&self.locks),
            retries: Arc::clone(&self.retries),
        }
    }
}

impl<S: M6Store, P: M6PackageAdapter, R: M6RuntimeAdapter> M6Application<S, P, R> {
    #[must_use]
    pub fn new(store: S, packages: P, runtime: R, locks: Arc<ResourceLockCoordinator>) -> Self {
        Self {
            store,
            packages,
            runtime,
            locks,
            retries: Arc::default(),
        }
    }

    pub async fn list(
        &self,
        access: &AccessContext,
        cursor: Option<ExtensionCursor>,
        limit: u32,
    ) -> Result<ExtensionPage, M6Error> {
        client(access)?;
        if !(1..=1000).contains(&limit) {
            return Err(M6Error::new(M6ErrorCode::InvalidInput));
        }
        self.store
            .list_extensions(access.principal().clone(), cursor, limit)
            .await
    }
    pub async fn get(
        &self,
        access: &AccessContext,
        id: String,
    ) -> Result<ExtensionRecord, M6Error> {
        client(access)?;
        self.store
            .get_extension(access.principal().clone(), id)
            .await
    }
    pub async fn inspect_source(
        &self,
        access: &AccessContext,
        url: String,
    ) -> Result<crate::ExtensionSourcePreview, M6Error> {
        client(access)?;
        self.packages.inspect_source(url).await
    }
    pub async fn check_update(
        &self,
        access: &AccessContext,
        id: String,
    ) -> Result<crate::ExtensionSourcePreview, M6Error> {
        let evidence = self.get(access, id.clone()).await?.evidence;
        let source = evidence
            .remote_source
            .ok_or_else(|| M6Error::new(M6ErrorCode::SourceInvalid))?;
        let index = self.inspect_source(access, source.url).await?;
        if index.extension_id != id {
            return Err(M6Error::new(M6ErrorCode::SourceInvalid));
        }
        Ok(index)
    }

    async fn check_onboarding(
        &self,
        access: &AccessContext,
        evidence: &ExtensionPackageEvidence,
    ) -> Result<(), M6Error> {
        if !access.is_local_owner() || !evidence.eligible_for_onboarding() {
            return Err(M6Error::new(M6ErrorCode::InvalidInput));
        }
        let source = self
            .inspect_source(access, VRCHAT_RESOURCES_SOURCE.to_owned())
            .await?;
        let selected = source.versions.iter().find(|item| {
            item.api_major == 1
                && !item
                    .version
                    .split('+')
                    .next()
                    .unwrap_or_default()
                    .contains('-')
        });
        if source.extension_id != VRCHAT_RESOURCES_ID
            || !selected.is_some_and(|v| v.version == evidence.version)
            || !evidence
                .remote_source
                .as_ref()
                .is_some_and(|v| v.source_fingerprint == source.source_fingerprint)
        {
            return Err(M6Error::new(M6ErrorCode::RevisionConflict));
        }
        Ok(())
    }

    pub async fn install_or_update(
        &self,
        access: &AccessContext,
        source: DirectExtensionSource,
        action: DirectExtensionAction,
        data_choice: Option<ExtensionDataChoice>,
        key: IdempotencyKey,
    ) -> Result<ExtensionApplyOutcome, M6Error> {
        client(access)?;
        let owner = access.principal().clone();
        let request = DirectExtensionRequest {
            update: matches!(action, DirectExtensionAction::Update { .. }),
            key,
            fingerprint: fingerprint(&(&source, &action, data_choice))?,
        };
        // A retry must work even after the package or the old installation has gone.
        if let Some(result) = self
            .store
            .direct_receipt(owner.clone(), request.clone())
            .await?
        {
            return Ok(result);
        }
        let prepare = async {
            let (enable, update) = match action {
                DirectExtensionAction::Install { enable } => (enable, None),
                DirectExtensionAction::Update {
                    extension_id,
                    revision,
                } => {
                    let expected = match revision {
                        Some(revision) => revision,
                        None => self.get(access, extension_id.clone()).await?.revision,
                    };
                    (false, Some((extension_id, expected)))
                }
            };
            let source = match source {
                DirectExtensionSource::Local(path) => ExtensionPackageSource::Local(path),
                DirectExtensionSource::Remote {
                    url,
                    version,
                    fingerprint,
                } => {
                    let fingerprint = match fingerprint {
                        Some(value) => value,
                        None => {
                            self.inspect_source(access, url.clone())
                                .await?
                                .source_fingerprint
                        }
                    };
                    ExtensionPackageSource::Remote {
                        url,
                        version,
                        fingerprint,
                    }
                }
            };
            self.prepare_package(
                access,
                source,
                ExtensionInstallOptions {
                    enable,
                    update,
                    data_choice,
                    onboarding: false,
                },
            )
            .await
        }
        .await;
        let draft = match prepare {
            Ok(draft) => draft,
            Err(error) => {
                return self
                    .store
                    .direct_receipt(owner, request)
                    .await?
                    .ok_or(error);
            }
        };
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Extension(
                draft.evidence.extension_id.clone(),
            )])
            .await;
        let result = self
            .store
            .accept_direct(owner, request, draft, m6_time_ms()?)
            .await?;
        if result.schedule {
            self.schedule(result.operation_id);
        }
        Ok(result)
    }

    pub async fn plan_package(
        &self,
        access: &AccessContext,
        source: ExtensionPackageSource,
        options: ExtensionInstallOptions,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        let draft = self.prepare_package(access, source, options).await?;
        self.store
            .create_install_plan(access.principal().clone(), draft, now_ms)
            .await
    }

    async fn prepare_package(
        &self,
        access: &AccessContext,
        source: ExtensionPackageSource,
        options: ExtensionInstallOptions,
    ) -> Result<ExtensionInstallPlanDraft, M6Error> {
        client(access)?;
        let evidence = match source {
            ExtensionPackageSource::Local(path) => {
                self.packages
                    .inspect(ExtensionSourceKind::LocalOwnerSelected, path)
                    .await?
            }
            ExtensionPackageSource::Remote {
                url,
                version,
                fingerprint,
            } => {
                self.packages
                    .prepare_source(url, version, fingerprint)
                    .await?
                    .evidence
            }
        };
        let (expected_revision, previous, enable) = if let Some((id, expected)) = options.update {
            if id != evidence.extension_id || options.onboarding {
                return Err(M6Error::new(M6ErrorCode::InvalidInput));
            }
            let old = self.get(access, id).await?;
            if old.revision != expected {
                return Err(M6Error::new(M6ErrorCode::RevisionConflict));
            }
            (
                Some(expected),
                Some(old.package_digest),
                old.desired_state == ExtensionDesiredState::Enabled,
            )
        } else {
            (None, None, options.enable)
        };
        if options.onboarding {
            self.check_onboarding(access, &evidence).await?;
        }
        let plan_fingerprint = fingerprint(&(
            access.principal(),
            &evidence,
            previous,
            expected_revision,
            enable,
            options.data_choice,
            options.onboarding,
        ))?;
        Ok(ExtensionInstallPlanDraft {
            evidence,
            expected_revision,
            enable,
            data_choice: options.data_choice,
            onboarding: options.onboarding,
            plan_fingerprint,
        })
    }

    pub async fn plan_uninstall(
        &self,
        access: &AccessContext,
        id: String,
        expected: Revision,
        data_disposition: ExtensionDataDisposition,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        let extension = self.get(access, id).await?;
        if extension.revision != expected {
            return Err(M6Error::new(M6ErrorCode::RevisionConflict));
        }
        let plan_fingerprint = fingerprint(&(
            access.principal(),
            &extension.extension_id,
            expected,
            extension.package_digest,
            data_disposition,
        ))?;
        self.store
            .create_uninstall_plan(
                access.principal().clone(),
                ExtensionUninstallPlanDraft {
                    extension,
                    data_disposition,
                    plan_fingerprint,
                },
                now_ms,
            )
            .await
    }

    pub async fn apply(
        &self,
        access: &AccessContext,
        plan_id: PlanId,
        key: IdempotencyKey,
        expected_action: &str,
        now: u64,
    ) -> Result<ExtensionApplyOutcome, M6Error> {
        client(access)?;
        let plan = self.store.get_plan(plan_id).await?;
        if plan.owner != *access.principal() {
            return Err(M6Error::new(M6ErrorCode::PermissionDenied));
        }
        if plan.action != expected_action {
            return Err(M6Error::new(M6ErrorCode::InvalidInput));
        }
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Extension(
                plan.evidence.extension_id.clone(),
            )])
            .await;
        let current = self.store.get_plan(plan_id).await?;
        if current.apply_operation_id.is_none() && plan.action != "uninstall" {
            if plan.onboarding {
                self.check_onboarding(access, &plan.evidence).await?;
            }
            if let Some(remote) = &plan.evidence.remote_source {
                let source = self.inspect_source(access, remote.url.clone()).await?;
                if source.source_fingerprint != remote.source_fingerprint
                    || source.extension_id != plan.evidence.extension_id
                {
                    return Err(M6Error::new(M6ErrorCode::PlanStale));
                }
            }
            let checked = self
                .packages
                .inspect(
                    plan.evidence.source_kind,
                    plan.evidence.source_locator.clone(),
                )
                .await?;
            if checked.archive_digest != plan.evidence.archive_digest
                || checked.package_digest != plan.evidence.package_digest
                || checked.source_identity != plan.evidence.source_identity
            {
                return Err(M6Error::new(M6ErrorCode::PlanStale));
            }
        }
        let elapsed = m6_time_ms()?.saturating_sub(now);
        let outcome = self
            .store
            .accept_plan(
                access.principal().clone(),
                plan_id,
                key,
                now.saturating_add(elapsed),
            )
            .await?;
        if outcome.schedule {
            self.schedule(outcome.operation_id)
        }
        Ok(outcome)
    }

    pub async fn set_enabled(
        &self,
        access: &AccessContext,
        id: String,
        change: ExtensionEnableChange,
        now: u64,
    ) -> Result<ExtensionRecord, M6Error> {
        client(access)?;
        let owner = access.principal().clone();
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Extension(id.clone())])
            .await;
        let evidence = if change.enabled {
            let record = self.get(access, id.clone()).await?;
            if change.onboarding {
                if change.recover {
                    return Err(M6Error::new(M6ErrorCode::InvalidInput));
                }
                self.check_onboarding(access, &record.evidence).await?;
            }
            let live = self
                .store
                .live_package_locator(owner.clone(), id.clone())
                .await?;
            let resources = self
                .packages
                .verify_activation(record.evidence, live)
                .await?;
            Some(ExtensionEnableEvidence {
                package_digest: record.package_digest,
                resources,
                onboarding: change.onboarding,
                recover: change.recover,
            })
        } else {
            None
        };
        let record = self
            .store
            .set_desired(
                owner.clone(),
                id.clone(),
                change.expected,
                change.key,
                now,
                evidence,
            )
            .await?;
        // set_desired can return a receipt from before a subsequent enable or
        // replacement. Only apply side effects to the installation it describes.
        let current = self.get(access, id.clone()).await?;
        if current.lifecycle_generation != record.lifecycle_generation
            || current.desired_state != record.desired_state
            || current.package_digest != record.package_digest
        {
            return Ok(current);
        }
        if !change.enabled {
            self.retries.lock().await.remove(&id);
            self.runtime
                .stop(id.clone(), ExtensionStopReason::Disabled)
                .await?;
            self.store
                .mark_instance_stopped(id.clone(), m6_time_ms()?)
                .await?;
        } else if record
            .effective_mode()
            .is_some_and(|mode| self.runtime.follows(mode))
        {
            let _ = self.start_locked(owner, record).await;
        }
        self.get(access, id).await
    }
    pub async fn ensure_started(
        &self,
        owner: PrincipalId,
        id: String,
    ) -> Result<ExtensionInstance, M6Error> {
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Extension(id.clone())])
            .await;
        let record = self.store.get_extension(owner.clone(), id).await?;
        self.start_locked(owner, record).await
    }
    async fn start_locked(
        &self,
        owner: PrincipalId,
        record: ExtensionRecord,
    ) -> Result<ExtensionInstance, M6Error> {
        if record.quarantine_state != ExtensionQuarantineState::Clear {
            return Err(M6Error::new(M6ErrorCode::Quarantined));
        }
        if record.desired_state != ExtensionDesiredState::Enabled {
            return Err(M6Error::new(M6ErrorCode::InstanceStale));
        }
        let id = record.extension_id.clone();
        if let Some(instance) = self.runtime.running(&id).await {
            return if instance.lifecycle_generation == record.lifecycle_generation
                && instance.package_digest == record.package_digest
            {
                Ok(instance)
            } else {
                Err(M6Error::new(M6ErrorCode::Busy))
            };
        }
        // A client may have disconnected between prepare_instance and the
        // activation commit. The per-extension lock and empty process slot
        // guarantee that an abandoned startup cannot still be serving calls.
        if record.runtime_state == ExtensionRuntimeState::Starting {
            self.store
                .mark_instance_stopped(id.clone(), m6_time_ms()?)
                .await?;
        }
        if self
            .retries
            .lock()
            .await
            .get(&id)
            .is_some_and(|(at, _)| *at > m6_time_ms().unwrap_or_default())
        {
            return Err(M6Error::new(M6ErrorCode::Busy));
        }
        let mode = record
            .effective_mode()
            .ok_or_else(|| M6Error::new(M6ErrorCode::InvalidInput))?;
        let live = self
            .store
            .live_package_locator(owner.clone(), id.clone())
            .await?;
        let instance = self
            .store
            .prepare_instance(owner, id, self.runtime.daemon_epoch(), m6_time_ms()?)
            .await?;
        let result = async {
            let data_directory = self.packages.data_directory(&record.data_directory_id)?;
            let executable = self
                .packages
                .verify_installed(record, live)
                .await?
                .ok_or_else(|| M6Error::new(M6ErrorCode::PackageInvalid))?;
            self.runtime
                .start(
                    ExtensionStartContext {
                        instance: instance.clone(),
                        executable,
                        data_directory,
                        mode,
                    },
                    async {
                        self.store
                            .mark_instance_running(instance.clone(), m6_time_ms()?)
                            .await
                    },
                )
                .await
        }
        .await;
        if let Err(cause) = result {
            self.crash(instance, "start_failed", m6_time_ms()?).await?;
            return Err(cause);
        }
        Ok(instance)
    }

    async fn crash(
        &self,
        instance: ExtensionInstance,
        reason: &str,
        now: u64,
    ) -> Result<(), M6Error> {
        let result = self
            .store
            .record_instance_crash(instance, reason.to_owned(), now)
            .await?;
        if let Some(delay) = result.restart_delay_ms {
            self.retries.lock().await.insert(
                result.target.extension_id.clone(),
                (now.saturating_add(delay), result.target.owner),
            );
        }
        Ok(())
    }
    pub async fn recover(&self, now: u64) -> Result<(), M6Error> {
        let targets = self
            .store
            .recover_instances(self.runtime.daemon_epoch(), now)
            .await?;
        for operation in self.store.recover_operations(now).await? {
            self.run(operation).await?;
        }
        for target in targets {
            self.start_follower(target.owner, target.extension_id).await;
        }
        Ok(())
    }
    pub async fn resume_runtime(&self, now: u64) -> Result<(), M6Error> {
        for target in self
            .store
            .recover_instances(self.runtime.daemon_epoch(), now)
            .await?
        {
            let _guard = self
                .locks
                .acquire(vec![ResourceKey::Extension(target.extension_id.clone())])
                .await;
            if self.runtime.running(&target.extension_id).await.is_none() {
                self.store
                    .mark_instance_stopped(target.extension_id.clone(), now)
                    .await?;
                self.resume_follower(target.owner, target.extension_id)
                    .await;
            }
        }
        Ok(())
    }
    pub async fn maintain_runtime(&self, now: u64) -> Result<(), M6Error> {
        let mut retired = std::collections::HashSet::new();
        for (instance, reason) in self.runtime.poll().await {
            let id = instance.extension_id.clone();
            let _guard = self
                .locks
                .acquire(vec![ResourceKey::Extension(id.clone())])
                .await;
            if self.runtime.running(&id).await.is_some() {
                continue;
            }
            if reason == ExtensionStopReason::Crashed {
                if let Err(e) = self.crash(instance, "backend_exit", now).await
                    && e.code() != M6ErrorCode::InstanceStale
                {
                    return Err(e);
                }
            } else {
                self.store.mark_instance_stopped(id.clone(), now).await?;
                if matches!(
                    reason,
                    ExtensionStopReason::Maintenance | ExtensionStopReason::Idle
                ) {
                    retired.insert(id);
                }
            }
        }
        // Demand can return while a previously dispatched shutdown drains.
        // Reconcile only those exits, preserving backoff for other extensions.
        if !retired.is_empty() {
            for target in self.store.follower_targets().await? {
                if retired.contains(&target.extension_id) {
                    self.start_follower(target.owner, target.extension_id).await;
                }
            }
        }
        let due = {
            let mut retries = self.retries.lock().await;
            let mut due = Vec::new();
            retries.retain(|id, (at, owner)| {
                if *at <= now {
                    due.push((owner.clone(), id.clone()));
                    false
                } else {
                    true
                }
            });
            due
        };
        for (owner, id) in due {
            self.start_follower(owner, id).await;
        }
        Ok(())
    }
    pub async fn shutdown_runtime(&self, maintenance: bool) -> Result<(), M6Error> {
        self.runtime.shutdown(maintenance).await
    }
    pub async fn clients_changed(&self) -> Result<(), M6Error> {
        for target in self.store.follower_targets().await? {
            if self.runtime.running(&target.extension_id).await.is_none() {
                self.start_follower(target.owner, target.extension_id).await;
            }
        }
        Ok(())
    }
    async fn start_follower(&self, owner: PrincipalId, id: String) {
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Extension(id.clone())])
            .await;
        self.resume_follower(owner, id).await;
    }
    pub async fn set_run_mode(
        &self,
        instance: ExtensionInstance,
        mode: ExtensionRunMode,
    ) -> Result<(), M6Error> {
        self.store.set_run_mode(instance, mode).await
    }
    fn schedule(&self, operation: OperationId) {
        let app = self.clone();
        tokio::spawn(async move {
            let _ = app.run(operation).await;
        });
    }
    async fn run(&self, operation: OperationId) -> Result<(), M6Error> {
        let plan = self.store.begin_apply(operation, m6_time_ms()?).await?;
        let id = plan.evidence.extension_id.clone();
        let _guard = crate::await_resource(
            &self.store,
            operation,
            self.locks.acquire(vec![ResourceKey::Extension(id.clone())]),
        )
        .await;
        if !self
            .store
            .filesystem_journal_has_phase(operation, ExtensionJournalPhase::StateCommitted)
            .await?
        {
            let result = self.commit_package(operation, &plan).await;
            if let Err(error) = result {
                let (error, diagnostic) = error.ensure_diagnostic_id();
                if error.code() == M6ErrorCode::RecoveryRequired {
                    return Err(error);
                }
                crate::with_operation_log_failure(
                    operation,
                    crate::operation_log_error(&error, error.path()),
                    self.store
                        .fail_operation(operation, error.code(), diagnostic, m6_time_ms()?),
                )
                .await?;
                if plan.action == "update" {
                    self.resume_follower(plan.owner, id).await
                }
                return Ok(());
            }
            m6_test_kill_gate("state_committed")?;
        }
        self.packages.cleanup(operation, plan.clone()).await?;
        self.store
            .complete_operation(operation, m6_time_ms()?)
            .await?;
        if plan.enable {
            self.resume_follower(plan.owner, id).await;
        }
        Ok(())
    }
    async fn resume_follower(&self, owner: PrincipalId, id: String) {
        if let Ok(record) = self.store.get_extension(owner.clone(), id).await
            && record
                .effective_mode()
                .is_some_and(|mode| self.runtime.follows(mode))
        {
            let _ = self.start_locked(owner, record).await;
        }
    }
    async fn commit_package(
        &self,
        op: OperationId,
        plan: &ExtensionPlanRecord,
    ) -> Result<(), M6Error> {
        let id = plan.evidence.extension_id.clone();
        if plan.action == "uninstall" {
            self.retries.lock().await.remove(&id);
            self.runtime
                .stop(id.clone(), ExtensionStopReason::Uninstalling)
                .await?;
            self.store.mark_instance_stopped(id, m6_time_ms()?).await?;
            self.packages.uninstall(op, plan.clone()).await?;
            return self.store.finish_uninstall(op, m6_time_ms()?).await;
        }
        let live = self.packages.install(op, plan.clone()).await?;
        if plan.action == "update" {
            self.retries.lock().await.remove(&id);
            self.runtime
                .stop(id.clone(), ExtensionStopReason::Updating)
                .await?;
            self.store.mark_instance_stopped(id, m6_time_ms()?).await?;
        }
        // Activation can retain the template archive guard through finish_install.
        // Drain existing handlers first so their template lookups can still finish.
        let resources = if plan.enable {
            self.packages
                .verify_activation(plan.evidence.clone(), live.clone())
                .await?
        } else {
            ExtensionResources::default()
        };
        self.store
            .finish_install(op, live, resources, m6_time_ms()?)
            .await
    }
}

fn m6_time_ms() -> Result<u64, M6Error> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| M6Error::new(M6ErrorCode::Internal))
        .and_then(|duration| {
            u64::try_from(duration.as_millis()).map_err(|_| M6Error::new(M6ErrorCode::Internal))
        })
}

fn valid_extension_id(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

#[cfg(feature = "test-kill-gates")]
fn m6_test_kill_gate(checkpoint: &str) -> Result<(), M6Error> {
    if std::env::var("ALCOMD_TEST_M6_KILL_GATE").as_deref() != Ok(checkpoint) {
        return Ok(());
    }
    let signal = std::env::var_os("ALCOMD_TEST_M6_KILL_SIGNAL")
        .ok_or_else(|| M6Error::new(M6ErrorCode::Internal))?;
    std::fs::write(signal, checkpoint).map_err(|_| M6Error::new(M6ErrorCode::RecoveryRequired))?;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

#[cfg(not(feature = "test-kill-gates"))]
fn m6_test_kill_gate(_checkpoint: &str) -> Result<(), M6Error> {
    Ok(())
}
