use std::future::Future;
use std::sync::Arc;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Serialize};

use crate::{
    AccessContext, IdempotencyKey, M4Store, M5UnityStore, OperationId, PackageChangeSet,
    PackageSourcePin, Permission, PrincipalId, ProjectId, ProjectObservation, ProjectRecord,
    ResolverCatalog, ResourceKey, ResourceLockCoordinator, TechnicalErrorContext,
};

pub const BLANK_PROJECT_TEMPLATE_ID: &str = "com.vrclearn.alcomd.templates.blank";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectCreateInput {
    pub name: String,
    pub target_parent: String,
    pub unity_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<ProjectTemplateRef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectTemplateRef {
    pub record_id: String,
    pub revision: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectTemplateDeclaration {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_version: Option<String>,
    pub archive_sha256: String,
    pub dependencies: Vec<ProjectTemplateDependency>,
    pub locked_versions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectTemplateDependency {
    pub package_id: String,
    pub version_range: String,
}

/// A template decoded from an external exchange format, before its base is resolved.
pub struct ExternalProjectTemplate {
    pub id: String,
    pub name: String,
    pub base_ids: Vec<String>,
    pub unity_range: alcomd_domain::vpm_range::VpmRange,
    pub dependencies: Vec<ProjectTemplateDependency>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProjectTemplateSource {
    FrozenArchive {
        declaration: ProjectTemplateDeclaration,
    },
    File {
        source_file: String,
    },
    Project {
        project_id: ProjectId,
        expected_project_revision: u64,
        id: String,
        name: String,
        include_assets: bool,
        lock_package_versions: bool,
    },
    Manual {
        id: String,
        name: String,
        unity_version: String,
        dependencies: Vec<ProjectTemplateDependency>,
        base_template: ProjectTemplateRef,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTemplateChanges {
    pub name: Option<String>,
    pub set_dependencies: Vec<ProjectTemplateDependency>,
    pub remove_dependencies: Vec<String>,
    pub add_attachments: Vec<ProjectTemplateAttachment>,
    pub remove_attachments: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTemplateAttachment {
    pub source_file: String,
    pub target_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProjectTemplateJobRequest {
    Save {
        source: ProjectTemplateSource,
        target: Option<ProjectTemplateRef>,
    },
    Export {
        reference: ProjectTemplateRef,
        destination_file: String,
    },
}

#[derive(Clone, Debug)]
pub struct ProjectTemplateJobWork {
    pub owner: PrincipalId,
    pub request: ProjectTemplateJobRequest,
    pub export_declaration: Option<ProjectTemplateDeclaration>,
    pub base_declaration: Option<ProjectTemplateDeclaration>,
    pub cancel_requested: bool,
    pub publishing: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTemplateJobAccepted {
    pub operation_id: OperationId,
    pub replayed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTemplateRecord {
    pub record_id: String,
    pub origin: crate::ResourceOrigin,
    pub declaration: ProjectTemplateDeclaration,
    pub revision: u64,
    pub locked: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTemplatePage {
    pub templates: Vec<ProjectTemplateRecord>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectCreateAccepted {
    pub operation_id: OperationId,
    pub project_id: ProjectId,
    pub replayed: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectCreateAcceptance {
    pub owner: PrincipalId,
    pub input: ProjectCreateInput,
    pub parent_identity: Vec<u8>,
    pub canonical_parent: String,
    pub fingerprint: String,
    pub key: IdempotencyKey,
    pub allow_package_changes: bool,
}

#[derive(Clone, Debug)]
pub struct ProjectCreateWork {
    pub project_id: ProjectId,
    pub owner: PrincipalId,
    pub input: ProjectCreateInput,
    pub parent_identity: Vec<u8>,
    pub canonical_parent: String,
    pub declaration: Option<ProjectTemplateDeclaration>,
    pub packages: Option<ProjectCreatePackages>,
    pub publishing: bool,
    pub cancel_requested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectCreatePackages {
    pub change_set: PackageChangeSet,
    pub source_set: Vec<PackageSourcePin>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectCreateErrorCode {
    InvalidInput,
    PermissionDenied,
    IdempotencyConflict,
    TemplateConflict,
    TemplateStale,
    TemplateLocked,
    DependencyUnsatisfied,
    PrereleasePackagesHidden,
    TargetExists,
    DestinationChanged,
    StoreUnavailable,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectCreateError {
    code: ProjectCreateErrorCode,
    context: TechnicalErrorContext,
    diagnostic_id: Option<String>,
    package_id: Option<String>,
    recover_on_restart: bool,
}

impl ProjectCreateError {
    #[must_use]
    pub fn new(code: ProjectCreateErrorCode) -> Self {
        Self {
            code,
            context: TechnicalErrorContext::default(),
            diagnostic_id: None,
            package_id: None,
            recover_on_restart: false,
        }
    }

    #[must_use]
    pub const fn code(&self) -> ProjectCreateErrorCode {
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
    pub fn with_package_id(mut self, package_id: String) -> Self {
        self.package_id = Some(package_id);
        self
    }

    #[must_use]
    pub fn package_id(&self) -> Option<&str> {
        self.package_id.as_deref()
    }

    #[must_use]
    pub fn diagnostic_id(&self) -> Option<&str> {
        self.diagnostic_id.as_deref()
    }

    #[must_use]
    pub fn ensure_diagnostic_id(mut self) -> (Self, String) {
        let id = self
            .diagnostic_id
            .get_or_insert_with(|| OperationId::new().to_string())
            .clone();
        (self, id)
    }

    #[must_use]
    pub fn recover_on_restart(mut self) -> Self {
        self.recover_on_restart = true;
        self
    }
}

impl fmt::Display for ProjectCreateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(project_create_error_name(self.code))?;
        if let Some(path) = self.path() {
            write!(formatter, " at {path}")?;
        }
        if let Some(package_id) = self.package_id() {
            write!(formatter, " ({package_id})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ProjectCreateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context.source_error()
    }
}

#[must_use]
pub const fn project_create_error_name(code: ProjectCreateErrorCode) -> &'static str {
    match code {
        ProjectCreateErrorCode::InvalidInput => "invalid_request",
        ProjectCreateErrorCode::PermissionDenied => "permission_denied",
        ProjectCreateErrorCode::IdempotencyConflict => "idempotency_conflict",
        ProjectCreateErrorCode::TemplateConflict => "template_conflict",
        ProjectCreateErrorCode::TemplateStale => "revision_conflict",
        ProjectCreateErrorCode::TemplateLocked => "template_builtin_immutable",
        ProjectCreateErrorCode::PrereleasePackagesHidden => "prerelease_packages_hidden",
        ProjectCreateErrorCode::DependencyUnsatisfied => "template_dependency_unsatisfied",
        ProjectCreateErrorCode::TargetExists => "project_create_target_exists",
        ProjectCreateErrorCode::DestinationChanged => "project_create_destination_changed",
        ProjectCreateErrorCode::StoreUnavailable => "store_unavailable",
        ProjectCreateErrorCode::Internal => "internal_error",
    }
}

pub trait ProjectCreateStore: M4Store + M5UnityStore + Clone + Send + Sync + 'static {
    fn project_template_get(
        &self,
        owner: PrincipalId,
        id: String,
    ) -> impl std::future::Future<Output = Result<ProjectTemplateRecord, ProjectCreateError>> + Send;

    fn project_template_find_content(
        &self,
        owner: PrincipalId,
        content_id: String,
    ) -> impl std::future::Future<Output = Result<ProjectTemplateRecord, ProjectCreateError>> + Send;

    fn project_template_edit_replay(
        &self,
        owner: PrincipalId,
        key: IdempotencyKey,
        fingerprint: String,
    ) -> impl std::future::Future<
        Output = Result<Option<ProjectTemplateJobAccepted>, ProjectCreateError>,
    > + Send;
    fn project_create_replay(
        &self,
        owner: PrincipalId,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> impl Future<Output = Result<Option<ProjectCreateAccepted>, ProjectCreateError>> + Send;

    fn project_create_accept(
        &self,
        acceptance: ProjectCreateAcceptance,
        now_ms: u64,
    ) -> impl Future<Output = Result<ProjectCreateAccepted, ProjectCreateError>> + Send;

    fn project_create_begin(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<Option<ProjectCreateWork>, ProjectCreateError>> + Send;

    fn project_create_save_packages(
        &self,
        id: OperationId,
        packages: ProjectCreatePackages,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_create_publish_intent(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<bool, ProjectCreateError>> + Send;

    fn project_create_finish(
        &self,
        id: OperationId,
        observation: ProjectObservation,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_create_fail(
        &self,
        id: OperationId,
        error_code: String,
        diagnostic_id: String,
        package_id: Option<String>,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_create_cancel(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_create_pending(
        &self,
        now_ms: u64,
    ) -> impl Future<Output = Result<Vec<OperationId>, ProjectCreateError>> + Send;

    fn project_templates_list(
        &self,
        owner: PrincipalId,
        limit: usize,
        cursor: Option<String>,
    ) -> impl Future<Output = Result<ProjectTemplatePage, ProjectCreateError>> + Send;

    fn project_templates_remove(
        &self,
        owner: PrincipalId,
        id: String,
        expected_revision: u64,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> impl Future<Output = Result<u64, ProjectCreateError>> + Send;

    fn project_templates_seed(
        &self,
        owner: PrincipalId,
        declarations: Vec<ProjectTemplateDeclaration>,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_template_archive_references(
        &self,
    ) -> impl Future<Output = Result<BTreeSet<String>, ProjectCreateError>> + Send;

    fn project_templates_source_project(
        &self,
        owner: PrincipalId,
        project_id: ProjectId,
    ) -> impl Future<Output = Result<ProjectRecord, ProjectCreateError>> + Send;

    fn project_template_job_accept(
        &self,
        owner: PrincipalId,
        request: ProjectTemplateJobRequest,
        key: IdempotencyKey,
        fingerprint: String,
        now_ms: u64,
    ) -> impl Future<Output = Result<ProjectTemplateJobAccepted, ProjectCreateError>> + Send;

    fn project_template_job_begin(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<Option<ProjectTemplateJobWork>, ProjectCreateError>> + Send;

    fn project_template_job_publish_intent(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<bool, ProjectCreateError>> + Send;

    fn project_template_job_finish_save(
        &self,
        id: OperationId,
        declaration: ProjectTemplateDeclaration,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_template_job_finish_export(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_template_job_fail(
        &self,
        id: OperationId,
        error_code: String,
        diagnostic_id: String,
        package_id: Option<String>,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_template_job_cancel(
        &self,
        id: OperationId,
        now_ms: u64,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn project_template_job_pending(
        &self,
        now_ms: u64,
    ) -> impl Future<Output = Result<Vec<OperationId>, ProjectCreateError>> + Send;
}

pub trait ProjectCreateAdapter: Clone + Send + Sync + 'static {
    fn tracking(self, progress: crate::Work) -> Self;
    fn template_attachments(
        &self,
        declaration: &ProjectTemplateDeclaration,
    ) -> Result<Vec<String>, ProjectCreateError>;

    fn freeze_template_edit(
        &self,
        declaration: ProjectTemplateDeclaration,
        changes: ProjectTemplateChanges,
    ) -> Result<ProjectTemplateDeclaration, ProjectCreateError>;

    fn source_settings(
        &self,
    ) -> impl Future<Output = Result<crate::ConfigPackageSettings, ProjectCreateError>> + Send;
    type Stage: Send + Sync + 'static;

    fn prepare_template(
        &self,
        source: ProjectTemplateSource,
        project: Option<ProjectRecord>,
        base: Option<ProjectTemplateDeclaration>,
    ) -> Result<ProjectTemplateDeclaration, ProjectCreateError>;

    fn prepare_extension_template(
        &self,
        bytes: &[u8],
    ) -> Result<ProjectTemplateDeclaration, ProjectCreateError>;

    fn read_external_template(
        &self,
        _source_file: &str,
    ) -> Result<Option<ExternalProjectTemplate>, ProjectCreateError> {
        Ok(None)
    }

    fn materialize_external_template(
        &self,
        _input: ExternalProjectTemplate,
        _base: ProjectTemplateDeclaration,
        _registered_editors: &[String],
    ) -> Result<ProjectTemplateDeclaration, ProjectCreateError> {
        Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ))
    }

    fn builtin_templates(&self) -> Result<Vec<ProjectTemplateDeclaration>, ProjectCreateError>;

    fn prune_template_archives(
        &self,
        referenced: &BTreeSet<String>,
    ) -> Result<(), ProjectCreateError>;

    fn template_job_fingerprint(
        &self,
        request: &ProjectTemplateJobRequest,
    ) -> Result<String, ProjectCreateError>;

    fn export_template(
        &self,
        declaration: &ProjectTemplateDeclaration,
        destination_file: &str,
        id: OperationId,
    ) -> Result<(), ProjectCreateError>;

    fn finish_template_export(
        &self,
        destination_file: &str,
        id: OperationId,
    ) -> Result<(), ProjectCreateError>;

    fn prepare_destination(
        &self,
        input: &ProjectCreateInput,
    ) -> Result<(String, Vec<u8>), ProjectCreateError>;

    fn fingerprint(&self, input: &ProjectCreateInput) -> Result<String, ProjectCreateError>;

    fn target_resource(&self, work: &ProjectCreateWork) -> ResourceKey;

    fn stage(
        &self,
        id: OperationId,
        work: &ProjectCreateWork,
    ) -> Result<Self::Stage, ProjectCreateError>;

    fn check_template_resolution(
        &self,
        declaration: &ProjectTemplateDeclaration,
        version: &str,
        catalog: &ResolverCatalog,
    ) -> Result<(), ProjectCreateError>;

    fn resolve(
        &self,
        stage: &Self::Stage,
        work: &ProjectCreateWork,
        catalog: ResolverCatalog,
    ) -> impl Future<Output = Result<ProjectCreatePackages, ProjectCreateError>> + Send;

    fn materialize(
        &self,
        stage: &Self::Stage,
        packages: ProjectCreatePackages,
        locks: Arc<ResourceLockCoordinator>,
        progress: crate::Work,
    ) -> impl Future<Output = Result<(), ProjectCreateError>> + Send;

    fn publish(
        &self,
        stage: Self::Stage,
        id: OperationId,
        work: &ProjectCreateWork,
    ) -> impl Future<Output = Result<ProjectObservation, ProjectCreateError>> + Send;

    fn recover_published(
        &self,
        id: OperationId,
        work: &ProjectCreateWork,
    ) -> impl Future<Output = Result<Option<ProjectObservation>, ProjectCreateError>> + Send;

    fn discard(&self, id: OperationId, work: &ProjectCreateWork) -> Result<(), ProjectCreateError>;
}

#[derive(Clone)]
pub struct ProjectCreateApplication<S, A> {
    store: S,
    adapter: A,
    locks: Arc<ResourceLockCoordinator>,
    // Archive publication and its catalogue commit must be indivisible to pruning.
    template_archive_writes: Arc<tokio::sync::Mutex<()>>,
}

impl<S: ProjectCreateStore, A: ProjectCreateAdapter> ProjectCreateApplication<S, A> {
    #[must_use]
    pub fn with_locks(store: S, adapter: A, locks: Arc<ResourceLockCoordinator>) -> Self {
        Self {
            store,
            adapter,
            locks,
            template_archive_writes: Arc::default(),
        }
    }

    pub fn template_archive_write_lock(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.template_archive_writes)
    }

    pub async fn seed_builtin_templates(&self) -> Result<(), ProjectCreateError> {
        let _archive_write = self.template_archive_writes.lock().await;
        let adapter = self.adapter.clone();
        let declarations = template_io(move || adapter.builtin_templates()).await?;
        self.store
            .project_templates_seed(PrincipalId::local_owner(), declarations)
            .await
    }

    pub async fn create(
        &self,
        access: &AccessContext,
        input: ProjectCreateInput,
        key: IdempotencyKey,
    ) -> Result<ProjectCreateAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsCreate)?;
        self.create_in_destination(access, input, key, None).await
    }

    pub async fn replay_create(
        &self,
        access: &AccessContext,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> Result<Option<ProjectCreateAccepted>, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsCreate)?;
        self.store
            .project_create_replay(access.principal().clone(), fingerprint, key)
            .await
    }

    pub async fn create_bound_project(
        &self,
        access: &AccessContext,
        input: ProjectCreateInput,
        key: IdempotencyKey,
        fingerprint: String,
        expected_parent_identity: Vec<u8>,
    ) -> Result<ProjectCreateAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsCreate)?;
        self.create_in_destination(
            access,
            input,
            key,
            Some((fingerprint, expected_parent_identity)),
        )
        .await
    }

    async fn create_in_destination(
        &self,
        access: &AccessContext,
        input: ProjectCreateInput,
        key: IdempotencyKey,
        binding: Option<(String, Vec<u8>)>,
    ) -> Result<ProjectCreateAccepted, ProjectCreateError> {
        access
            .require(Permission::ProjectsCreate)
            .map_err(|cause| {
                ProjectCreateError::new(ProjectCreateErrorCode::PermissionDenied).with_source(cause)
            })?;
        crate::canonical_unity_version(&input.unity_version).map_err(|cause| {
            ProjectCreateError::new(ProjectCreateErrorCode::InvalidInput).with_source(cause)
        })?;
        if let Some(template) = &input.template {
            validate_template_reference(&template.record_id, template.revision)?;
        }
        let owner = access.principal().clone();
        let (fingerprint, expected_parent) = match binding {
            Some((fingerprint, parent)) => (fingerprint, Some(parent)),
            None => (self.adapter.fingerprint(&input)?, None),
        };
        if let Some(replayed) = self
            .store
            .project_create_replay(owner.clone(), fingerprint.clone(), key.clone())
            .await?
        {
            return Ok(replayed);
        }
        let (canonical_parent, parent_identity) = match self.adapter.prepare_destination(&input) {
            Ok(destination) => destination,
            Err(cause) => {
                // A concurrent call with the same key may have published since the first read.
                return self
                    .store
                    .project_create_replay(owner, fingerprint, key)
                    .await?
                    .ok_or(cause);
            }
        };
        if expected_parent.is_some_and(|expected| expected != parent_identity) {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::DestinationChanged,
            ));
        }
        let allow_packages = [
            Permission::PackagesRead,
            Permission::RepositoriesRead,
            Permission::PackagesManage,
        ]
        .into_iter()
        .all(|permission| access.require(permission).is_ok());
        if allow_packages
            && input.unity_version == "6000.0.67f1"
            && let Some(reference) = &input.template
        {
            let record = self
                .store
                .project_template_get(
                    crate::workflow_resource_owner(&owner),
                    reference.record_id.clone(),
                )
                .await?;
            if record.revision != reference.revision {
                return Err(ProjectCreateError::new(
                    ProjectCreateErrorCode::TemplateStale,
                ));
            }
            if !record.declaration.dependencies.is_empty()
                || !record.declaration.locked_versions.is_empty()
            {
                self.check_template_packages(&owner, &record.declaration, &input.unity_version)
                    .await?;
            }
        }
        let accepted = self
            .store
            .project_create_accept(
                ProjectCreateAcceptance {
                    owner,
                    input,
                    parent_identity,
                    canonical_parent,
                    fingerprint,
                    key,
                    allow_package_changes: allow_packages,
                },
                now_ms()?,
            )
            .await?;
        if !accepted.replayed {
            let application = self.clone();
            let id = accepted.operation_id;
            tokio::spawn(async move {
                let _ = application.run(id).await;
            });
        }
        Ok(accepted)
    }

    async fn check_template_packages(
        &self,
        owner: &PrincipalId,
        declaration: &ProjectTemplateDeclaration,
        version: &str,
    ) -> Result<(), ProjectCreateError> {
        let mut settings = self.adapter.source_settings().await?;
        let catalog = |settings| {
            self.store
                .resolver_catalog(crate::workflow_resource_owner(owner), false, settings)
        };
        let store_error = |cause| {
            ProjectCreateError::new(ProjectCreateErrorCode::StoreUnavailable).with_source(cause)
        };
        let visible = catalog(settings.clone()).await.map_err(store_error)?;
        let result = self
            .adapter
            .check_template_resolution(declaration, version, &visible);
        if result.is_err() && visible.complete && !settings.show_prerelease {
            settings.show_prerelease = true;
            let all = catalog(settings).await.map_err(store_error)?;
            if self
                .adapter
                .check_template_resolution(declaration, version, &all)
                .is_ok()
            {
                return Err(ProjectCreateError::new(
                    ProjectCreateErrorCode::PrereleasePackagesHidden,
                ));
            }
        }
        result
    }

    pub async fn list_templates(
        &self,
        access: &AccessContext,
        limit: Option<u16>,
        cursor: Option<String>,
    ) -> Result<ProjectTemplatePage, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsCreate)?;
        let limit = limit.unwrap_or(100);
        if !(1..=100).contains(&limit) {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::InvalidInput,
            ));
        }
        self.store
            .project_templates_list(
                crate::workflow_resource_owner(access.principal()),
                usize::from(limit),
                cursor,
            )
            .await
    }

    pub async fn save_template(
        &self,
        access: &AccessContext,
        source: ProjectTemplateSource,
        target: Option<ProjectTemplateRef>,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        if let Some(reference) = target.as_ref() {
            validate_template_reference(&reference.record_id, reference.revision)?;
        }
        match &source {
            ProjectTemplateSource::FrozenArchive { .. } => {
                return Err(ProjectCreateError::new(
                    ProjectCreateErrorCode::InvalidInput,
                ));
            }
            ProjectTemplateSource::File { source_file } => validate_template_path(source_file)?,
            ProjectTemplateSource::Project {
                expected_project_revision,
                id,
                name,
                ..
            } => {
                access.require(Permission::ProjectsRead).map_err(|cause| {
                    ProjectCreateError::new(ProjectCreateErrorCode::PermissionDenied)
                        .with_source(cause)
                })?;
                validate_safe_revision(*expected_project_revision)?;
                validate_template_metadata(id, name)?;
            }
            ProjectTemplateSource::Manual {
                id,
                name,
                unity_version,
                dependencies,
                base_template,
            } => {
                validate_template_metadata(id, name)?;
                validate_template_reference(&base_template.record_id, base_template.revision)?;
                crate::canonical_unity_version(unity_version).map_err(|cause| {
                    ProjectCreateError::new(ProjectCreateErrorCode::InvalidInput).with_source(cause)
                })?;
                if dependencies.len() > 128
                    || dependencies.iter().any(|entry| {
                        entry.package_id.len() > 128 || entry.version_range.len() > 1024
                    })
                {
                    return Err(ProjectCreateError::new(
                        ProjectCreateErrorCode::InvalidInput,
                    ));
                }
            }
        }
        self.start_template_job(
            access,
            ProjectTemplateJobRequest::Save { source, target },
            key,
        )
        .await
    }

    pub async fn save_verified_extension_template(
        &self,
        access: &AccessContext,
        bytes: Vec<u8>,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        let _archive_write = self.template_archive_writes.lock().await;
        let adapter = self.adapter.clone();
        let declaration = template_io(move || adapter.prepare_extension_template(&bytes)).await?;
        self.save_prepared_template(access, declaration, key).await
    }

    /// Accepts an ordinary archive prepared while the caller holds the archive write lock.
    pub async fn save_prepared_template(
        &self,
        access: &AccessContext,
        declaration: ProjectTemplateDeclaration,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        self.start_template_job(
            access,
            ProjectTemplateJobRequest::Save {
                source: ProjectTemplateSource::FrozenArchive { declaration },
                target: None,
            },
            key,
        )
        .await
    }

    pub async fn template_detail(
        &self,
        access: &AccessContext,
        id: String,
    ) -> Result<(ProjectTemplateRecord, Vec<String>), ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsCreate)?;
        validate_template_record_id(&id)?;
        let _archive_read = self.template_archive_writes.lock().await;
        let owner = crate::workflow_resource_owner(access.principal());
        let record = self.store.project_template_get(owner, id).await?;
        let adapter = self.adapter.clone();
        let declaration = record.declaration.clone();
        let attachments = template_io(move || adapter.template_attachments(&declaration)).await?;
        Ok((record, attachments))
    }

    pub async fn edit_template(
        &self,
        access: &AccessContext,
        reference: ProjectTemplateRef,
        changes: ProjectTemplateChanges,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        validate_template_reference(&reference.record_id, reference.revision)?;
        if changes.set_dependencies.len() + changes.remove_dependencies.len() > 128
            || changes.add_attachments.len() + changes.remove_attachments.len() > 128
            || (changes.name.is_none()
                && changes.set_dependencies.is_empty()
                && changes.remove_dependencies.is_empty()
                && changes.add_attachments.is_empty()
                && changes.remove_attachments.is_empty())
        {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::InvalidInput,
            ));
        }
        for attachment in &changes.add_attachments {
            validate_template_path(&attachment.source_file)?;
        }
        let request = serde_json::to_vec(&("templateEdit", &reference, &changes))
            .map_err(|_| ProjectCreateError::new(ProjectCreateErrorCode::InvalidInput))?;
        if request.len() > 48 * 1024 {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::InvalidInput,
            ));
        }
        use sha2::{Digest, Sha256};
        let fingerprint = serde_json::json!({
            "templateEditSha256": crate::encode_hex(&Sha256::digest(&request))
        })
        .to_string();
        let caller = access.principal().clone();
        let _archive_write = self.template_archive_writes.lock().await;
        if let Some(replay) = self
            .store
            .project_template_edit_replay(caller.clone(), key.clone(), fingerprint.clone())
            .await?
        {
            return Ok(replay);
        }
        let owner = crate::workflow_resource_owner(&caller);
        let record = self
            .store
            .project_template_get(owner, reference.record_id.clone())
            .await?;
        if let Some(name) = changes.name.as_deref() {
            validate_template_metadata(&record.declaration.id, name)?;
        }
        if record.locked {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::TemplateLocked,
            ));
        }
        if record.revision != reference.revision {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::TemplateStale,
            ));
        }
        let adapter = self.adapter.clone();
        let declaration =
            template_io(move || adapter.freeze_template_edit(record.declaration, changes)).await?;
        let accepted = self
            .store
            .project_template_job_accept(
                caller,
                ProjectTemplateJobRequest::Save {
                    source: ProjectTemplateSource::FrozenArchive { declaration },
                    target: Some(reference),
                },
                key,
                fingerprint,
                now_ms()?,
            )
            .await?;
        if !accepted.replayed {
            let application = self.clone();
            let id = accepted.operation_id;
            tokio::spawn(async move {
                let _ = application.run_template_job(id).await;
            });
        }
        Ok(accepted)
    }

    pub async fn export_template(
        &self,
        access: &AccessContext,
        reference: ProjectTemplateRef,
        destination_file: String,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        validate_template_reference(&reference.record_id, reference.revision)?;
        validate_template_path(&destination_file)?;
        self.start_template_job(
            access,
            ProjectTemplateJobRequest::Export {
                reference,
                destination_file,
            },
            key,
        )
        .await
    }

    async fn start_template_job(
        &self,
        access: &AccessContext,
        request: ProjectTemplateJobRequest,
        key: IdempotencyKey,
    ) -> Result<ProjectTemplateJobAccepted, ProjectCreateError> {
        let serialized = serde_json::to_vec(&request).map_err(|cause| {
            ProjectCreateError::new(ProjectCreateErrorCode::Internal).with_source(cause)
        })?;
        if serialized.len() > 48 * 1024 {
            return Err(ProjectCreateError::new(
                ProjectCreateErrorCode::InvalidInput,
            ));
        }
        let fingerprint = self.adapter.template_job_fingerprint(&request)?;
        let accepted = self
            .store
            .project_template_job_accept(
                access.principal().clone(),
                request,
                key,
                fingerprint,
                now_ms()?,
            )
            .await?;
        if !accepted.replayed {
            let application = self.clone();
            let id = accepted.operation_id;
            tokio::spawn(async move {
                let _ = application.run_template_job(id).await;
            });
        }
        Ok(accepted)
    }

    pub async fn remove_template(
        &self,
        access: &AccessContext,
        id: String,
        expected_revision: u64,
        key: IdempotencyKey,
    ) -> Result<u64, ProjectCreateError> {
        require_template_permission(access, Permission::ProjectsManage)?;
        validate_template_reference(&id, expected_revision)?;
        let revision = self
            .store
            .project_templates_remove(
                access.principal().clone(),
                id,
                expected_revision,
                key,
                now_ms()?,
            )
            .await?;
        self.prune_template_archives().await;
        Ok(revision)
    }

    async fn prune_template_archives(&self) {
        let _archive_write = self.template_archive_writes.lock().await;
        let result = async {
            // A newly accepted create/export can only pin an archive still in the catalogue.
            let referenced = self.store.project_template_archive_references().await?;
            let adapter = self.adapter.clone();
            template_io(move || adapter.prune_template_archives(&referenced)).await
        }
        .await;
        if let Err(cause) = result {
            // Catalogue changes are already committed; startup retries orphan cleanup.
            eprintln!("Could not prune unused template archives: {cause}");
        }
    }

    pub async fn recover(&self) -> Result<(), ProjectCreateError> {
        for id in self.store.project_create_pending(now_ms()?).await? {
            self.run(id).await?;
        }
        for id in self.store.project_template_job_pending(now_ms()?).await? {
            self.run_template_job(id).await?;
        }
        self.prune_template_archives().await;
        Ok(())
    }

    async fn run_template_job(&self, id: OperationId) -> Result<(), ProjectCreateError> {
        let Some(work) = self.store.project_template_job_begin(id, now_ms()?).await? else {
            self.prune_template_archives().await;
            return Ok(());
        };
        let result = if work.cancel_requested && !work.publishing {
            self.store.project_template_job_cancel(id, now_ms()?).await
        } else {
            self.run_template_work(id, work).await
        };
        if let Err(cause) = result {
            if cause.recover_on_restart || cause.code() == ProjectCreateErrorCode::StoreUnavailable
            {
                return Err(cause);
            }
            let (cause, diagnostic_id) = cause.ensure_diagnostic_id();
            crate::with_operation_log_failure(
                id,
                crate::operation_log_error(&cause, cause.path()),
                self.store.project_template_job_fail(
                    id,
                    project_create_error_name(cause.code()).to_owned(),
                    diagnostic_id,
                    cause.package_id().map(str::to_owned),
                    now_ms()?,
                ),
            )
            .await?;
        }
        self.prune_template_archives().await;
        Ok(())
    }

    async fn run_template_work(
        &self,
        id: OperationId,
        work: ProjectTemplateJobWork,
    ) -> Result<(), ProjectCreateError> {
        let adapter = self.adapter.clone();
        match work.request {
            ProjectTemplateJobRequest::Save { source, .. } => {
                let mut project_guard = None;
                let project = if let ProjectTemplateSource::Project {
                    project_id,
                    expected_project_revision,
                    ..
                } = &source
                {
                    project_guard = Some(
                        crate::await_resource(
                            &self.store,
                            id,
                            self.locks.acquire(vec![ResourceKey::Project(*project_id)]),
                        )
                        .await,
                    );
                    let record = self
                        .store
                        .project_templates_source_project(
                            crate::workflow_resource_owner(&work.owner),
                            *project_id,
                        )
                        .await?;
                    if record.revision.get() != *expected_project_revision {
                        return Err(ProjectCreateError::new(
                            ProjectCreateErrorCode::TemplateStale,
                        ));
                    }
                    Some(record)
                } else {
                    None
                };
                let _archive_write =
                    crate::await_resource(&self.store, id, self.template_archive_writes.lock())
                        .await;
                self.store.report_checkpoint(id, 10).await;
                let external = if let ProjectTemplateSource::File { source_file } = &source {
                    let source_file = source_file.clone();
                    let reader = adapter.clone();
                    template_io(move || reader.read_external_template(&source_file)).await?
                } else {
                    None
                };
                let progress = crate::Work::new(20, 90);
                let adapter = adapter.tracking(progress.clone());
                let declaration = if let Some(input) = external {
                    let owner = crate::workflow_resource_owner(&work.owner);
                    let mut base = None;
                    for base_id in &input.base_ids {
                        match self
                            .store
                            .project_template_find_content(owner.clone(), base_id.clone())
                            .await
                        {
                            Ok(record) => {
                                base = Some(record.declaration);
                                break;
                            }
                            Err(error) if error.code() == ProjectCreateErrorCode::TemplateStale => {
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    let base = base.ok_or_else(|| {
                        ProjectCreateError::new(ProjectCreateErrorCode::TemplateStale)
                    })?;
                    let mut registered_editors = Vec::new();
                    if base.id == BLANK_PROJECT_TEMPLATE_ID {
                        let mut cursor = None;
                        loop {
                            let page = self
                                .store
                                .list_installations(owner.clone(), cursor, 1_000)
                                .await
                                .map_err(|error| {
                                    ProjectCreateError::new(
                                        ProjectCreateErrorCode::StoreUnavailable,
                                    )
                                    .with_source(error)
                                })?;
                            registered_editors.extend(
                                page.installations
                                    .into_iter()
                                    .map(|installation| installation.observation.unity_version),
                            );
                            cursor = page.next_cursor;
                            if cursor.is_none() {
                                break;
                            }
                        }
                    }
                    let materialize = template_io(move || {
                        adapter.materialize_external_template(input, base, &registered_editors)
                    });
                    progress
                        .track(&self.store, id, crate::WorkUnit::Bytes, materialize)
                        .await?
                } else {
                    let prepare = template_io(move || {
                        adapter.prepare_template(source, project, work.base_declaration)
                    });
                    progress
                        .track(&self.store, id, crate::WorkUnit::Bytes, prepare)
                        .await?
                };
                let result = self
                    .store
                    .project_template_job_finish_save(id, declaration, now_ms()?)
                    .await;
                drop(project_guard);
                result
            }
            ProjectTemplateJobRequest::Export {
                destination_file, ..
            } => {
                let declaration = work
                    .export_declaration
                    .ok_or_else(|| ProjectCreateError::new(ProjectCreateErrorCode::Internal))?;
                if !self
                    .store
                    .project_template_job_publish_intent(id, now_ms()?)
                    .await?
                {
                    return self.store.project_template_job_cancel(id, now_ms()?).await;
                }
                let destination = destination_file.clone();
                let progress = crate::Work::new(5, 95);
                let adapter = adapter.tracking(progress.clone());
                let export =
                    template_io(move || adapter.export_template(&declaration, &destination, id));
                progress
                    .track(&self.store, id, crate::WorkUnit::Bytes, export)
                    .await?;
                self.store
                    .project_template_job_finish_export(id, now_ms()?)
                    .await?;
                let adapter = self.adapter.clone();
                let _ = template_io(move || adapter.finish_template_export(&destination_file, id))
                    .await;
                Ok(())
            }
        }
    }

    async fn run(&self, id: OperationId) -> Result<(), ProjectCreateError> {
        let Some(work) = self.store.project_create_begin(id, now_ms()?).await? else {
            self.prune_template_archives().await;
            return Ok(());
        };
        if let Err(cause) = self.run_work(id, work.clone()).await {
            if cause.recover_on_restart || cause.code() == ProjectCreateErrorCode::StoreUnavailable
            {
                return Err(cause);
            }
            let cause = self.adapter.discard(id, &work).err().unwrap_or(cause);
            let (cause, diagnostic_id) = cause.ensure_diagnostic_id();
            crate::with_operation_log_failure(
                id,
                crate::operation_log_error(&cause, cause.path()),
                self.store.project_create_fail(
                    id,
                    project_create_error_name(cause.code()).to_owned(),
                    diagnostic_id,
                    cause.package_id().map(str::to_owned),
                    now_ms()?,
                ),
            )
            .await?;
        }
        if work.declaration.is_some() {
            self.prune_template_archives().await;
        }
        Ok(())
    }

    async fn run_work(
        &self,
        id: OperationId,
        work: ProjectCreateWork,
    ) -> Result<(), ProjectCreateError> {
        if work.cancel_requested && !work.publishing {
            self.adapter.discard(id, &work)?;
            return self.store.project_create_cancel(id, now_ms()?).await;
        }
        let target_lock = self.adapter.target_resource(&work);
        if work.publishing {
            let _target = crate::await_resource(
                &self.store,
                id,
                self.locks.acquire(vec![target_lock.clone()]),
            )
            .await;
            if let Some(observation) = self.adapter.recover_published(id, &work).await? {
                return self
                    .store
                    .project_create_finish(id, observation, now_ms()?)
                    .await;
            }
        }
        if work.packages.is_none()
            && work.input.unity_version == "6000.0.67f1"
            && let Some(declaration) = &work.declaration
            && (!declaration.dependencies.is_empty() || !declaration.locked_versions.is_empty())
        {
            self.check_template_packages(&work.owner, declaration, &work.input.unity_version)
                .await?;
        }
        let has_packages = work.declaration.as_ref().is_some_and(|value| {
            !value.dependencies.is_empty() || !value.locked_versions.is_empty()
        });
        let end = if has_packages { 20 } else { 85 };
        let progress = crate::Work::new(0, end);
        let adapter = self.adapter.clone().tracking(progress.clone());
        let staging = template_io(move || Ok((adapter.stage(id, &work)?, work)));
        let (stage, mut work) = progress
            .track(&self.store, id, crate::WorkUnit::Bytes, staging)
            .await?;
        if work.declaration.is_none() {
            self.store.report_checkpoint(id, end).await;
        }
        if has_packages {
            if work.packages.is_none() {
                let catalog = self
                    .store
                    .resolver_catalog(
                        crate::workflow_resource_owner(&work.owner),
                        false,
                        self.adapter.source_settings().await?,
                    )
                    .await
                    .map_err(|cause| {
                        ProjectCreateError::new(ProjectCreateErrorCode::StoreUnavailable)
                            .with_source(cause)
                    })?;
                let packages = self.adapter.resolve(&stage, &work, catalog).await?;
                self.store
                    .project_create_save_packages(id, packages.clone(), now_ms()?)
                    .await?;
                work.packages = Some(packages);
            }
            if let Some(packages) = &work.packages {
                let progress = crate::Work::new(20, 85);
                let materialize = self.adapter.materialize(
                    &stage,
                    packages.clone(),
                    Arc::clone(&self.locks),
                    progress.clone(),
                );
                progress
                    .track(&self.store, id, crate::WorkUnit::Packages, materialize)
                    .await?;
            }
        }
        let _target =
            crate::await_resource(&self.store, id, self.locks.acquire(vec![target_lock])).await;
        if !self
            .store
            .project_create_publish_intent(id, now_ms()?)
            .await?
        {
            self.adapter.discard(id, &work)?;
            return self.store.project_create_cancel(id, now_ms()?).await;
        }
        let observation = self.adapter.publish(stage, id, &work).await?;
        self.store
            .project_create_finish(id, observation, now_ms()?)
            .await
    }
}

fn require_template_permission(
    access: &AccessContext,
    permission: Permission,
) -> Result<(), ProjectCreateError> {
    access.require(permission).map_err(|cause| {
        ProjectCreateError::new(ProjectCreateErrorCode::PermissionDenied).with_source(cause)
    })
}

#[must_use]
pub fn valid_project_template_id(id: &str) -> bool {
    id.len() <= 128
        && id.contains('.')
        && id.split('.').all(|part| {
            let edge = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
            part.as_bytes().first().is_some_and(edge)
                && part.as_bytes().last().is_some_and(edge)
                && part.bytes().all(|byte| edge(&byte) || byte == b'-')
        })
}

fn validate_template_record_id(id: &str) -> Result<(), ProjectCreateError> {
    if !OperationId::parse(id).is_ok_and(|parsed| parsed.to_string() == id) {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    Ok(())
}

fn validate_template_reference(id: &str, revision: u64) -> Result<(), ProjectCreateError> {
    validate_template_record_id(id)?;
    validate_safe_revision(revision)
}

fn validate_safe_revision(revision: u64) -> Result<(), ProjectCreateError> {
    if !(1..=9_007_199_254_740_991).contains(&revision) {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    Ok(())
}

fn validate_template_metadata(id: &str, name: &str) -> Result<(), ProjectCreateError> {
    if !valid_project_template_id(id)
        || name.trim().is_empty()
        || name.len() > 128
        || name.chars().any(char::is_control)
    {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    Ok(())
}

fn validate_template_path(path: &str) -> Result<(), ProjectCreateError> {
    if path.is_empty() || path.len() > 32_768 || path.contains('\0') {
        return Err(ProjectCreateError::new(
            ProjectCreateErrorCode::InvalidInput,
        ));
    }
    Ok(())
}

async fn template_io<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ProjectCreateError> + Send + 'static,
) -> Result<T, ProjectCreateError> {
    tokio::task::spawn_blocking(work).await.map_err(|cause| {
        ProjectCreateError::new(ProjectCreateErrorCode::Internal).with_source(cause)
    })?
}

fn now_ms() -> Result<u64, ProjectCreateError> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|cause| {
            ProjectCreateError::new(ProjectCreateErrorCode::Internal).with_source(cause)
        })?;
    u64::try_from(duration.as_millis()).map_err(|cause| {
        ProjectCreateError::new(ProjectCreateErrorCode::Internal).with_source(cause)
    })
}
