//! Application use cases and orchestration boundaries.
//!
//! Transport adapters call this layer rather than inventing business state in
//! the daemon, CLI, or other entry points.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub use alcomd_domain::{
    IdempotencyKey, OperationId, OperationState, Permission, PlanId, PrincipalId, ProjectId,
    RepositoryId, ResourceKey, Revision, UnityInstallationId, UnityLaunchId, UserPackageId,
};
use serde::{Deserialize, Serialize};

mod external_write;
pub mod product_update;
mod project_inventory;
pub use external_write::*;
pub use project_inventory::*;
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};

mod batch;
mod client_registry;
mod error_context;
mod events;
use batch::Batch;
pub use batch::{BatchKind, BatchOutcome, BatchStore};
mod m4;
mod m5;
mod m5_backup;
mod m6;
mod m7_candidate_bulk;
pub use m7_candidate_bulk::{
    CandidateBulkAction, CandidateBulkActions, CandidateBulkExclusion, CandidateBulkIntent,
};
mod m7_candidates;
mod m7_candidates_types;
mod m7_copy;
mod m7_delete;
mod m7_official;
mod m7_presentation;
mod m7_unity_migration;
mod m7_user_packages;
mod management_error;
mod project_vpm_initialization;
pub use client_registry::*;
mod desktop;
pub use desktop::*;
mod m8_runtime;
mod m8_tools;
mod m8_transport;
mod m8_transport_types;
mod m8_workflows;
mod operation_logs;
mod progress;
pub use progress::*;
mod task_progress;
pub use task_progress::*;
pub mod package_archive_limits;
mod project_authority;
mod project_create;
mod project_discovery;
mod project_refresh_all;
mod repository_list;
mod repository_refresh;
mod vpm_localization;

pub use error_context::*;
pub use events::*;
pub use m4::*;
pub use m5::*;
pub use m5_backup::*;
pub use m6::*;
pub use project_vpm_initialization::VpmInitializationAdapter;
mod m6_sources;
pub use m6_sources::*;
pub use m7_candidates::*;
pub use m7_candidates_types::*;
pub use m7_copy::*;
pub use m7_delete::*;
pub use m7_official::*;
pub use m7_presentation::*;
pub use m7_unity_migration::*;
pub use m7_user_packages::*;
pub use m8_runtime::*;
pub use m8_tools::*;
pub use m8_transport::*;
pub use m8_transport_types::*;
pub use m8_workflows::*;
pub use management_error::*;
pub use operation_logs::*;
pub use project_authority::*;
pub use project_create::*;
pub use project_discovery::*;
pub use project_refresh_all::*;
pub use repository_list::*;
pub use repository_refresh::*;
pub use vpm_localization::*;

/// Minimal truthful daemon status for the M1 read-only vertical slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SystemStatus {
    state: SystemState,
}

impl SystemStatus {
    /// Returns the state exposed by the running daemon.
    #[must_use]
    pub const fn state(self) -> SystemState {
        self.state
    }
}

/// States that exist in the M1 system-status use case.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemState {
    /// The daemon owns its endpoint and can serve M1 queries.
    Ready,
}

impl SystemState {
    /// Stable transport-neutral representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
        }
    }
}

/// Executes the M1 `system.status` query.
#[must_use]
pub const fn system_status() -> SystemStatus {
    SystemStatus {
        state: SystemState::Ready,
    }
}

/// Frozen marker-based M3 project type.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectType {
    Avatars,
    Worlds,
    VpmStarter,
    UpmAvatars,
    UpmWorlds,
    UpmStarter,
    LegacySdk2,
    LegacyWorlds,
    LegacyAvatars,
    Unknown,
}

/// State of one optional project manifest.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManifestState {
    Missing,
    Valid,
}

/// Raw dependency identity/value pair with no version semantics.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DependencyIdentity {
    pub package_id: String,
    pub value: String,
}

/// Bounded parse issue safe for public DTOs and state.db.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct ReadIssue {
    pub code: String,
    pub component: String,
    pub item: String,
    pub line: Option<u64>,
    pub column: Option<u64>,
}

/// Normalized project observation produced without modifying the project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectObservation {
    pub root_path: String,
    pub path_identity_key: Vec<u8>,
    pub project_type: ProjectType,
    pub unity_version: String,
    pub unity_revision: Option<String>,
    pub vpm_manifest: ManifestState,
    pub upm_manifest: ManifestState,
    pub direct_dependencies: Vec<DependencyIdentity>,
    pub locked_dependencies: Vec<DependencyIdentity>,
    pub issues: Vec<ReadIssue>,
}

/// The leaf name used by project lists and details.
pub fn project_display_name(root_path: &str) -> Option<&str> {
    root_path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
}

/// Durable registered project record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub project_id: ProjectId,
    pub observation: ProjectObservation,
    pub revision: Revision,
    /// Aggregate revision at the most recent committed project content change.
    pub content_revision: Revision,
    pub registered_at_ms: u64,
    /// Core-maintained user activity time, independent of observation and semantic revision.
    /// Historical records without reliable activity evidence remain unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified_at_ms: Option<u64>,
    /// User-controlled registry metadata.
    pub favorite: bool,
}

/// Local file or remote repository source.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepositorySource {
    Local { path: String },
    Remote { url: String },
}

/// Write-only credentials. Debug deliberately omits all user-supplied fields.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryCredentials {
    pub headers: std::collections::BTreeMap<String, String>,
}

impl std::fmt::Debug for RepositoryCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RepositoryCredentials([redacted])")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ResourceOrigin {
    #[default]
    UserAdded,
    Intrinsic {
        provider: ResourceProvider,
    },
}

impl ResourceOrigin {
    pub fn is_intrinsic(&self) -> bool {
        matches!(self, Self::Intrinsic { .. })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ResourceProvider {
    Core,
    Extension { extension_id: String },
}

pub fn can_remove_repository(access: &AccessContext, origin: &ResourceOrigin) -> bool {
    !origin.is_intrinsic() && access.require(Permission::RepositoriesManage).is_ok()
}

pub fn can_edit_repository_authentication(
    access: &AccessContext,
    origin: &ResourceOrigin,
    source: &RepositorySource,
) -> bool {
    !origin.is_intrinsic()
        && repository_supports_authentication(source)
        && require_repository_credentials(access).is_ok()
}

pub fn repository_supports_authentication(source: &RepositorySource) -> bool {
    matches!(source, RepositorySource::Remote { .. })
}

/// Conditional HTTP validators stored separately from semantic state.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryValidators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// Raw package/version display row; no SemVer meaning is implied.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryPackageVersion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<PackageDisplayMetadata>,
    pub package_id: String,
    pub version: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub yanked: bool,
    pub unity: Option<String>,
    /// Sanitized optional presentation links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<RepositoryPackageLinks>,
    /// Strict M4 resolver metadata; absent for legacy/raw snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolver: Option<ResolverPackageMetadata>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryPackageLinks {
    pub documentation: Option<String>,
    pub changelog: Option<String>,
}

/// Resolver-ready package metadata persisted only after a complete strict parse.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolverPackageMetadata {
    pub semantic_version: String,
    pub author_name: Option<String>,
    pub author_email: Option<String>,
    pub artifact_url: String,
    pub zip_sha256: Option<String>,
    pub unity_release: Option<String>,
    pub dependencies_json: String,
    pub manifest_fingerprint: Vec<u8>,
    pub legacy_metadata_present: bool,
    pub download_headers_present: bool,
}

/// Completely parsed repository observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryObservation {
    pub source: RepositorySource,
    pub source_identity_key: Vec<u8>,
    pub declared_id: Option<String>,
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localizations: BTreeMap<String, RepositoryLocalization>,
    pub declared_url: Option<String>,
    pub issues: Vec<ReadIssue>,
    pub packages: Vec<RepositoryPackageVersion>,
    pub validators: RepositoryValidators,
    pub refreshed_at_ms: u64,
}

/// Compare the observed source and contents independently of fetch time and validators.
pub fn same_repository_evidence(
    left: &RepositoryObservation,
    right: &RepositoryObservation,
) -> bool {
    left.source == right.source
        && left.source_identity_key == right.source_identity_key
        && left.declared_id == right.declared_id
        && left.name == right.name
        && left.description == right.description
        && left.localizations == right.localizations
        && left.declared_url == right.declared_url
        && left.issues == right.issues
        && left.packages == right.packages
}

/// Repository metadata returned by inspection and frozen in a refresh receipt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryMetadata {
    pub source: RepositorySource,
    pub declared_id: Option<String>,
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localizations: BTreeMap<String, RepositoryLocalization>,
    pub declared_url: Option<String>,
    pub issues: Vec<ReadIssue>,
    pub refreshed_at_ms: u64,
}

impl From<RepositoryObservation> for RepositoryMetadata {
    fn from(value: RepositoryObservation) -> Self {
        Self {
            source: value.source,
            declared_id: value.declared_id,
            name: value.name,
            description: value.description,
            localizations: value.localizations,
            declared_url: value.declared_url,
            issues: value.issues,
            refreshed_at_ms: value.refreshed_at_ms,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryRefreshReceipt {
    pub repository_id: RepositoryId,
    pub origin: ResourceOrigin,
    pub observation: RepositoryMetadata,
    pub display_name: Option<String>,
    pub revision: Revision,
    pub credentials_configured: bool,
}

impl From<RepositoryRecord> for RepositoryRefreshReceipt {
    fn from(record: RepositoryRecord) -> Self {
        Self {
            repository_id: record.repository_id,
            origin: record.origin,
            observation: record.observation.into(),
            display_name: record.display_name,
            revision: record.revision,
            credentials_configured: record.credentials_configured,
        }
    }
}

/// Result of a conditional repository read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RepositoryReadOutcome {
    Fresh(Box<RepositoryObservation>),
    NotModified(RepositoryValidators),
}

/// Durable registered repository record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryRecord {
    pub repository_id: RepositoryId,
    pub origin: ResourceOrigin,
    pub observation: RepositoryObservation,
    pub display_name: Option<String>,
    pub revision: Revision,
    pub registered_at_ms: u64,
    pub credentials_configured: bool,
    pub resolver_indexed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RegistryCursor<I> {
    pub registered_at_ms: u64,
    pub id: I,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageCursor {
    pub package_id: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectPage {
    pub projects: Vec<ProjectRecord>,
    pub next_cursor: Option<RegistryCursor<ProjectId>>,
    /// Read-time filesystem projection; never persisted with registered projects.
    #[serde(skip)]
    pub directory_states: HashMap<ProjectId, ProjectDirectoryState>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectDirectoryState {
    Available,
    Missing,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDirectoryView {
    pub project: ProjectRecord,
    pub directory_state: ProjectDirectoryState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectListView {
    pub search: Option<String>,
    pub sort: ProjectListSort,
    pub descending: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectListSort {
    Name,
    Type,
    Unity,
    Added,
    Modified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectViewPage {
    pub page: ProjectPage,
    pub sequence: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryPage {
    pub order_fingerprint: String,
    pub repositories: Vec<RepositoryRecord>,
    pub next_cursor: Option<RepositoryCursor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryCursor {
    pub registered_at_ms: u64,
    pub id: RepositoryId,
    pub order_fingerprint: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryMove {
    pub id: RepositoryId,
    pub before: Option<RepositoryId>,
    pub expected_order_fingerprint: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepositoryMoveResult {
    pub changed: bool,
    pub replayed: bool,
}

pub fn repository_order_fingerprint(ids: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    use sha2::{Digest, Sha256};

    let mut digest = Sha256::new();
    digest.update(b"alcomd-repository-order-v1\0");
    for id in ids {
        digest.update(id.as_ref().as_bytes());
        digest.update(b"\0");
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackagePage {
    pub packages: Vec<RepositoryPackageVersion>,
    pub next_cursor: Option<PackageCursor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SyncWrite<T> {
    pub value: T,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnregisterResult<I> {
    pub id: I,
    pub revision: Revision,
    pub replayed: bool,
}

/// Stable M3 failure code; messages and technical sources stay adapter-private.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum M3ErrorCode {
    OperationCancelled,
    PathEncodingUnsupported,
    ProjectNotFound,
    ProjectNotRegistered,
    ProjectAlreadyRegistered,
    ProjectInaccessible,
    ProjectVersionMissing,
    ProjectVersionInvalid,
    ProjectManifestInvalid,
    UnityProjectRunning,
    UnityLaunchStateUncertain,
    RepositoryNotFound,
    RepositoryNotRegistered,
    RepositoryAlreadyRegistered,
    RepositorySourceInvalid,
    RepositoryInaccessible,
    RepositoryUnavailable,
    RepositoryDocumentInvalid,
    RepositoryDocumentTooLarge,
    RepositoryCredentialsUnsupported,
    InvalidInput,
    RevisionConflict,
    IdempotencyConflict,
    PermissionDenied,
    StoreUnavailable,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct M3Error {
    code: M3ErrorCode,
    context: Option<TechnicalErrorContext>,
}

impl M3Error {
    #[must_use]
    pub const fn new(code: M3ErrorCode) -> Self {
        Self {
            code,
            context: None,
        }
    }

    #[must_use]
    pub const fn code(&self) -> M3ErrorCode {
        self.code
    }
}

impl fmt::Display for M3Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "M3 request failed: {:?}", self.code)
    }
}

impl M3Error {
    pub fn with_source(mut self, error: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.context = Some(self.context.take().unwrap_or_default().with_source(error));
        self
    }
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.context = Some(self.context.take().unwrap_or_default().with_path(path));
        self
    }
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.context = Some(self.context.take().unwrap_or_default().with_reason(reason));
        self
    }
    pub fn technical_path(&self) -> Option<&str> {
        self.context.as_ref().and_then(|c| c.path.as_deref())
    }
}
impl std::error::Error for M3Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context
            .as_ref()
            .and_then(TechnicalErrorContext::source_error)
    }
}

/// External read adapter. Implementations perform bounded I/O but never mutate sources.
pub trait M3ReadAdapter: Clone + Send + Sync + 'static {
    fn normalize_remote_repository_url(&self, url: &str) -> Result<String, M3Error>;

    fn project_directory_state(
        &self,
        path: String,
    ) -> impl Future<Output = ProjectDirectoryState> + Send;

    fn inspect_project(
        &self,
        path: String,
    ) -> impl Future<Output = Result<ProjectObservation, M3Error>> + Send;

    fn inspect_repository(
        &self,
        source: RepositorySource,
        validators: Option<RepositoryValidators>,
    ) -> impl Future<Output = Result<RepositoryReadOutcome, M3Error>> + Send;

    fn inspect_repository_authenticated(
        &self,
        source: RepositorySource,
        validators: Option<RepositoryValidators>,
        credentials: Option<RepositoryCredentials>,
    ) -> impl Future<Output = Result<RepositoryReadOutcome, M3Error>> + Send {
        async move {
            if credentials.is_some() {
                return Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported));
            }
            self.inspect_repository(source, validators).await
        }
    }

    fn save_repository_credentials(
        &self,
        _reference: String,
        _credentials: RepositoryCredentials,
    ) -> impl Future<Output = Result<(), M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }

    fn load_repository_credentials(
        &self,
        _reference: String,
    ) -> impl Future<Output = Result<RepositoryCredentials, M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }

    fn delete_repository_credentials(
        &self,
        _reference: String,
    ) -> impl Future<Output = Result<(), M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }
}

/// An accepted source is bound to the caller's locator even if inspection resolves an alias.
pub struct RepositoryRegistration {
    pub preview_id: Option<OperationId>,
    pub requested_source: RepositorySource,
    pub observation: RepositoryObservation,
}

impl From<RepositoryObservation> for RepositoryRegistration {
    fn from(observation: RepositoryObservation) -> Self {
        Self {
            preview_id: None,
            requested_source: observation.source.clone(),
            observation,
        }
    }
}

/// Inputs needed to replay an accepted native write without I/O on its repository or keyring.
pub enum RepositoryWriteRequest {
    RegisterPreview {
        preview_id: OperationId,
    },
    Register {
        source: RepositorySource,
        authenticated: bool,
    },
    SetCredentials {
        id: RepositoryId,
        expected: Revision,
        authenticated: bool,
    },
}

/// M3 persistence port implemented only by the authoritative state store.
pub trait M3RegistryStore: BatchStore {
    fn replay_repository_write(
        &self,
        caller: PrincipalId,
        request: RepositoryWriteRequest,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<SyncWrite<RepositoryRecord>>, M3Error>> + Send;

    fn queue_repository_credential_cleanup(
        &self,
        _reference: String,
    ) -> impl Future<Output = Result<(), M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }

    fn finish_repository_credential_cleanup(
        &self,
        _reference: String,
    ) -> impl Future<Output = Result<(), M3Error>> + Send {
        async { Ok(()) }
    }

    fn pending_repository_credential_cleanup(
        &self,
    ) -> impl Future<Output = Result<Vec<String>, M3Error>> + Send {
        async { Ok(Vec::new()) }
    }
    fn repository_credential_reference(
        &self,
        _owner: PrincipalId,
        _id: RepositoryId,
    ) -> impl Future<Output = Result<Option<String>, M3Error>> + Send {
        async { Ok(None) }
    }

    fn register_repository_authenticated(
        &self,
        _owner: PrincipalId,
        _registration: impl Into<RepositoryRegistration> + Send,
        _reference: String,
        _key: IdempotencyKey,
        _now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRecord>, M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }

    fn set_repository_credential_reference(
        &self,
        _owner: PrincipalId,
        _id: RepositoryId,
        _expected: Revision,
        _reference: Option<String>,
        _key: IdempotencyKey,
        _now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRecord>, M3Error>> + Send {
        async { Err(M3Error::new(M3ErrorCode::RepositoryCredentialsUnsupported)) }
    }
    fn register_project(
        &self,
        owner: PrincipalId,
        observation: ProjectObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<ProjectRecord>, M3Error>> + Send;
    fn replay_project_registration(
        &self,
        caller: PrincipalId,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<SyncWrite<ProjectRecord>>, M3Error>> + Send;
    fn register_project_receipt(
        &self,
        caller: PrincipalId,
        observation: ProjectObservation,
        fingerprint: String,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<ProjectRecord>, M3Error>> + Send;
    fn get_project(
        &self,
        owner: PrincipalId,
        id: ProjectId,
    ) -> impl Future<Output = Result<ProjectRecord, M3Error>> + Send;
    fn list_projects(
        &self,
        owner: PrincipalId,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
    ) -> impl Future<Output = Result<ProjectPage, M3Error>> + Send;
    fn list_project_view(
        &self,
        access: AccessContext,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
        view: ProjectListView,
        expected_sequence: Option<u64>,
    ) -> impl Future<Output = Result<ProjectViewPage, M3Error>> + Send;
    fn replay_project_vpm_initialization(
        &self,
        _caller: PrincipalId,
        _id: ProjectId,
        _expected: Revision,
        _key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<SyncWrite<ProjectRecord>>, M3Error>> + Send {
        std::future::ready(Err(M3Error::new(M3ErrorCode::StoreUnavailable)))
    }
    fn commit_project_vpm_initialization(
        &self,
        _caller: PrincipalId,
        _id: ProjectId,
        _expected: Revision,
        _observation: ProjectObservation,
        _key: IdempotencyKey,
        _now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<ProjectRecord>, M3Error>> + Send {
        std::future::ready(Err(M3Error::new(M3ErrorCode::StoreUnavailable)))
    }
    fn set_project_favorite(
        &self,
        owner: PrincipalId,
        id: ProjectId,
        favorite: bool,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<ProjectRecord>, M3Error>> + Send;
    fn unregister_project(
        &self,
        owner: PrincipalId,
        id: ProjectId,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<UnregisterResult<ProjectId>, M3Error>> + Send;
    fn register_repository(
        &self,
        owner: PrincipalId,
        registration: impl Into<RepositoryRegistration> + Send,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRecord>, M3Error>> + Send;
    fn get_repository(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
    ) -> impl Future<Output = Result<RepositoryRecord, M3Error>> + Send;
    fn set_repository_display_name(
        &self,
        owner: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        display_name: Option<String>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRecord>, M3Error>> + Send;
    fn move_repository(
        &self,
        caller: PrincipalId,
        movement: RepositoryMove,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<RepositoryMoveResult, M3Error>> + Send;
    fn list_repositories(
        &self,
        caller: PrincipalId,
        cursor: Option<RepositoryCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<RepositoryPage, M3Error>> + Send;
    fn list_repository_packages(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        cursor: Option<PackageCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<PackagePage, M3Error>> + Send;
    fn replay_repository_refresh(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<SyncWrite<RepositoryRefreshReceipt>>, M3Error>> + Send;
    fn refresh_repository(
        &self,
        owner: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        observation: RepositoryObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRefreshReceipt>, M3Error>> + Send;
    fn update_repository_validators(
        &self,
        owner: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        validators: RepositoryValidators,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<SyncWrite<RepositoryRefreshReceipt>, M3Error>> + Send;
    fn unregister_repository(
        &self,
        owner: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<UnregisterResult<RepositoryId>, M3Error>> + Send;
}

/// Versioned, typed, non-sensitive canonical fingerprint for `state.check`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateCheckFingerprintV1;

impl StateCheckFingerprintV1 {
    /// Returns the exact permanent M2 fingerprint representation.
    #[must_use]
    pub const fn canonical_json(self) -> &'static str {
        r#"{"version":1}"#
    }
}

/// Versioned, typed, non-sensitive canonical fingerprint for `operations.cancel`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancelOperationFingerprintV1 {
    operation_id: OperationId,
    expected_revision: Revision,
}

impl CancelOperationFingerprintV1 {
    /// Creates the typed fingerprint DTO after public input validation.
    #[must_use]
    pub const fn new(operation_id: OperationId, expected_revision: Revision) -> Self {
        Self {
            operation_id,
            expected_revision,
        }
    }

    /// Serializes fields in the frozen order without a randomized process hash.
    #[must_use]
    pub fn canonical_json(&self) -> String {
        format!(
            r#"{{"expectedRevision":{},"operationId":"{}","version":1}}"#,
            self.expected_revision.get(),
            self.operation_id
        )
    }
}

/// Safe classification returned by one read-only database check phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckClassification {
    /// The check reported no issue.
    Ok,
    /// One or more issues were found within the bounded result scan.
    IssuesDetected,
    /// The bounded scan stopped before consuming all issue rows.
    IssuesTruncated,
}

/// Safe public result of the M2 state integrity check.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateCheckResult {
    /// `PRAGMA integrity_check` classification.
    pub integrity: CheckClassification,
    /// `PRAGMA foreign_key_check` classification.
    pub foreign_keys: CheckClassification,
}

/// Transport-neutral persisted Operation record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationRecord {
    /// Stable identifier.
    pub operation_id: OperationId,
    /// Stable kind; M2 only creates `state.check`.
    pub kind: String,
    /// Current lifecycle state.
    pub state: OperationState,
    /// Current positive revision.
    pub revision: Revision,
    /// Owning Principal.
    pub owner: PrincipalId,
    /// Whether cooperative cancellation was requested.
    pub cancel_requested: bool,
    /// Creation time in Unix epoch milliseconds.
    pub created_at_ms: u64,
    /// Last public update time in Unix epoch milliseconds.
    pub updated_at_ms: u64,
    /// Optional start time.
    pub started_at_ms: Option<u64>,
    /// Optional completion time.
    pub completed_at_ms: Option<u64>,
    /// Safe method-specific result JSON.
    pub result_json: Option<String>,
    /// Stable public error code.
    pub error_code: Option<String>,
    /// Safe diagnostic correlation identifier.
    pub diagnostic_id: Option<String>,
    /// Latest durable filesystem phase for package, backup and project workflows.
    pub progress_phase: Option<FilesystemPhase>,
    /// Domain-specific journal phase for extension and migration workers.
    pub worker_phase: Option<String>,
    /// Sequence independent of the optimistic write revision.
    pub progress_revision: u64,
    /// Latest committed measurement, independent of recovery evidence.
    pub measurement: Option<Measurement>,
}

/// Opaque Operation pagination cursor used inside the application layer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationCursor {
    /// Creation time of the previous page's final record.
    pub created_at_ms: u64,
    /// Identifier of the previous page's final record.
    pub operation_id: OperationId,
}

/// One page of visible Operations.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationPage {
    /// Total visible non-terminal Operations, independently of this page.
    pub active_count: u64,
    /// Records in stable descending tuple order.
    pub operations: Vec<OperationRecord>,
    /// Final record cursor, absent for an empty page.
    pub next_cursor: Option<OperationCursor>,
}

/// Transport-neutral persisted Event record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EventRecord {
    /// Positive global sequence.
    pub sequence: u64,
    /// Stable Event UUID string.
    pub event_id: String,
    /// Stable event kind.
    pub kind: String,
    /// Aggregate kind.
    pub aggregate_kind: String,
    /// Aggregate identifier.
    pub aggregate_id: String,
    /// Post-commit aggregate revision.
    pub aggregate_revision: Revision,
    /// Event time in Unix epoch milliseconds.
    pub occurred_at_ms: u64,
    /// Safe Event payload JSON.
    pub payload_json: String,
}

/// One page of visible Events.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EventPage {
    /// Records in ascending global sequence order.
    pub events: Vec<EventRecord>,
    /// Last returned sequence, or the input cursor for an empty page.
    pub next_sequence: u64,
}

/// Result of atomically creating or replaying `state.check`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreateOperationOutcome {
    /// Stable Operation identifier.
    pub operation_id: OperationId,
    /// Whether an existing idempotent result was replayed.
    pub replayed: bool,
    /// Whether a worker must be scheduled for this request.
    pub schedule: bool,
}

/// Store failure category safe for application decisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreErrorKind {
    /// Current invocation authority has been revoked.
    PermissionDenied,
    /// The store cannot currently complete the request.
    Unavailable,
    /// The Operation does not exist or is not visible.
    OperationNotFound,
    /// The expected revision is stale.
    RevisionConflict,
    /// The idempotency key conflicts with a different request fingerprint.
    IdempotencyConflict,
    /// The current state cannot accept cancellation.
    OperationNotCancellable,
    /// Persisted state violates the frozen contract.
    CorruptState,
}

/// Safe persistence-port error without SQLite text or local paths.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoreError {
    kind: StoreErrorKind,
    context: Option<TechnicalErrorContext>,
}

impl StoreError {
    /// Creates a safe store error category.
    #[must_use]
    pub const fn new(kind: StoreErrorKind) -> Self {
        Self {
            kind,
            context: None,
        }
    }

    /// Returns the stable application-visible category.
    #[must_use]
    pub const fn kind(&self) -> StoreErrorKind {
        self.kind
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "state store request failed ({:?})", self.kind)
    }
}

impl StoreError {
    pub fn with_source(mut self, error: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.context = Some(self.context.take().unwrap_or_default().with_source(error));
        self
    }
}
impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context
            .as_ref()
            .and_then(TechnicalErrorContext::source_error)
    }
}

/// Narrow asynchronous persistence port required by the M2 vertical slice.
pub trait StateStore: ProgressStore + Clone + Send + Sync + 'static {
    /// Whether any Principal owns a durable nonterminal Operation.
    fn has_unfinished_operations(&self) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Subscribes to actual committed event watermarks.
    fn event_commits(&self) -> tokio::sync::watch::Receiver<EventCommitWatermark>;

    /// Creates or replays the sole M2 Operation kind atomically.
    fn create_state_check(
        &self,
        owner: PrincipalId,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
    ) -> impl Future<Output = Result<CreateOperationOutcome, StoreError>> + Send;

    /// Loads one owned Operation.
    fn get_operation(
        &self,
        owner: PrincipalId,
        operation_id: OperationId,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Loads an owned Operation and its item counters from one read transaction.
    fn get_operation_with_items(
        &self,
        owner: PrincipalId,
        operation_id: OperationId,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Lists owned Operations with a strict descending tuple cursor.
    fn list_operations(
        &self,
        owner: PrincipalId,
        cursor: Option<OperationCursor>,
        limit: u32,
        active_only: bool,
    ) -> impl Future<Output = Result<OperationPage, StoreError>> + Send;

    /// Persists an idempotent cooperative cancellation request.
    fn cancel_operation(
        &self,
        owner: PrincipalId,
        operation_id: OperationId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        updated_at_ms: u64,
    ) -> impl Future<Output = Result<(OperationRecord, bool), StoreError>> + Send;

    /// Lists visible durable Events after an exclusive sequence cursor.
    fn list_events(
        &self,
        owner: PrincipalId,
        after_sequence: u64,
        limit: u32,
    ) -> impl Future<Output = Result<EventPage, StoreError>> + Send;

    /// Starts or resumes one queued/recovering state check.
    fn begin_state_check(
        &self,
        operation_id: OperationId,
        updated_at_ms: u64,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Runs only the bounded integrity-check phase.
    fn check_integrity(
        &self,
    ) -> impl Future<Output = Result<CheckClassification, StoreError>> + Send;

    /// Runs only the bounded foreign-key-check phase.
    fn check_foreign_keys(
        &self,
    ) -> impl Future<Output = Result<CheckClassification, StoreError>> + Send;

    /// Reloads cancellation state between check phases.
    fn cancellation_requested(
        &self,
        operation_id: OperationId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Completes an Operation and commits its terminal Event atomically.
    fn finish_state_check(
        &self,
        operation_id: OperationId,
        result: StateCheckResult,
        completed_at_ms: u64,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Completes an Operation cooperatively as cancelled.
    fn finish_cancelled(
        &self,
        operation_id: OperationId,
        completed_at_ms: u64,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Completes an Operation with a stable safe error and diagnostic ID.
    fn finish_failed(
        &self,
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
    ) -> impl Future<Output = Result<OperationRecord, StoreError>> + Send;

    /// Applies frozen restart transitions and returns work that must be scheduled.
    fn recover(
        &self,
        recovered_at_ms: u64,
    ) -> impl Future<Output = Result<Vec<OperationId>, StoreError>> + Send;
}

/// Principal and granted permissions supplied independently of RPC client metadata.
#[derive(Clone, Debug)]
pub struct AccessContext {
    principal: PrincipalId,
    actor: String,
    permissions: HashSet<Permission>,
    mcp_identity: bool,
}

/// Account data requested by a manual import. Select permissions before opening the source.
#[derive(Clone, Copy)]
pub enum ImportScope {
    Projects,
    Resources,
    Preferences,
    Templates,
}

impl ImportScope {
    pub fn authorize(self, access: &AccessContext, apply: bool) -> Result<(), ApplicationError> {
        use Permission::*;
        let (read, write): (&[Permission], &[Permission]) = match self {
            Self::Projects => (&[ProjectsRead, UnityRead], &[ProjectsManage, UnityManage]),
            Self::Resources => (
                &[RepositoriesRead, PackagesRead],
                &[RepositoriesManage, PackagesManage],
            ),
            Self::Preferences => (&[SettingsRead], &[SettingsManage]),
            Self::Templates => (&[ProjectsRead], &[ProjectsManage, OperationsRead]),
        };
        for permission in read.iter().chain(if apply { write } else { &[] }) {
            access.require(*permission)?;
        }
        Ok(())
    }
}

impl AccessContext {
    /// Creates an explicit access context.
    #[must_use]
    pub fn new(principal: PrincipalId, permissions: impl IntoIterator<Item = Permission>) -> Self {
        Self {
            principal,
            actor: "Core".to_owned(),
            permissions: permissions.into_iter().collect(),
            mcp_identity: false,
        }
    }

    /// Creates the M2 built-in official-client context.
    #[must_use]
    pub fn local_owner() -> Self {
        Self::interactive_client(PrincipalId::local_owner())
    }

    /// Shared business identity for the local MCP adapter.
    #[must_use]
    pub fn local_mcp() -> Self {
        Self::interactive_client(PrincipalId::local_mcp())
            .with_mcp_identity()
            .with_actor("MCP".into())
    }

    /// Business permissions shared by the GUI, CLI and authenticated MCP clients.
    pub(crate) fn interactive_client(principal: PrincipalId) -> Self {
        Self::new(
            principal,
            [
                Permission::McpConnectionsRead,
                Permission::McpRequestsRead,
                Permission::McpSubscriptionStreamsRead,
                Permission::StateCheck,
                Permission::OperationsRead,
                Permission::OperationsCancel,
                Permission::EventsRead,
                Permission::SettingsRead,
                Permission::SettingsManage,
                Permission::ProjectsRead,
                Permission::ProjectsManage,
                Permission::RepositoriesRead,
                Permission::RepositoriesManage,
                Permission::PackagesRead,
                Permission::PackagesManage,
                Permission::UnityRead,
                Permission::UnityManage,
                Permission::UnityLaunch,
                Permission::UnityHubOpen,
                Permission::ProjectsCreate,
                Permission::ProjectsDelete,
                Permission::ProjectsUnityMigrate,
                Permission::BackupsRead,
                Permission::BackupsManage,
            ],
        )
    }

    pub(crate) fn with_mcp_identity(mut self) -> Self {
        self.mcp_identity = true;
        self
    }
    pub fn is_mcp_client(&self) -> bool {
        self.mcp_identity
    }

    /// True only for the platform-authenticated local owner channel.
    #[must_use]
    pub fn is_local_owner(&self) -> bool {
        !self.is_mcp_client() && self.principal == PrincipalId::local_owner()
    }

    pub(crate) fn is_interactive_client(&self) -> bool {
        self.is_mcp_client() || self.is_local_owner()
    }

    /// Returns the authenticated transport-neutral Principal.
    #[must_use]
    pub fn principal(&self) -> &PrincipalId {
        &self.principal
    }

    /// Binds the invoking entry point as metadata, independently of permissions.
    #[must_use]
    pub fn with_actor(mut self, actor: String) -> Self {
        self.actor = actor;
        self
    }

    #[must_use]
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Revalidates one application permission at the use-case boundary.
    pub fn require(&self, permission: Permission) -> Result<(), ApplicationError> {
        self.permissions
            .contains(&permission)
            .then_some(())
            .ok_or(ApplicationError::PermissionDenied)
    }
}

/// Stable application error categories mapped to public RPC errors by adapters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ApplicationError {
    /// Permission or owner visibility was denied.
    PermissionDenied,
    /// Input was outside a frozen bound.
    InvalidInput,
    /// The persistence adapter returned a safe error category.
    Store(StoreError),
}

impl From<StoreError> for ApplicationError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for ApplicationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => f.write_str("permission denied"),
            Self::InvalidInput => f.write_str("invalid input"),
            Self::Store(_) => f.write_str("persistence request failed"),
        }
    }
}
impl std::error::Error for ApplicationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            _ => None,
        }
    }
}

/// Minimal deterministic in-process async exclusive lock coordinator.
#[derive(Default)]
pub struct ResourceLockCoordinator {
    entries: Mutex<HashMap<ResourceKey, Weak<Mutex<()>>>>,
    project_recoveries: Arc<AtomicUsize>,
    project_recovery_notify: Arc<Notify>,
}

impl ResourceLockCoordinator {
    /// Reserves startup project recovery before its asynchronous task can be scheduled.
    /// Ordinary Apply operations use their existing per-target resource locks instead.
    #[must_use = "retain the guard until startup project recovery finishes"]
    pub fn project_recovery_guard(&self) -> ProjectRecoveryGuard {
        self.project_recoveries.fetch_add(1, Ordering::AcqRel);
        ProjectRecoveryGuard {
            pending: Arc::clone(&self.project_recoveries),
            notify: Arc::clone(&self.project_recovery_notify),
        }
    }

    #[must_use]
    pub fn project_recovery_pending(&self) -> bool {
        self.project_recoveries.load(Ordering::Acquire) != 0
    }

    #[must_use]
    pub fn project_recovery_notify(&self) -> Arc<Notify> {
        Arc::clone(&self.project_recovery_notify)
    }

    /// Acquires unique keys in canonical byte order and returns lifetime-bound guards.
    pub async fn acquire(&self, mut keys: Vec<ResourceKey>) -> ResourceLockGuards {
        keys.sort_by_key(ResourceKey::canonical_bytes);
        keys.dedup();
        let locks = {
            let mut entries = self.entries.lock().await;
            keys.into_iter()
                .map(|key| {
                    entries
                        .get(&key)
                        .and_then(Weak::upgrade)
                        .unwrap_or_else(|| {
                            let lock = Arc::new(Mutex::new(()));
                            entries.insert(key, Arc::downgrade(&lock));
                            lock
                        })
                })
                .collect::<Vec<_>>()
        };
        let mut guards = Vec::with_capacity(locks.len());
        for lock in locks {
            guards.push(lock.lock_owned().await);
        }
        ResourceLockGuards { guards }
    }
}

/// Startup-only barrier for default-directory registration; it neither blocks ready nor persists.
#[must_use = "retain the guard until the scheduled startup recovery finishes"]
pub struct ProjectRecoveryGuard {
    pending: Arc<AtomicUsize>,
    notify: Arc<Notify>,
}

impl Drop for ProjectRecoveryGuard {
    fn drop(&mut self) {
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.notify.notify_one();
        }
    }
}

/// RAII owner for all acquired M2 resource locks.
pub struct ResourceLockGuards {
    guards: Vec<OwnedMutexGuard<()>>,
}

/// Minimal M2 application service shared by every transport adapter.
pub struct Application<S: StateStore> {
    store: S,
    locks: Arc<ResourceLockCoordinator>,
}

impl<S: StateStore> Clone for Application<S> {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            locks: Arc::clone(&self.locks),
        }
    }
}

impl<S: StateStore> Application<S> {
    /// Core lifecycle query across all Principals, independent of client visibility.
    pub async fn has_unfinished_operations(&self) -> Result<bool, ApplicationError> {
        self.store
            .has_unfinished_operations()
            .await
            .map_err(Into::into)
    }

    /// Creates the M2 use-case service over one persistence port.
    #[must_use]
    pub fn new(store: S) -> Self {
        Self {
            store,
            locks: Arc::new(ResourceLockCoordinator::default()),
        }
    }

    /// Applies recovery transitions and schedules durable pending work before ready.
    pub async fn recover(&self) -> Result<(), ApplicationError> {
        let operation_ids = self.store.recover(unix_time_ms()?).await?;
        for operation_id in operation_ids {
            self.schedule(operation_id);
        }
        Ok(())
    }

    /// Starts or replays the sole M2 Operation kind.
    pub async fn state_check(
        &self,
        access: &AccessContext,
        idempotency_key: IdempotencyKey,
    ) -> Result<CreateOperationOutcome, ApplicationError> {
        access.require(Permission::StateCheck)?;
        let _guard = self.locks.acquire(vec![ResourceKey::StateStore]).await;
        let outcome = self
            .store
            .create_state_check(access.principal().clone(), idempotency_key, unix_time_ms()?)
            .await?;
        if outcome.schedule {
            self.schedule(outcome.operation_id);
        }
        Ok(outcome)
    }

    /// Returns one Operation visible to the caller.
    pub async fn get_operation(
        &self,
        access: &AccessContext,
        operation_id: OperationId,
        include_progress_items: bool,
    ) -> Result<OperationRecord, ApplicationError> {
        access.require(Permission::OperationsRead)?;
        let owner = access.principal().clone();
        if include_progress_items {
            self.store
                .get_operation_with_items(owner, operation_id)
                .await
        } else {
            self.store.get_operation(owner, operation_id).await
        }
        .map_err(Into::into)
    }

    /// Lists visible Operations with the frozen M2 cursor semantics.
    pub async fn list_operations(
        &self,
        access: &AccessContext,
        cursor: Option<OperationCursor>,
        limit: u32,
        active_only: bool,
    ) -> Result<OperationPage, ApplicationError> {
        access.require(Permission::OperationsRead)?;
        validate_limit(limit)?;
        if cursor
            .as_ref()
            .is_some_and(|cursor| cursor.created_at_ms > i64::MAX as u64)
        {
            return Err(ApplicationError::InvalidInput);
        }
        self.store
            .list_operations(access.principal().clone(), cursor, limit, active_only)
            .await
            .map_err(Into::into)
    }

    /// Requests idempotent cooperative cancellation with optimistic concurrency.
    pub async fn cancel_operation(
        &self,
        access: &AccessContext,
        operation_id: OperationId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
    ) -> Result<(OperationRecord, bool), ApplicationError> {
        access.require(Permission::OperationsCancel)?;
        let _guard = self
            .locks
            .acquire(vec![ResourceKey::Operation(operation_id)])
            .await;
        self.store
            .cancel_operation(
                access.principal().clone(),
                operation_id,
                expected_revision,
                idempotency_key,
                unix_time_ms()?,
            )
            .await
            .map_err(Into::into)
    }

    /// Lists durable visible Events after an exclusive sequence cursor.
    pub async fn list_events(
        &self,
        access: &AccessContext,
        after_sequence: u64,
        limit: u32,
    ) -> Result<EventPage, ApplicationError> {
        access.require(Permission::EventsRead)?;
        validate_limit(limit)?;
        if after_sequence > i64::MAX as u64 {
            return Err(ApplicationError::InvalidInput);
        }
        self.store
            .list_events(access.principal().clone(), after_sequence, limit)
            .await
            .map_err(Into::into)
    }

    fn schedule(&self, operation_id: OperationId) {
        let application = self.clone();
        tokio::spawn(async move {
            let _ = application.run_state_check(operation_id).await;
        });
    }

    async fn run_state_check(&self, operation_id: OperationId) -> Result<(), ApplicationError> {
        let _guard = await_resource(
            &self.store,
            operation_id,
            self.locks.acquire(vec![ResourceKey::StateStore]),
        )
        .await;
        if self.store.cancellation_requested(operation_id).await? {
            let _ = self
                .store
                .finish_cancelled(operation_id, unix_time_ms()?)
                .await?;
            return Ok(());
        }
        let _ = self
            .store
            .begin_state_check(operation_id, unix_time_ms()?)
            .await?;
        let checks = Work::new(0, 100);
        checks.report(0, Some(2));
        checks
            .flush(&self.store, operation_id, WorkUnit::Steps)
            .await;
        let integrity = match self.store.check_integrity().await {
            Ok(value) => value,
            Err(error) => return self.persist_worker_failure(operation_id, error).await,
        };
        checks.advance(1);
        checks
            .flush(&self.store, operation_id, WorkUnit::Steps)
            .await;
        if self.store.cancellation_requested(operation_id).await? {
            let _ = self
                .store
                .finish_cancelled(operation_id, unix_time_ms()?)
                .await?;
            return Ok(());
        }
        let foreign_keys = match self.store.check_foreign_keys().await {
            Ok(value) => value,
            Err(error) => return self.persist_worker_failure(operation_id, error).await,
        };
        checks.advance(1);
        checks
            .flush(&self.store, operation_id, WorkUnit::Steps)
            .await;
        if self.store.cancellation_requested(operation_id).await? {
            let _ = self
                .store
                .finish_cancelled(operation_id, unix_time_ms()?)
                .await?;
            return Ok(());
        }
        self.store
            .finish_state_check(
                operation_id,
                StateCheckResult {
                    integrity,
                    foreign_keys,
                },
                unix_time_ms()?,
            )
            .await?;
        Ok(())
    }

    async fn persist_worker_failure(
        &self,
        operation_id: OperationId,
        error: StoreError,
    ) -> Result<(), ApplicationError> {
        let error_code = match error.kind() {
            StoreErrorKind::Unavailable => "store_unavailable",
            _ => "internal_error",
        };
        let diagnostic_id = OperationId::new().to_string();
        let _ = self
            .store
            .finish_failed(
                operation_id,
                error_code.to_owned(),
                diagnostic_id,
                unix_time_ms()?,
            )
            .await?;
        Ok(())
    }
}

/// M3 project/repository read and registry use cases.
#[derive(Clone)]
pub struct M3Application<S: M3RegistryStore, R: M3ReadAdapter> {
    store: S,
    reader: R,
    locks: Arc<ResourceLockCoordinator>,
    vpm_initialization: Arc<Mutex<()>>,
    project_refresh: Arc<Mutex<()>>,
    repository_import: Arc<Mutex<()>>,
    repository_previews: Arc<Mutex<VecDeque<RepositoryPreview>>>,
}

const REPOSITORY_PREVIEW_TTL: Duration = Duration::from_secs(60);
const REPOSITORY_PREVIEW_LIMIT: usize = 8;

#[derive(Clone)]
struct RepositoryPreview {
    id: OperationId,
    source: RepositorySource,
    credential_binding: Option<String>,
    owner: PrincipalId,
    expires_at: Instant,
    observation: RepositoryObservation,
    credentials: Option<RepositoryCredentials>,
}

impl RepositoryPreview {
    fn is_available(
        &self,
        access: &AccessContext,
        id: OperationId,
        binding: &Option<String>,
    ) -> bool {
        self.id == id
            && &self.owner == access.principal()
            && &self.credential_binding == binding
            && self.expires_at > Instant::now()
    }
}

impl<S: M3RegistryStore, R: M3ReadAdapter> M3Application<S, R> {
    #[must_use]
    pub fn new(store: S, reader: R) -> Self {
        Self::with_locks(store, reader, Arc::new(ResourceLockCoordinator::default()))
    }

    #[must_use]
    pub fn with_locks(store: S, reader: R, locks: Arc<ResourceLockCoordinator>) -> Self {
        Self {
            store,
            reader,
            locks,
            vpm_initialization: Arc::new(Mutex::new(())),
            project_refresh: Arc::new(Mutex::new(())),
            repository_import: Arc::new(Mutex::new(())),
            repository_previews: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub async fn list_projects(
        &self,
        access: &AccessContext,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
    ) -> Result<ProjectPage, M3Error> {
        require_m3(access, Permission::ProjectsRead)?;
        validate_m3_limit(limit)?;
        let mut page = self
            .store
            .list_projects(access.principal().clone(), cursor, limit)
            .await?;
        self.observe_project_directories(&mut page).await;
        Ok(page)
    }

    pub async fn list_project_view(
        &self,
        access: &AccessContext,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
        view: ProjectListView,
        expected_sequence: Option<u64>,
    ) -> Result<ProjectViewPage, M3Error> {
        require_m3(access, Permission::ProjectsRead)?;
        validate_m3_limit(limit)?;
        if cursor.is_some() != expected_sequence.is_some()
            || expected_sequence.is_some_and(|value| value > i64::MAX as u64)
            || view.search.as_ref().is_some_and(|search| {
                search.chars().count() > 256 || search.chars().any(char::is_control)
            })
        {
            return Err(M3Error::new(M3ErrorCode::InvalidInput));
        }
        let mut view_page = self
            .store
            .list_project_view(access.clone(), cursor, limit, view, expected_sequence)
            .await?;
        self.observe_project_directories(&mut view_page.page).await;
        Ok(view_page)
    }

    async fn observe_project_directories(&self, page: &mut ProjectPage) {
        for project in &page.projects {
            let state = self
                .reader
                .project_directory_state(project.observation.root_path.clone())
                .await;
            page.directory_states.insert(project.project_id, state);
        }
    }

    pub async fn get_project(
        &self,
        access: &AccessContext,
        id: ProjectId,
    ) -> Result<ProjectDirectoryView, M3Error> {
        require_m3(access, Permission::ProjectsRead)?;
        let project = self
            .store
            .get_project(access.principal().clone(), id)
            .await?;
        Ok(self.project_directory_view(project).await)
    }

    /// Enriches a record returned by an authorized owner-scoped lookup or write.
    pub async fn project_directory_view(&self, project: ProjectRecord) -> ProjectDirectoryView {
        let directory_state = self
            .reader
            .project_directory_state(project.observation.root_path.clone())
            .await;
        ProjectDirectoryView {
            project,
            directory_state,
        }
    }

    pub async fn replay_project_registration(
        &self,
        access: &AccessContext,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> Result<Option<SyncWrite<ProjectRecord>>, M3Error> {
        require_m3(access, Permission::ProjectsManage)?;
        self.store
            .replay_project_registration(access.principal().clone(), fingerprint, key)
            .await
    }

    pub async fn register_project(
        &self,
        access: &AccessContext,
        path: String,
        expected_identity: Vec<u8>,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        require_m3(access, Permission::ProjectsManage)?;
        let observation = log_execution_step(
            "projects.register",
            "inspect_project",
            Some(log_path("project", path.clone())),
            self.reader.inspect_project(path),
            |error| error.technical_path().map(str::to_owned),
        )
        .await?;
        if observation.path_identity_key != expected_identity {
            return Err(M3Error::new(M3ErrorCode::PermissionDenied));
        }
        let target = log_path("project", observation.root_path.clone());
        log_transaction_step(
            "projects.register",
            "registered",
            Some(target),
            self.store.register_project_receipt(
                access.principal().clone(),
                observation,
                fingerprint,
                key,
                m3_time_ms()?,
            ),
        )
        .await
    }

    pub async fn set_project_favorite(
        &self,
        access: &AccessContext,
        id: ProjectId,
        favorite: bool,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        require_m3(access, Permission::ProjectsManage)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Project(id)]).await;
        let result = self
            .store
            .set_project_favorite(
                access.principal().clone(),
                id,
                favorite,
                expected,
                key,
                m3_time_ms()?,
            )
            .await?;
        Ok(result)
    }

    pub async fn unregister_project(
        &self,
        access: &AccessContext,
        id: ProjectId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<UnregisterResult<ProjectId>, M3Error> {
        require_m3(access, Permission::ProjectsManage)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Project(id)]).await;
        let result = self
            .store
            .unregister_project(access.principal().clone(), id, expected, key, m3_time_ms()?)
            .await?;
        Ok(result)
    }

    pub async fn inspect_repository(
        &self,
        access: &AccessContext,
        source: RepositorySource,
        credentials: Option<RepositoryCredentials>,
    ) -> Result<(RepositoryObservation, Option<OperationId>), M3Error> {
        require_m3(access, Permission::RepositoriesRead)?;
        if credentials.is_some() {
            require_repository_credentials(access)?;
        }
        let mut observation = self
            .read_repository_preview(source.clone(), credentials.clone())
            .await?;
        if access.require(Permission::RepositoriesManage).is_err() {
            flush_log_steps().await;
            return Ok((observation, None));
        }
        let id = OperationId::new();
        let packages = std::mem::take(&mut observation.packages);
        let now = Instant::now();
        let mut previews = self.repository_previews.lock().await;
        previews.retain(|p| p.expires_at > now);
        if previews.len() >= REPOSITORY_PREVIEW_LIMIT {
            previews.pop_front();
        }
        previews.push_back(RepositoryPreview {
            id,
            source,
            owner: access.principal().clone(),
            credential_binding: workflow_authentication().map(|a| a.binding()),
            expires_at: now + REPOSITORY_PREVIEW_TTL,
            observation: RepositoryObservation {
                packages,
                ..observation.clone()
            },
            credentials,
        });
        drop(previews);
        log_external_fact(
            "repositories.register",
            "planned",
            LogOutcome::Succeeded,
            Some(LogTarget {
                kind: "repository".to_owned(),
                id: None,
                name: observation.name.clone(),
                path: None,
            }),
            Some(plan_log_details(&serde_json::json!({
                "previewId": id,
                "repositoryId": observation.declared_id,
                "name": observation.name,
            }))),
        )
        .await;
        Ok((observation, Some(id)))
    }

    async fn read_repository_preview(
        &self,
        source: RepositorySource,
        credentials: Option<RepositoryCredentials>,
    ) -> Result<RepositoryObservation, M3Error> {
        match self
            .reader
            .inspect_repository_authenticated(source, None, credentials)
            .await?
        {
            RepositoryReadOutcome::Fresh(observation) => Ok(*observation),
            RepositoryReadOutcome::NotModified(_) => {
                Err(M3Error::new(M3ErrorCode::RepositoryUnavailable))
            }
        }
    }

    async fn persist_authenticated_repository(
        &self,
        access: &AccessContext,
        registration: RepositoryRegistration,
        credentials: RepositoryCredentials,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let now = m3_time_ms()?;
        let reference = self.stage_repository_credentials(credentials).await?;
        let result = self
            .store
            .register_repository_authenticated(
                access.principal().clone(),
                registration,
                reference.clone(),
                key,
                now,
            )
            .await;
        if unused_credential_reference(&result) {
            self.discard_credential_reference(reference).await;
        }
        result
    }

    pub async fn set_repository_display_name(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        display_name: Option<String>,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        if display_name
            .as_ref()
            .is_some_and(|name| name.chars().count() > 128 || name.chars().any(char::is_control))
        {
            return Err(M3Error::new(M3ErrorCode::InvalidInput));
        }
        let display_name = display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let _guard = self.locks.acquire(vec![ResourceKey::Repository(id)]).await;
        self.store
            .set_repository_display_name(
                access.principal().clone(),
                id,
                expected,
                display_name,
                key,
                m3_time_ms()?,
            )
            .await
    }

    pub async fn set_repository_credentials(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        credentials: Option<RepositoryCredentials>,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        self.set_reviewed_repository_credentials(access, id, expected, credentials, key, None)
            .await
    }

    async fn set_reviewed_repository_credentials(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        credentials: Option<RepositoryCredentials>,
        key: IdempotencyKey,
        reviewed: Option<[u8; 32]>,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        require_repository_credentials(access)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Repository(id)]).await;
        let owner = access.principal().clone();
        let now = m3_time_ms()?;
        if let Some(receipt) = self
            .store
            .replay_repository_write(
                owner.clone(),
                RepositoryWriteRequest::SetCredentials {
                    id,
                    expected,
                    authenticated: credentials.is_some(),
                },
                key.clone(),
            )
            .await?
        {
            return Ok(receipt);
        }
        let old = self
            .store
            .repository_credential_reference(owner.clone(), id)
            .await?;
        let record = self.store.get_repository(owner.clone(), id).await?;
        if record.origin.is_intrinsic() {
            return Err(M3Error::new(M3ErrorCode::PermissionDenied));
        }
        if credentials.is_some() || reviewed.is_some() {
            if record.revision != expected {
                return Err(M3Error::new(M3ErrorCode::RevisionConflict));
            }
            let observed = self
                .read_repository_preview(record.observation.source, credentials.clone())
                .await?;
            if let Some(reviewed) = reviewed
                && repository_list::repository_evidence_digest(&observed)? != reviewed
            {
                return Err(M3Error::new(M3ErrorCode::RevisionConflict));
            }
        }
        let reference = match credentials {
            Some(credentials) => Some(self.stage_repository_credentials(credentials).await?),
            None => None,
        };
        let result = self
            .store
            .set_repository_credential_reference(owner, id, expected, reference.clone(), key, now)
            .await;
        if result.as_ref().is_ok_and(|result| !result.replayed) {
            if let Some(old) = old {
                self.discard_credential_reference(old).await;
            }
        } else if let Some(reference) = reference.filter(|_| unused_credential_reference(&result)) {
            self.discard_credential_reference(reference).await;
        }
        result
    }

    async fn stage_repository_credentials(
        &self,
        credentials: RepositoryCredentials,
    ) -> Result<String, M3Error> {
        let reference = OperationId::new().to_string();
        self.store
            .queue_repository_credential_cleanup(reference.clone())
            .await?;
        if let Err(error) = self
            .reader
            .save_repository_credentials(reference.clone(), credentials)
            .await
        {
            self.discard_credential_reference(reference).await;
            return Err(error);
        }
        Ok(reference)
    }

    async fn discard_credential_reference(&self, reference: String) {
        if self
            .reader
            .delete_repository_credentials(reference.clone())
            .await
            .is_err()
            || self
                .store
                .finish_repository_credential_cleanup(reference)
                .await
                .is_err()
        {
            eprintln!("could not remove an unreferenced repository credential");
        }
    }

    /// Take this snapshot at startup, before any new references can be staged.
    pub async fn recover_repository_credentials(&self) -> Result<(), M3Error> {
        let references = self.store.pending_repository_credential_cleanup().await?;
        if !references.is_empty() {
            let application = self.clone();
            tokio::spawn(async move {
                for reference in references {
                    application.discard_credential_reference(reference).await;
                }
            });
        }
        Ok(())
    }

    pub async fn move_repository(
        &self,
        access: &AccessContext,
        movement: RepositoryMove,
        key: IdempotencyKey,
    ) -> Result<RepositoryMoveResult, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        if !access.is_interactive_client() {
            return Err(M3Error::new(M3ErrorCode::PermissionDenied));
        }
        if movement.expected_order_fingerprint.len() != 64
            || !movement
                .expected_order_fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(M3Error::new(M3ErrorCode::InvalidInput));
        }
        let _order = self.repository_import.lock().await;
        self.store
            .move_repository(access.principal().clone(), movement, key, m3_time_ms()?)
            .await
    }

    pub async fn list_repositories(
        &self,
        access: &AccessContext,
        cursor: Option<RepositoryCursor>,
        limit: u32,
    ) -> Result<RepositoryPage, M3Error> {
        require_m3(access, Permission::RepositoriesRead)?;
        validate_m3_limit(limit)?;
        self.store
            .list_repositories(access.principal().clone(), cursor, limit)
            .await
    }

    pub async fn get_repository(
        &self,
        access: &AccessContext,
        id: RepositoryId,
    ) -> Result<RepositoryRecord, M3Error> {
        require_m3(access, Permission::RepositoriesRead)?;
        self.store
            .get_repository(access.principal().clone(), id)
            .await
    }

    pub async fn list_repository_packages(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        cursor: Option<PackageCursor>,
        limit: u32,
    ) -> Result<PackagePage, M3Error> {
        require_m3(access, Permission::RepositoriesRead)?;
        validate_m3_limit(limit)?;
        self.store
            .list_repository_packages(access.principal().clone(), id, cursor, limit)
            .await
    }

    pub async fn register_repository(
        &self,
        access: &AccessContext,
        source: RepositorySource,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        if let Some(receipt) = self
            .store
            .replay_repository_write(
                access.principal().clone(),
                RepositoryWriteRequest::Register {
                    source: source.clone(),
                    authenticated: false,
                },
                key.clone(),
            )
            .await?
        {
            return Ok(receipt);
        }
        self.register_repository_after_lookup(access, source, key)
            .await
    }

    async fn register_repository_after_lookup(
        &self,
        access: &AccessContext,
        source: RepositorySource,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let target = match &source {
            RepositorySource::Local { path } => Some(log_path("repository", path.clone())),
            RepositorySource::Remote { .. } => None,
        };
        let observation = match log_execution_step(
            "repositories.register",
            "fetch_repository",
            target,
            self.reader.inspect_repository(source.clone(), None),
            |error| error.technical_path().map(str::to_owned),
        )
        .await?
        {
            RepositoryReadOutcome::Fresh(value) => *value,
            RepositoryReadOutcome::NotModified(_) => {
                return Err(M3Error::new(M3ErrorCode::RepositoryUnavailable));
            }
        };
        self.persist_repository(
            access,
            RepositoryRegistration {
                preview_id: None,
                requested_source: source,
                observation,
            },
            key,
        )
        .await
    }

    pub async fn register_repository_preview(
        &self,
        access: &AccessContext,
        preview_id: OperationId,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        let _registration = self.repository_import.lock().await;
        if let Some(receipt) = self
            .store
            .replay_repository_write(
                access.principal().clone(),
                RepositoryWriteRequest::RegisterPreview { preview_id },
                key.clone(),
            )
            .await?
        {
            return Ok(receipt);
        }
        let binding = workflow_authentication().map(|a| a.binding());
        let preview = self
            .repository_previews
            .lock()
            .await
            .iter()
            .find(|p| p.is_available(access, preview_id, &binding))
            .cloned()
            .ok_or_else(|| M3Error::new(M3ErrorCode::RevisionConflict))?;
        if preview.credentials.is_some() {
            require_repository_credentials(access)?;
        }
        let fresh = self
            .read_repository_preview(preview.source.clone(), preview.credentials.clone())
            .await?;
        if Instant::now() >= preview.expires_at
            || !same_repository_evidence(&preview.observation, &fresh)
        {
            return Err(M3Error::new(M3ErrorCode::RevisionConflict));
        }
        let registration = RepositoryRegistration {
            preview_id: Some(preview_id),
            requested_source: preview.source,
            observation: fresh,
        };
        let result = match preview.credentials {
            Some(credentials) => {
                self.persist_authenticated_repository(access, registration, credentials, key)
                    .await
            }
            None => self.persist_repository(access, registration, key).await,
        };
        if result.is_ok() {
            self.repository_previews
                .lock()
                .await
                .retain(|p| p.id != preview_id);
        }
        result
    }

    async fn persist_repository(
        &self,
        access: &AccessContext,
        registration: RepositoryRegistration,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let target = match &registration.observation.source {
            RepositorySource::Local { path } => Some(log_path("repository", path.clone())),
            RepositorySource::Remote { .. } => None,
        };
        log_transaction_step(
            "repositories.register",
            "registered",
            target,
            self.store.register_repository(
                access.principal().clone(),
                registration,
                key,
                m3_time_ms()?,
            ),
        )
        .await
    }

    /// Downloads a full list through a rolling window, then persists in list order.
    /// Stopping closes admission and lets the already admitted work finish.
    pub async fn register_repository_list(
        &self,
        access: &AccessContext,
        urls: Vec<String>,
        key: IdempotencyKey,
        stop: Option<tokio::sync::watch::Receiver<bool>>,
    ) -> Result<Vec<RepositoryBatchItem>, M3Error>
    where
        S: RepositoryListStore,
    {
        self.register_reviewed_repository_list(
            access,
            urls.into_iter().map(|url| (url, None, None)).collect(),
            key,
            stop,
            None,
        )
        .await
    }

    async fn register_reviewed_repository_list(
        &self,
        access: &AccessContext,
        urls: Vec<(String, Option<RepositoryCredentials>, Option<[u8; 32]>)>,
        key: IdempotencyKey,
        mut stop: Option<tokio::sync::watch::Receiver<bool>>,
        progress: Option<&Work>,
    ) -> Result<Vec<RepositoryBatchItem>, M3Error>
    where
        S: RepositoryListStore,
    {
        const REORDER_WINDOW: usize = 2 * DOWNLOAD_CONCURRENCY;

        require_m3(access, Permission::RepositoriesManage)?;
        if !access.is_interactive_client() {
            return Err(M3Error::new(M3ErrorCode::PermissionDenied));
        }
        let invalid = || M3Error::new(M3ErrorCode::RepositorySourceInvalid);
        if urls.is_empty() || urls.len() > REPOSITORY_LIST_MAX_ENTRIES || key.as_str().len() > 100 {
            return Err(invalid());
        }
        let mut distinct = HashSet::with_capacity(urls.len());
        let entries = urls
            .into_iter()
            .enumerate()
            .map(|(index, (url, credentials, evidence))| {
                if url.len() > 2048 {
                    return Err(invalid());
                }
                let url = self.reader.normalize_remote_repository_url(&url)?;
                if url.len() > 2048 || !distinct.insert(url.clone()) {
                    return Err(invalid());
                }
                let key = IdempotencyKey::parse(format!("list:{}:{index}", key.as_str()))
                    .map_err(|_| invalid())?;
                Ok((url, key, credentials, evidence))
            })
            .collect::<Result<Vec<_>, _>>()?;

        // One ordered import owns the bounded reorder window at a time.
        let _import = if let Some(signal) = &mut stop {
            tokio::select! {
                biased;
                _ = signal.wait_for(|stopped| *stopped) => {
                    return Ok(vec![RepositoryBatchItem::Unprocessed; entries.len()]);
                }
                guard = self.repository_import.lock() => guard,
            }
        } else {
            self.repository_import.lock().await
        };
        let known = self
            .store
            .repository_list_snapshot(access.principal().clone())
            .await?
            .repositories
            .into_iter()
            .filter_map(|entry| match entry.source {
                RepositorySource::Remote { url } => Some(url),
                RepositorySource::Local { .. } => None,
            })
            .collect::<HashSet<_>>();
        let mut downloads = tokio::task::JoinSet::new();
        let mut download_indices = HashMap::new();
        let mut observations = HashMap::new();
        let mut admitted = 0;
        let mut outcomes = Vec::with_capacity(entries.len());
        let mut commit = None;
        while outcomes.len() < entries.len() {
            while admitted < entries.len()
                && admitted - outcomes.len() < REORDER_WINDOW
                && downloads.len() < DOWNLOAD_CONCURRENCY
                && !stop
                    .as_ref()
                    .is_some_and(|stop| *stop.borrow() || stop.has_changed().is_err())
            {
                let (url, _, credentials, reviewed) = &entries[admitted];
                if known.contains(url) {
                    observations.insert(admitted, None);
                } else {
                    let reader = self.reader.clone();
                    let source = RepositorySource::Remote { url: url.clone() };
                    let credentials = credentials.clone();
                    let reviewed = *reviewed;
                    let task = downloads.spawn(async move {
                        let result = reader
                            .inspect_repository_authenticated(source, None, credentials)
                            .await?;
                        if let (Some(reviewed), RepositoryReadOutcome::Fresh(value)) =
                            (reviewed, &result)
                            && repository_list::repository_evidence_digest(value)? != reviewed
                        {
                            return Err(M3Error::new(M3ErrorCode::RevisionConflict));
                        }
                        Ok(result)
                    });
                    download_indices.insert(task.id(), admitted);
                }
                admitted += 1;
            }

            if commit.is_none()
                && let Some(observation) = observations.remove(&outcomes.len())
            {
                commit = Some(Box::pin(self.persist_repository_list_item(
                    access,
                    entries[outcomes.len()].1.clone(),
                    entries[outcomes.len()].2.clone(),
                    observation,
                )));
            }
            if commit.is_none() && downloads.is_empty() {
                break;
            }
            // Refill download slots while the next ordered registration is in
            // the store, with no more than one write in progress.
            tokio::select! {
                joined = downloads.join_next_with_id(), if !downloads.is_empty() => {
                    let (id, observation) = match joined.ok_or_else(|| M3Error::new(M3ErrorCode::Internal))? {
                        Ok(joined) => joined,
                        Err(error) => (error.id(), Err(M3Error::new(M3ErrorCode::Internal).with_source(error))),
                    };
                    let index = download_indices.remove(&id).ok_or_else(|| M3Error::new(M3ErrorCode::Internal))?;
                    observations.insert(index, Some(observation));
                }
                outcome = async {
                    match &mut commit {
                        Some(commit) => commit.await,
                        None => std::future::pending().await,
                    }
                } => {
                    commit = None;
                    outcomes.push(outcome);
                    if let Some(work) = progress { work.advance(1); }
                    if matches!(outcome, RepositoryBatchItem::Unknown(_)) {
                        // Remaining jobs are read-only. An ambiguous store result
                        // prevents any further registrations for this import.
                        downloads.shutdown().await;
                        break;
                    }
                }
            }
        }
        outcomes.resize(entries.len(), RepositoryBatchItem::Unprocessed);
        Ok(outcomes)
    }

    async fn persist_repository_list_item(
        &self,
        access: &AccessContext,
        key: IdempotencyKey,
        credentials: Option<RepositoryCredentials>,
        observation: Option<Result<RepositoryReadOutcome, M3Error>>,
    ) -> RepositoryBatchItem {
        let Some(observation) = observation else {
            return RepositoryBatchItem::Existing;
        };
        match log_execution_step(
            "repositories.register",
            "fetch_repository",
            None,
            async { observation },
            |error| error.technical_path().map(str::to_owned),
        )
        .await
        {
            Ok(RepositoryReadOutcome::Fresh(value)) => {
                let result = match credentials {
                    Some(credentials) => {
                        self.persist_authenticated_repository(
                            access,
                            (*value).into(),
                            credentials,
                            key,
                        )
                        .await
                    }
                    None => self.persist_repository(access, (*value).into(), key).await,
                };
                match result {
                    Ok(_) => RepositoryBatchItem::Added,
                    Err(error) if error.code() == M3ErrorCode::RepositoryAlreadyRegistered => {
                        RepositoryBatchItem::Existing
                    }
                    Err(error)
                        if matches!(
                            error.code(),
                            M3ErrorCode::Internal | M3ErrorCode::StoreUnavailable
                        ) =>
                    {
                        RepositoryBatchItem::Unknown(error.code())
                    }
                    Err(error) => RepositoryBatchItem::Failed(error.code()),
                }
            }
            Ok(RepositoryReadOutcome::NotModified(_)) => {
                RepositoryBatchItem::Failed(M3ErrorCode::RepositoryUnavailable)
            }
            Err(error) => RepositoryBatchItem::Failed(error.code()),
        }
    }

    pub async fn refresh_repository(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRefreshReceipt>, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Repository(id)]).await;
        self.refresh_repository_locked(access, id, expected, key)
            .await
    }

    /// Separate Core maintenance command; ordinary queries remain side-effect free.
    pub async fn refresh_repository_if_stale(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        key: IdempotencyKey,
    ) -> Result<bool, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Repository(id)]).await;
        let current = self
            .store
            .get_repository(access.principal().clone(), id)
            .await?;
        let now_ms = m3_time_ms()?;
        if current.resolver_indexed
            && !repository_refresh_due(current.observation.refreshed_at_ms, now_ms)
        {
            return Ok(false);
        }
        self.refresh_repository_locked(access, id, current.revision, key)
            .await?;
        Ok(true)
    }

    async fn refresh_repository_locked(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<SyncWrite<RepositoryRefreshReceipt>, M3Error> {
        if let Some(receipt) = self
            .store
            .replay_repository_refresh(access.principal().clone(), id, expected, key.clone())
            .await?
        {
            return Ok(receipt);
        }
        let caller = access.principal().clone();
        let current = self.store.get_repository(caller.clone(), id).await?;
        if current.revision != expected {
            return Err(M3Error::new(M3ErrorCode::RevisionConflict));
        }
        let indexed = current.resolver_indexed;
        match self.fetch_repository_refresh(caller, id, current).await? {
            RepositoryReadOutcome::Fresh(observation) => {
                self.store
                    .refresh_repository(
                        access.principal().clone(),
                        id,
                        expected,
                        *observation,
                        key,
                        m3_time_ms()?,
                    )
                    .await
            }
            RepositoryReadOutcome::NotModified(validators) => {
                if !indexed {
                    return Err(M3Error::new(M3ErrorCode::RepositoryUnavailable));
                }
                self.store
                    .update_repository_validators(
                        access.principal().clone(),
                        id,
                        expected,
                        validators,
                        key,
                        m3_time_ms()?,
                    )
                    .await
            }
        }
    }

    async fn fetch_repository_refresh(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        current: RepositoryRecord,
    ) -> Result<RepositoryReadOutcome, M3Error> {
        let target = match &current.observation.source {
            RepositorySource::Local { path } => Some(log_path("repository", path.clone())),
            RepositorySource::Remote { .. } => None,
        };
        log_execution_step(
            "repositories.refresh",
            "fetch_repository",
            target,
            async {
                let credentials = if current.credentials_configured {
                    let reference = self
                        .store
                        .repository_credential_reference(caller, id)
                        .await?
                        .ok_or_else(|| M3Error::new(M3ErrorCode::RepositoryUnavailable))?;
                    Some(self.reader.load_repository_credentials(reference).await?)
                } else {
                    None
                };
                self.reader
                    .inspect_repository_authenticated(
                        current.observation.source,
                        (current.resolver_indexed
                            && !current
                                .observation
                                .issues
                                .iter()
                                .any(|issue| issue.code == "resolver_metadata_invalid"))
                        .then_some(current.observation.validators),
                        credentials,
                    )
                    .await
            },
            |error| error.technical_path().map(str::to_owned),
        )
        .await
    }

    pub async fn refresh_all_repositories(
        &self,
        access: &AccessContext,
        key: IdempotencyKey,
    ) -> Result<Vec<(RepositoryId, Result<(), M3ErrorCode>)>, M3Error>
    where
        S: RepositoryListStore + OperationLogStore,
    {
        require_m3(access, Permission::RepositoriesRead)?;
        require_m3(access, Permission::RepositoriesManage)?;
        let invalid = || M3Error::new(M3ErrorCode::RepositorySourceInvalid);
        if key.as_str().len() > 75 {
            return Err(invalid());
        }
        let snapshot = self
            .store
            .repository_list_snapshot(access.principal().clone())
            .await?;
        if snapshot.repositories.len() > REPOSITORY_LIST_MAX_ENTRIES {
            return Err(M3Error::new(M3ErrorCode::RepositoryDocumentTooLarge));
        }
        let invalid_snapshot = || M3Error::new(M3ErrorCode::Internal);
        let jobs = snapshot
            .repositories
            .into_iter()
            .map(|record| {
                let id =
                    RepositoryId::parse(&record.repository_id).map_err(|_| invalid_snapshot())?;
                let revision = Revision::new(record.revision).ok_or_else(invalid_snapshot)?;
                let prefix = format!("refresh-all:{}:{id}", key.as_str());
                let first = IdempotencyKey::parse(format!("{prefix}:0")).map_err(|_| invalid())?;
                let retry = IdempotencyKey::parse(format!("{prefix}:1")).map_err(|_| invalid())?;
                Ok((id, revision, first, retry))
            })
            .collect::<Result<Vec<_>, M3Error>>()?;
        let batch = Batch::new(BatchKind::RefreshRepositories, Some(&key));
        batch.work.report(0, Some(jobs.len() as u64));
        batch
            .run(&self.store, access.principal(), async {
                let mut outcomes = jobs
                    .iter()
                    .map(|(id, ..)| (*id, Ok(())))
                    .collect::<Vec<_>>();
                let mut pending = jobs.into_iter().enumerate();
                let mut running = tokio::task::JoinSet::new();
                let mut indices = HashMap::new();
                loop {
                    while !batch.stopped() && running.len() < DOWNLOAD_CONCURRENCY {
                        let Some((index, (id, revision, first, retry))) = pending.next() else {
                            break;
                        };
                        let application = self.clone();
                        let access = access.clone();
                        let refresh = async move {
                            with_log_caller(application.store.clone(), &access, async {
                                match application
                                    .refresh_repository(&access, id, revision, first)
                                    .await
                                {
                                    Err(error) if error.code() == M3ErrorCode::RevisionConflict => {
                                        let latest =
                                            application.get_repository(&access, id).await?;
                                        application
                                            .refresh_repository(&access, id, latest.revision, retry)
                                            .await
                                    }
                                    result => result,
                                }
                            })
                            .await
                            .map(|_| ())
                            .map_err(|error| error.code())
                        };
                        let task =
                            running.spawn(m8_workflows::carry_workflow_authentication(refresh));
                        indices.insert(task.id(), index);
                    }
                    let Some(joined) = running.join_next_with_id().await else {
                        break;
                    };
                    let (id, result) = match joined {
                        Ok(result) => result,
                        Err(error) => (error.id(), Err(M3ErrorCode::Internal)),
                    };
                    let index = indices.remove(&id).ok_or_else(invalid_snapshot)?;
                    outcomes[index].1 = result;
                    batch.work.advance(1);
                }
                if batch.stopped() && !batch.work.is_complete() {
                    return Err(M3Error::new(M3ErrorCode::OperationCancelled));
                }
                Ok(outcomes)
            })
            .await
    }

    pub async fn unregister_repository(
        &self,
        access: &AccessContext,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<UnregisterResult<RepositoryId>, M3Error> {
        require_m3(access, Permission::RepositoriesManage)?;
        let _guard = self.locks.acquire(vec![ResourceKey::Repository(id)]).await;
        let old = match self
            .store
            .repository_credential_reference(access.principal().clone(), id)
            .await
        {
            Ok(reference) => reference,
            Err(error) if error.code() == M3ErrorCode::RepositoryNotRegistered => None,
            Err(error) => return Err(error),
        };
        let result = self
            .store
            .unregister_repository(access.principal().clone(), id, expected, key, m3_time_ms()?)
            .await?;
        if let Some(reference) = old.filter(|_| !result.replayed) {
            self.discard_credential_reference(reference).await;
        }
        Ok(result)
    }
}

fn require_repository_credentials(access: &AccessContext) -> Result<(), M3Error> {
    require_m3(access, Permission::RepositoriesManage)?;
    if !access.is_interactive_client() {
        return Err(M3Error::new(M3ErrorCode::PermissionDenied));
    }
    Ok(())
}

fn unused_credential_reference(result: &Result<SyncWrite<RepositoryRecord>, M3Error>) -> bool {
    match result {
        Ok(result) => result.replayed,
        Err(error) => !matches!(
            error.code(),
            M3ErrorCode::Internal | M3ErrorCode::StoreUnavailable
        ),
    }
}

fn require_m3(access: &AccessContext, permission: Permission) -> Result<(), M3Error> {
    access
        .require(permission)
        .map_err(|_| M3Error::new(M3ErrorCode::PermissionDenied))
}

fn validate_m3_limit(limit: u32) -> Result<(), M3Error> {
    validate_limit(limit).map_err(|_| M3Error::new(M3ErrorCode::InvalidInput))
}

fn m3_time_ms() -> Result<u64, M3Error> {
    unix_time_ms().map_err(|_| M3Error::new(M3ErrorCode::Internal))
}

fn validate_limit(limit: u32) -> Result<(), ApplicationError> {
    if (1..=1_000).contains(&limit) {
        Ok(())
    } else {
        Err(ApplicationError::InvalidInput)
    }
}

fn unix_time_ms() -> Result<u64, ApplicationError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ApplicationError::InvalidInput)
        .and_then(|duration| {
            u64::try_from(duration.as_millis()).map_err(|_| ApplicationError::InvalidInput)
        })
}

impl ResourceLockGuards {
    /// Number of unique held resource locks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.guards.len()
    }

    /// Returns whether no lock is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.guards.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_only_the_real_m1_state() {
        assert_eq!(system_status().state(), SystemState::Ready);
        assert_eq!(system_status().state().as_str(), "ready");
    }

    #[test]
    fn m2_fingerprints_are_versioned_typed_and_deterministic() {
        assert_eq!(StateCheckFingerprintV1.canonical_json(), r#"{"version":1}"#);
        let operation_id =
            OperationId::parse("00000000-0000-4000-8000-000000000001").expect("fixed UUID");
        let fingerprint = CancelOperationFingerprintV1::new(operation_id, Revision::INITIAL);
        assert_eq!(
            fingerprint.canonical_json(),
            r#"{"expectedRevision":1,"operationId":"00000000-0000-4000-8000-000000000001","version":1}"#
        );
    }

    #[test]
    fn synthetic_principal_permissions_are_revalidated_per_use_case() {
        let access = AccessContext::new(
            PrincipalId::parse("synthetic:reader").expect("synthetic Principal"),
            [Permission::OperationsRead],
        );
        assert!(access.require(Permission::OperationsRead).is_ok());
        assert_eq!(
            access.require(Permission::OperationsCancel),
            Err(ApplicationError::PermissionDenied)
        );
    }

    #[tokio::test]
    async fn project_recovery_barrier_is_reserved_before_poll_and_released_on_task_cancellation() {
        let locks = ResourceLockCoordinator::default();
        let first = locks.project_recovery_guard();
        let scheduled = locks.project_recovery_guard();
        let notify = locks.project_recovery_notify();
        assert!(locks.project_recovery_pending());
        drop(first);
        assert!(locks.project_recovery_pending());
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), notify.notified())
                .await
                .is_err()
        );
        let task = tokio::spawn(async move {
            let _recovery = scheduled;
            std::future::pending::<()>().await;
        });
        task.abort();
        assert!(
            task.await
                .expect_err("cancelled recovery task")
                .is_cancelled()
        );
        assert!(!locks.project_recovery_pending());
        tokio::time::timeout(std::time::Duration::from_secs(1), notify.notified())
            .await
            .expect("last recovery release wakes discovery");
    }

    #[tokio::test]
    async fn resource_locks_deduplicate_and_serialize_the_same_key() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let operation = OperationId::new();
        let first = coordinator
            .acquire(vec![
                ResourceKey::Operation(operation),
                ResourceKey::Operation(operation),
            ])
            .await;
        assert_eq!(first.len(), 1);
        let waiting = {
            let coordinator = Arc::clone(&coordinator);
            tokio::spawn(async move {
                coordinator
                    .acquire(vec![ResourceKey::Operation(operation)])
                    .await
            })
        };
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        drop(first);
        let acquired = waiting.await.expect("join lock waiter");
        assert_eq!(acquired.len(), 1);
    }

    #[tokio::test]
    async fn different_resource_keys_do_not_block_each_other() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let _first = coordinator
            .acquire(vec![ResourceKey::Operation(OperationId::new())])
            .await;
        let other = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            coordinator.acquire(vec![ResourceKey::StateStore]),
        )
        .await
        .expect("different key must not block");
        assert_eq!(other.len(), 1);
    }

    #[tokio::test]
    async fn package_project_writes_serialize_per_project_but_not_globally() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let first_project = ProjectId::new();
        let second_project = ProjectId::new();
        let held = coordinator
            .acquire(vec![ResourceKey::Project(first_project)])
            .await;
        let same_project = {
            let coordinator = Arc::clone(&coordinator);
            tokio::spawn(async move {
                coordinator
                    .acquire(vec![ResourceKey::Project(first_project)])
                    .await
            })
        };
        tokio::task::yield_now().await;
        assert!(!same_project.is_finished());
        let other_project = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            coordinator.acquire(vec![ResourceKey::Project(second_project)]),
        )
        .await
        .expect("different projects must remain parallel");
        assert_eq!(other_project.len(), 1);
        drop(held);
        assert_eq!(same_project.await.expect("same-project waiter").len(), 1);
    }

    #[tokio::test]
    async fn package_cache_locks_serialize_per_digest_but_not_globally() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let first_digest = [1_u8; 32];
        let second_digest = [2_u8; 32];
        let held = coordinator
            .acquire(vec![ResourceKey::PackageCache(first_digest)])
            .await;
        let same_digest = {
            let coordinator = Arc::clone(&coordinator);
            tokio::spawn(async move {
                coordinator
                    .acquire(vec![ResourceKey::PackageCache(first_digest)])
                    .await
            })
        };
        tokio::task::yield_now().await;
        assert!(!same_digest.is_finished());
        let other_digest = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            coordinator.acquire(vec![ResourceKey::PackageCache(second_digest)]),
        )
        .await
        .expect("different package digests must remain parallel");
        assert_eq!(other_digest.len(), 1);
        drop(held);
        assert_eq!(same_digest.await.expect("same-digest waiter").len(), 1);
    }

    #[tokio::test]
    async fn project_create_locks_serialize_only_the_same_parent_and_leaf() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let first = ResourceKey::ProjectCreate {
            parent_identity_sha256: [3; 32],
            target_leaf: "Example".to_owned(),
        };
        let held = coordinator.acquire(vec![first.clone()]).await;
        let same = {
            let coordinator = Arc::clone(&coordinator);
            tokio::spawn(async move { coordinator.acquire(vec![first]).await })
        };
        tokio::task::yield_now().await;
        assert!(!same.is_finished());
        let other = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            coordinator.acquire(vec![ResourceKey::ProjectCreate {
                parent_identity_sha256: [3; 32],
                target_leaf: "Other".to_owned(),
            }]),
        )
        .await
        .expect("different target leaf must remain parallel");
        assert_eq!(other.len(), 1);
        drop(held);
        assert_eq!(same.await.expect("same target waiter").len(), 1);
    }

    #[tokio::test]
    async fn cancelled_lock_waiter_leaves_no_owner() {
        let coordinator = Arc::new(ResourceLockCoordinator::default());
        let operation = OperationId::new();
        let held = coordinator
            .acquire(vec![ResourceKey::Operation(operation)])
            .await;
        let waiting = {
            let coordinator = Arc::clone(&coordinator);
            tokio::spawn(async move {
                coordinator
                    .acquire(vec![ResourceKey::Operation(operation)])
                    .await
            })
        };
        tokio::task::yield_now().await;
        waiting.abort();
        let _ = waiting.await;
        drop(held);
        let reacquired = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            coordinator.acquire(vec![ResourceKey::Operation(operation)]),
        )
        .await
        .expect("cancelled waiter must not retain the lock");
        assert_eq!(reacquired.len(), 1);
    }
}
