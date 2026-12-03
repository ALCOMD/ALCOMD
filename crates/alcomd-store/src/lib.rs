//! SQLite persistence adapter for the M2 state/Operation vertical slice.
//!
//! One dedicated worker thread owns the only SQLite connection. Async callers
//! submit bounded commands and never run synchronous SQLite work on Tokio.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use alcomd_application::{
    ApplyPlanOutcome, BackupArchiveEvidence, BackupCreateOptions, BackupCreateOutcome,
    BackupCreateRequest, BackupOperationRecord, BackupPhase, BackupRestoreInput,
    BackupRestoreOperationRecord, BackupRestorePhase, BackupRestoreRequest, CheckClassification,
    CreateOperationOutcome, EventCommitWatermark, EventPage, ExtensionApplyOutcome,
    ExtensionDataValue, ExtensionDataWriteResult, ExtensionFilesystemJournalEntry,
    ExtensionGrantMutation, ExtensionGrantRecord, ExtensionInstallPlanDraft,
    ExtensionInstanceLease, ExtensionPlanRecord, ExtensionRecord, ExtensionUninstallPlanDraft,
    FilesystemJournalEntry, IdempotencyKey, M3Error, M3RegistryStore, M4Error, M4Store,
    M5BackupError, M5BackupStore, M5UnityError, M5UnityStore, M6Error, M6Store, M7CopyError,
    M7CopyStore, M7DeleteError, M7DeleteStore, M7UnityMigrationError, M7UnityMigrationStore,
    OperationCursor, OperationId, OperationPage, OperationRecord, PackageApplyCompletion,
    PackageCursor, PackagePage, PackagePlanDraft, PackagePlanRecord, PlanId, PrincipalId,
    ProjectCopyApplyOutcome, ProjectCopyInventoryEvidence, ProjectCopyOperationRecord,
    ProjectCopyPhase, ProjectCopyPlanDraft, ProjectCopyPlanOutcome, ProjectCopyPlanRecord,
    ProjectDeleteApplyOutcome, ProjectDeleteFilesystemEvidence, ProjectDeleteOperationRecord,
    ProjectDeletePhase, ProjectDeletePlanDraft, ProjectDeletePlanOutcome, ProjectDeletePlanRecord,
    ProjectId, ProjectObservation, ProjectPage, ProjectRecord, ProjectUnityLaunchConfig,
    PublishedProjectCopy, RegistryCursor, RepositoryArchivePinStore, RepositoryId,
    RepositoryObservation, RepositoryPackageSourcePin, RepositoryPage, RepositoryRecord,
    RepositoryValidators, ResolverCatalog, RestoredProject, Revision, StateCheckResult, StateStore,
    StoreError, SyncWrite, UnityInstallationCursor, UnityInstallationId,
    UnityInstallationObservation, UnityInstallationPage, UnityInstallationRecord, UnityLaunchId,
    UnityLaunchRecord, UnityLaunchState, UnityMigrationApplyOutcome, UnityMigrationEvidence,
    UnityMigrationOperationRecord, UnityMigrationPhase, UnityMigrationPlanDraft,
    UnityMigrationPlanOutcome, UnityMigrationPlanRecord, UnregisterResult, UserPackageCursor,
    UserPackageError, UserPackageErrorCode, UserPackageId, UserPackagePage, UserPackageRecord,
    UserPackageRemoveResult, UserPackageSnapshot, UserPackageStore, UserPackageWriteResult,
};
use alcomd_application::{ProjectRefreshItem, ProjectRefreshProgress, ProjectRefreshStore};
use tokio::sync::{OwnedRwLockReadGuard, RwLock, mpsc, oneshot, watch};

impl ProjectRefreshStore for StateStoreHandle {
    async fn read_project_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
    ) -> Result<Option<ProjectRefreshProgress>, M3Error> {
        self.request_m3(move |connection| m3::read_project_refresh(connection, &caller, &key))
            .await
    }

    async fn record_project_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        progress: ProjectRefreshProgress,
        item: Option<ProjectRefreshItem>,
        now_ms: u64,
    ) -> Result<ProjectRefreshProgress, M3Error> {
        self.request_m3(move |connection| {
            m3::record_project_refresh(connection, &caller, &key, progress, item, now_ms)
        })
        .await
    }

    async fn register_project_from_refresh(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        observation: ProjectObservation,
        now_ms: u64,
    ) -> Result<(), M3Error> {
        self.request_m3(move |connection| {
            m3::register_project_from_refresh(connection, &caller, &key, observation, now_ms)
        })
        .await
    }
}

#[cfg(test)]
mod events_sources_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod idle_shutdown_tests;

mod client_requests;
mod config;
mod m3;
mod m4;
mod m5;
mod m5_backup;
mod m5_backup_restore;
mod m6;
mod m6_resources;
mod m7_candidates;
mod m7_copy;
mod m7_delete;
mod m7_unity_migration;
mod m7_user_packages;
pub use m6_resources::OrdinaryResourceAction;
mod m8_management;
mod m8_mcp;
mod m8_oauth;
mod m8_packages;
mod m8_tools;
mod m8_workflows;
pub use m8_packages::{
    DelegatedPackageCatalog, DelegatedPackageSource, DelegatedSourceAvailability,
};
mod desktop;
mod external_write;
mod native_client_registrations;
mod operation_logs;
mod project_create;
mod project_template_jobs;
mod project_templates;
mod sqlite;

pub use config::{FileConfigStore, preflight_config};
pub use sqlite::preflight_state_database;

/// Stable crate identifier used by repository checks.
pub const CRATE_NAME: &str = "alcomd-store";

/// Current supported SQLite data schema.
pub const CURRENT_DATA_SCHEMA: u32 = 1;

fn is_regular_state_file(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    metadata.is_file()
}

/// Safe state-store initialization failure.
#[derive(Debug)]
pub enum StoreOpenError {
    /// The database uses an unsupported schema and was not modified.
    UnsupportedDataSchema {
        /// Version read before any initialization pragma or migration.
        found: u32,
        /// The version supported by this binary.
        supported: u32,
    },
    /// The worker thread could not be started or initialized.
    Unavailable,
}

impl fmt::Display for StoreOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedDataSchema { found, supported } => write!(
                formatter,
                "state data schema {found} differs from supported schema {supported}"
            ),
            Self::Unavailable => formatter.write_str("state store initialization failed"),
        }
    }
}

impl std::error::Error for StoreOpenError {}

/// Cloneable async handle to the dedicated SQLite worker.
#[derive(Clone, Debug)]
pub struct StateStoreHandle {
    inner: Arc<StoreInner>,
}

#[derive(Debug)]
struct StoreInner {
    commands: Mutex<Option<mpsc::Sender<Command>>>,
    worker: Option<thread::JoinHandle<()>>,
    event_commits: watch::Receiver<EventCommitWatermark>,
    extension_authority: Arc<RwLock<()>>,
}

impl Drop for StoreInner {
    fn drop(&mut self) {
        let commands = match self.commands.get_mut() {
            Ok(commands) => commands,
            Err(poisoned) => poisoned.into_inner(),
        };
        commands.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl StateStoreHandle {
    /// Read or seed a verified installed namespace before the extension has run.
    /// Offline native import may insert a missing value or reuse identical bytes.
    pub async fn initialization_extension_value(
        &self,
        extension_id: String,
        package_digest: [u8; 32],
        key: String,
        seed: Option<(Vec<u8>, u64)>,
    ) -> Result<Option<Vec<u8>>, M6Error> {
        self.request_worker(
            move |connection| {
                m6::initialization_extension_value(
                    connection,
                    &extension_id,
                    package_digest,
                    &key,
                    seed.as_ref().map(|(value, now)| (value.as_slice(), *now)),
                )
            },
            m6::unavailable,
        )
        .await
    }

    /// Holds the current grant through bounded side effects, ordered against durable revocation.
    pub async fn authorize_background_integration(
        &self,
        lease: ExtensionInstanceLease,
        target_scope: Option<String>,
    ) -> Result<OwnedRwLockReadGuard<()>, M6Error> {
        let guard = Arc::clone(&self.inner.extension_authority)
            .read_owned()
            .await;
        self.request_worker(
            move |connection| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .and_then(|duration| u64::try_from(duration.as_millis()).ok())
                    .ok_or_else(m6::unavailable)?;
                m6::require_background_integration_grant(
                    connection,
                    &lease,
                    target_scope.as_deref(),
                    now,
                )
            },
            m6::unavailable,
        )
        .await?;
        Ok(guard)
    }
    /// Initializes or reopens the current database and starts the single SQLite worker.
    pub fn open(path: PathBuf) -> Result<Self, StoreOpenError> {
        let (commands, receiver) = mpsc::channel(128);
        let (commits, event_commits) = watch::channel(EventCommitWatermark {
            instance_id: uuid::Uuid::new_v4().to_string(),
            sequence: 0,
            resources_revision: 0,
            available: false,
            ..EventCommitWatermark::default()
        });
        let (ready_sender, ready_receiver) = std::sync::mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("alcomd-state-store".to_owned())
            .spawn(move || match sqlite::initialize_connection(&path) {
                Ok(connection) => {
                    if publish_event_watermark(&connection, &commits, false).is_err() {
                        let _ = ready_sender.send(Err(StoreOpenError::Unavailable));
                        return;
                    }
                    let _ = ready_sender.send(Ok(()));
                    run_worker(connection, receiver, commits);
                }
                Err(error) => {
                    let _ = ready_sender.send(Err(error));
                }
            })
            .map_err(|_| StoreOpenError::Unavailable)?;
        ready_receiver
            .recv()
            .map_err(|_| StoreOpenError::Unavailable)??;
        Ok(Self {
            inner: Arc::new(StoreInner {
                commands: Mutex::new(Some(commands)),
                worker: Some(worker),
                event_commits,
                extension_authority: Arc::default(),
            }),
        })
    }

    async fn request<T>(
        &self,
        create: impl FnOnce(oneshot::Sender<Result<T, StoreError>>) -> Command,
    ) -> Result<T, StoreError> {
        let (sender, receiver) = oneshot::channel();
        let commands = self
            .inner
            .commands
            .lock()
            .map_err(|_| sqlite::unavailable())?
            .as_ref()
            .cloned()
            .ok_or_else(sqlite::unavailable)?;
        commands
            .send(Command::WithLogContext(
                alcomd_application::log_write_context(),
                alcomd_application::tool_invocation().map(Box::new),
                Box::new(create(sender)),
            ))
            .await
            .map_err(|_| sqlite::unavailable())?;
        receiver.await.map_err(|_| sqlite::unavailable())?
    }

    async fn request_m3<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<T, M3Error> + Send + 'static,
    ) -> Result<T, M3Error> {
        self.request_worker(work, m3::unavailable).await
    }

    async fn request_worker<T: Send + 'static, E: Send + 'static>(
        &self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<T, E> + Send + 'static,
        unavailable: impl Fn() -> E,
    ) -> Result<T, E> {
        let (reply, response) = oneshot::channel();
        let commands = self
            .inner
            .commands
            .lock()
            .map_err(|_| unavailable())?
            .as_ref()
            .cloned()
            .ok_or_else(&unavailable)?;
        let log_context = alcomd_application::log_write_context();
        let tool_context = alcomd_application::tool_invocation();
        let workflow_context = alcomd_application::workflow_authentication();
        let resource_context = m6_resources::current_action();
        commands
            .send(Command::M3(Box::new(move |connection| {
                let _log = operation_logs::ContextGuard::install(log_context);
                let _tool = m8_tools::ContextGuard::install(tool_context);
                let _workflow = m8_workflows::ContextGuard::install(workflow_context);
                let _resource = m6_resources::ContextGuard::install(resource_context);
                let _ = reply.send(work(connection));
                false
            })))
            .await
            .map_err(|_| unavailable())?;
        response.await.map_err(|_| unavailable())?
    }

    /// Reports committed extension changes even when the command caller left.
    async fn request_extension_write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut rusqlite::Connection) -> Result<(T, bool), M6Error> + Send + 'static,
    ) -> Result<T, M6Error> {
        let authority = Arc::clone(&self.inner.extension_authority)
            .write_owned()
            .await;
        let (reply, response) = oneshot::channel();
        let commands = self
            .inner
            .commands
            .lock()
            .map_err(|_| m6::unavailable())?
            .as_ref()
            .cloned()
            .ok_or_else(m6::unavailable)?;
        let log_context = alcomd_application::log_write_context();
        let tool_context = alcomd_application::tool_invocation();
        commands
            .send(Command::M3(Box::new(move |connection| {
                let _authority = authority;
                let _log = operation_logs::ContextGuard::install(log_context);
                let _tool = m8_tools::ContextGuard::install(tool_context);
                let (result, changed) = match work(connection) {
                    Ok((value, changed)) => (Ok(value), changed),
                    Err(error) => (Err(error), false),
                };
                let _ = reply.send(result);
                changed
            })))
            .await
            .map_err(|_| m6::unavailable())?;
        response.await.map_err(|_| m6::unavailable())?
    }
}

impl alcomd_application::RepositoryListStore for StateStoreHandle {
    async fn repository_list_snapshot(
        &self,
        caller: PrincipalId,
    ) -> Result<alcomd_application::RepositoryListSnapshot, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| access.read(connection, m3::repository_list_snapshot))
            .await
    }
    async fn apply_repository_list_metadata(
        &self,
        caller: PrincipalId,
        expected_order: String,
        changes: Vec<alcomd_application::RepositoryListMetadata>,
        now_ms: u64,
    ) -> Result<(), M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::apply_repository_list_metadata(
                connection,
                &access,
                &expected_order,
                changes,
                now_ms,
            )
        })
        .await
    }
}

impl alcomd_application::RepositoryImportReceipts for StateStoreHandle {
    async fn repository_import_receipt(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        fingerprint: String,
    ) -> Result<Option<alcomd_application::RepositoryImportReceipt>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |db| m3::repository_import_receipt(db, &access, &key, &fingerprint))
            .await
    }

    async fn save_repository_import_receipt(
        &self,
        caller: PrincipalId,
        key: IdempotencyKey,
        fingerprint: String,
        receipt: alcomd_application::RepositoryImportReceipt,
        now_ms: u64,
    ) -> Result<(), M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |db| {
            m3::save_repository_import_receipt(db, &access, &key, &fingerprint, receipt, now_ms)
        })
        .await
    }
}

impl M3RegistryStore for StateStoreHandle {
    async fn replay_repository_write(
        &self,
        caller: PrincipalId,
        request: alcomd_application::RepositoryWriteRequest,
        key: IdempotencyKey,
    ) -> Result<Option<SyncWrite<RepositoryRecord>>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |db| m3::replay_repository_write(db, &access, request, &key))
            .await
    }

    async fn list_oauth_projects(
        &self,
        principal: PrincipalId,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
        guard: alcomd_application::OAuthAccessGuard,
    ) -> Result<ProjectPage, M3Error> {
        self.request_m3(move |db| {
            m8_mcp::authorized_projects(db, &principal, cursor, limit, Some(&guard))
        })
        .await
    }
    async fn register_project(
        &self,
        caller: PrincipalId,
        observation: ProjectObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        self.request_m3(move |connection| {
            m3::register_project(connection, &caller, observation, &key, now_ms)
        })
        .await
    }

    async fn replay_project_registration(
        &self,
        caller: PrincipalId,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> Result<Option<SyncWrite<ProjectRecord>>, M3Error> {
        self.request_m3(move |db| m3::replay_project_registration(db, &caller, &fingerprint, &key))
            .await
    }

    async fn register_project_receipt(
        &self,
        caller: PrincipalId,
        observation: ProjectObservation,
        fingerprint: String,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        self.request_m3(move |db| {
            m3::register_project_receipt(db, &caller, observation, &fingerprint, &key, now_ms)
        })
        .await
    }

    async fn get_project(
        &self,
        caller: PrincipalId,
        id: ProjectId,
    ) -> Result<ProjectRecord, M3Error> {
        self.request_m3(move |connection| m3::get_project_for_caller(connection, &caller, id))
            .await
    }

    async fn list_projects(
        &self,
        owner: PrincipalId,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
    ) -> Result<ProjectPage, M3Error> {
        self.request_m3(move |connection| {
            m8_mcp::authorized_projects(connection, &owner, cursor, limit, None)
        })
        .await
    }

    async fn list_project_view(
        &self,
        access: alcomd_application::AccessContext,
        cursor: Option<RegistryCursor<ProjectId>>,
        limit: u32,
        view: alcomd_application::ProjectListView,
        expected_sequence: Option<u64>,
    ) -> Result<alcomd_application::ProjectViewPage, M3Error> {
        let authentication = alcomd_application::workflow_authentication();
        self.request_m3(move |connection| {
            m3::list_project_view(
                connection,
                &access,
                authentication.as_ref(),
                cursor,
                limit,
                &view,
                expected_sequence,
            )
        })
        .await
    }

    async fn replay_project_vpm_initialization(
        &self,
        caller: PrincipalId,
        id: ProjectId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<Option<SyncWrite<ProjectRecord>>, M3Error> {
        self.request_m3(move |connection| {
            m3::replay_project_vpm_initialization(connection, &caller, id, expected, &key)
        })
        .await
    }

    async fn commit_project_vpm_initialization(
        &self,
        caller: PrincipalId,
        id: ProjectId,
        expected: Revision,
        observation: ProjectObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        self.request_m3(move |connection| {
            m3::commit_project_vpm_initialization(
                connection,
                &caller,
                id,
                expected,
                observation,
                &key,
                now_ms,
            )
        })
        .await
    }

    async fn set_project_favorite(
        &self,
        caller: PrincipalId,
        id: ProjectId,
        favorite: bool,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<ProjectRecord>, M3Error> {
        self.request_m3(move |connection| {
            m3::set_project_favorite(connection, &caller, id, favorite, expected, &key, now_ms)
        })
        .await
    }

    async fn unregister_project(
        &self,
        caller: PrincipalId,
        id: ProjectId,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UnregisterResult<ProjectId>, M3Error> {
        self.request_m3(move |connection| {
            m3::unregister_project(connection, &caller, id, expected, &key, now_ms)
        })
        .await
    }

    async fn register_repository(
        &self,
        caller: PrincipalId,
        registration: impl Into<alcomd_application::RepositoryRegistration> + Send,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        let registration = registration.into();
        self.request_m3(move |connection| {
            m3::register_repository(connection, &access, registration, None, &key, now_ms)
        })
        .await
    }

    async fn register_repository_authenticated(
        &self,
        caller: PrincipalId,
        registration: impl Into<alcomd_application::RepositoryRegistration> + Send,
        reference: String,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        let registration = registration.into();
        self.request_m3(move |connection| {
            m3::register_repository(
                connection,
                &access,
                registration,
                Some(&reference),
                &key,
                now_ms,
            )
        })
        .await
    }

    async fn repository_credential_reference(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
    ) -> Result<Option<String>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            access.read(connection, |db, owner| {
                m3::credential_reference(db, owner, id)
            })
        })
        .await
    }

    async fn queue_repository_credential_cleanup(&self, reference: String) -> Result<(), M3Error> {
        self.request_m3(move |connection| m3::queue_credential_cleanup(connection, &reference))
            .await
    }

    async fn finish_repository_credential_cleanup(&self, reference: String) -> Result<(), M3Error> {
        self.request_m3(move |connection| m3::finish_credential_cleanup(connection, &reference))
            .await
    }

    async fn pending_repository_credential_cleanup(&self) -> Result<Vec<String>, M3Error> {
        self.request_m3(move |connection| m3::pending_credential_cleanup(connection))
            .await
    }

    async fn set_repository_credential_reference(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        reference: Option<String>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::set_credential_reference(
                connection,
                &access,
                id,
                expected,
                reference.as_deref(),
                &key,
                now_ms,
            )
        })
        .await
    }

    async fn get_repository(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
    ) -> Result<RepositoryRecord, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            access.read(connection, |db, owner| m3::get_repository(db, owner, id))
        })
        .await
    }

    async fn set_repository_display_name(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        display_name: Option<String>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<RepositoryRecord>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::set_repository_display_name(
                connection,
                &access,
                id,
                expected,
                display_name,
                &key,
                now_ms,
            )
        })
        .await
    }

    async fn move_repository(
        &self,
        caller: PrincipalId,
        movement: alcomd_application::RepositoryMove,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<alcomd_application::RepositoryMoveResult, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::move_repository(connection, &access, movement, &key, now_ms)
        })
        .await
    }

    async fn list_repositories(
        &self,
        caller: PrincipalId,
        cursor: Option<alcomd_application::RepositoryCursor>,
        limit: u32,
    ) -> Result<RepositoryPage, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            access.read(connection, |db, owner| {
                m3::list_repositories(db, owner, cursor, limit)
            })
        })
        .await
    }

    async fn list_repository_packages(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        cursor: Option<PackageCursor>,
        limit: u32,
    ) -> Result<PackagePage, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            access.read(connection, |db, owner| {
                m3::list_repository_packages(db, owner, id, cursor, limit)
            })
        })
        .await
    }

    async fn replay_repository_refresh(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
    ) -> Result<Option<SyncWrite<alcomd_application::RepositoryRefreshReceipt>>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |db| m3::replay_repository_refresh(db, &access, id, expected, &key))
            .await
    }

    async fn refresh_repository(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        observation: RepositoryObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<alcomd_application::RepositoryRefreshReceipt>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::refresh_repository(connection, &access, id, expected, observation, &key, now_ms)
        })
        .await
    }

    async fn update_repository_validators(
        &self,
        owner: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        validators: RepositoryValidators,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<SyncWrite<alcomd_application::RepositoryRefreshReceipt>, M3Error> {
        let access = m3::RepositoryAccess::new(owner)?;
        self.request_m3(move |connection| {
            m3::update_repository_validators(
                connection, &access, id, expected, validators, &key, now_ms,
            )
        })
        .await
    }

    async fn unregister_repository(
        &self,
        caller: PrincipalId,
        id: RepositoryId,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UnregisterResult<RepositoryId>, M3Error> {
        let access = m3::RepositoryAccess::new(caller)?;
        self.request_m3(move |connection| {
            m3::unregister_repository(connection, &access, id, expected, &key, now_ms)
        })
        .await
    }
}

impl alcomd_application::CandidateStore for StateStoreHandle {
    async fn candidate_authority(
        &self,
        owner: PrincipalId,
        project: ProjectId,
        settings: alcomd_application::ConfigPackageSettings,
    ) -> Result<alcomd_application::CandidateStoreAuthority, alcomd_application::CandidateQueryError>
    {
        self.request_worker(
            move |connection| m7_candidates::authority(connection, &owner, project, &settings),
            || alcomd_application::CandidateQueryError::Unavailable,
        )
        .await
    }

    async fn candidate_snapshot(
        &self,
        owner: PrincipalId,
        project: ProjectId,
        package_ids: Option<Vec<String>>,
        settings: alcomd_application::ConfigPackageSettings,
    ) -> Result<alcomd_application::CandidateStoreSnapshot, alcomd_application::CandidateQueryError>
    {
        self.request_worker(
            move |connection| {
                m7_candidates::snapshot(connection, &owner, project, package_ids, &settings)
            },
            || alcomd_application::CandidateQueryError::Unavailable,
        )
        .await
    }
}

impl RepositoryArchivePinStore for StateStoreHandle {
    async fn pin_repository_archive(
        &self,
        owner: PrincipalId,
        pin: RepositoryPackageSourcePin,
    ) -> Result<(), M4Error> {
        self.request_worker(
            move |connection| m4::pin_repository_archive(connection, &owner, &pin),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }
}

impl M4Store for StateStoreHandle {
    async fn get_package_operation_project(
        &self,
        operation_id: OperationId,
    ) -> Result<ProjectRecord, M4Error> {
        self.request_worker(
            move |connection| m4::operation_project(connection, operation_id),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }
    async fn resolver_catalog(
        &self,
        owner: PrincipalId,
        include_user_packages: bool,
        settings: alcomd_application::ConfigPackageSettings,
    ) -> Result<ResolverCatalog, M4Error> {
        self.request_worker(
            move |connection| {
                m4::resolver_catalog(connection, &owner, include_user_packages, &settings)
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn create_package_plan(
        &self,
        owner: PrincipalId,
        draft: PackagePlanDraft,
        created_at_ms: u64,
    ) -> Result<PackagePlanRecord, M4Error> {
        self.request_worker(
            move |connection| m4::create_package_plan(connection, &owner, draft, created_at_ms),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn create_delegated_package_plan(
        &self,
        owner: PrincipalId,
        authentication: alcomd_application::ToolAuthentication,
        draft: PackagePlanDraft,
        created_at_ms: u64,
    ) -> Result<PackagePlanRecord, M4Error> {
        self.request_worker(
            move |connection| {
                m4::create_package_plan_inner(
                    connection,
                    &owner,
                    draft,
                    created_at_ms,
                    Some(&authentication),
                )
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn get_package_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
    ) -> Result<PackagePlanRecord, M4Error> {
        self.request_worker(
            move |connection| m4::get_package_plan(connection, &owner, plan_id),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn accept_package_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
    ) -> Result<ApplyPlanOutcome, M4Error> {
        self.request_worker(
            move |connection| {
                m4::accept_package_plan(
                    connection,
                    &owner,
                    plan_id,
                    expected_revision,
                    &idempotency_key,
                    created_at_ms,
                )
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn accept_package_plan_with_oauth(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
        guard: Option<alcomd_application::OAuthAccessGuard>,
    ) -> Result<ApplyPlanOutcome, M4Error> {
        self.request_worker(
            move |db| {
                m4::accept_package_plan_with_oauth(
                    db,
                    &owner,
                    plan_id,
                    expected_revision,
                    &idempotency_key,
                    created_at_ms,
                    guard.as_ref(),
                )
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn accept_delegated_package_plan(
        &self,
        owner: PrincipalId,
        authentication: alcomd_application::ToolAuthentication,
        plan_id: PlanId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
    ) -> Result<ApplyPlanOutcome, M4Error> {
        self.request_worker(
            move |db| {
                m4::accept_package_plan_inner(
                    db,
                    &owner,
                    plan_id,
                    expected_revision,
                    &idempotency_key,
                    created_at_ms,
                    None,
                    Some(&authentication),
                )
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn append_filesystem_journal(
        &self,
        entry: FilesystemJournalEntry,
    ) -> Result<(), M4Error> {
        self.request_worker(
            move |connection| m4::append_filesystem_journal(connection, entry),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn next_filesystem_journal_step(
        &self,
        operation_id: OperationId,
    ) -> Result<u64, M4Error> {
        self.request_worker(
            move |connection| m4::next_filesystem_journal_step(connection, operation_id),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn begin_package_apply(
        &self,
        operation_id: OperationId,
        updated_at_ms: u64,
    ) -> Result<PackagePlanRecord, M4Error> {
        self.request_worker(
            move |connection| m4::begin_package_apply(connection, operation_id, updated_at_ms),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn complete_package_apply(
        &self,
        operation_id: OperationId,
        completion: PackageApplyCompletion,
        completed_at_ms: u64,
    ) -> Result<(), M4Error> {
        self.request_worker(
            move |connection| {
                m4::complete_package_apply(connection, operation_id, completion, completed_at_ms)
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn fail_package_apply(
        &self,
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
    ) -> Result<(), M4Error> {
        self.request_worker(
            move |connection| {
                m4::fail_package_apply(
                    connection,
                    operation_id,
                    &error_code,
                    &diagnostic_id,
                    completed_at_ms,
                )
            },
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn recover_package_operations(
        &self,
        recovered_at_ms: u64,
    ) -> Result<Vec<OperationId>, M4Error> {
        self.request_worker(
            move |connection| m4::recover_package_operations(connection, recovered_at_ms),
            || M4Error::new(alcomd_application::M4ErrorCode::StoreUnavailable),
        )
        .await
    }
}

impl UserPackageStore for StateStoreHandle {
    async fn replay_user_package_enroll(
        &self,
        caller: PrincipalId,
        source_path: String,
        key: IdempotencyKey,
    ) -> Result<Option<UserPackageWriteResult>, UserPackageError> {
        self.request_worker(
            move |connection| {
                m7_user_packages::replay_enroll(connection, &caller, &source_path, &key)
            },
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn replay_user_package_refresh(
        &self,
        caller: PrincipalId,
        user_package_id: UserPackageId,
        expected_revision: Revision,
        key: IdempotencyKey,
    ) -> Result<Option<UserPackageWriteResult>, UserPackageError> {
        self.request_worker(
            move |connection| {
                m7_user_packages::replay_refresh(
                    connection,
                    &caller,
                    user_package_id,
                    expected_revision,
                    &key,
                )
            },
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn list_user_packages(
        &self,
        caller: PrincipalId,
        cursor: Option<UserPackageCursor>,
        limit: u32,
    ) -> Result<UserPackagePage, UserPackageError> {
        self.request_worker(
            move |connection| m7_user_packages::list(connection, &caller, cursor, limit),
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn get_user_package(
        &self,
        caller: PrincipalId,
        user_package_id: UserPackageId,
    ) -> Result<UserPackageRecord, UserPackageError> {
        self.request_worker(
            move |connection| m7_user_packages::get(connection, &caller, user_package_id),
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn enroll_user_package(
        &self,
        caller: PrincipalId,
        snapshot: UserPackageSnapshot,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UserPackageWriteResult, UserPackageError> {
        self.request_worker(
            move |connection| m7_user_packages::enroll(connection, &caller, snapshot, &key, now_ms),
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn refresh_user_package(
        &self,
        caller: PrincipalId,
        user_package_id: UserPackageId,
        expected_revision: Revision,
        snapshot: UserPackageSnapshot,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UserPackageWriteResult, UserPackageError> {
        self.request_worker(
            move |connection| {
                m7_user_packages::refresh(
                    connection,
                    &caller,
                    user_package_id,
                    expected_revision,
                    snapshot,
                    &key,
                    now_ms,
                )
            },
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }

    async fn remove_user_package(
        &self,
        caller: PrincipalId,
        user_package_id: UserPackageId,
        expected_revision: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UserPackageRemoveResult, UserPackageError> {
        self.request_worker(
            move |connection| {
                m7_user_packages::remove(
                    connection,
                    &caller,
                    user_package_id,
                    expected_revision,
                    &key,
                    now_ms,
                )
            },
            || UserPackageError::new(UserPackageErrorCode::StoreUnavailable),
        )
        .await
    }
}

impl M6Store for StateStoreHandle {
    async fn list_extensions(
        &self,
        owner: PrincipalId,
        cursor: Option<alcomd_application::ExtensionCursor>,
        limit: u32,
    ) -> Result<alcomd_application::ExtensionPage, M6Error> {
        self.request_worker(
            move |connection| m6::list_extensions(connection, &owner, cursor.as_ref(), limit),
            m6::unavailable,
        )
        .await
    }

    async fn get_extension(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_worker(
            move |connection| m6::get_extension(connection, &owner, &extension_id),
            m6::unavailable,
        )
        .await
    }

    async fn list_permissions(
        &self,
        owner: PrincipalId,
        extension_id: String,
        cursor: Option<alcomd_application::ExtensionPermissionsCursor>,
        limit: u32,
    ) -> Result<alcomd_application::ExtensionPermissionsPage, M6Error> {
        self.request_worker(
            move |connection| {
                m6::list_permissions(connection, &owner, &extension_id, cursor.as_ref(), limit)
            },
            m6::unavailable,
        )
        .await
    }

    async fn live_package_locator(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<String, M6Error> {
        self.request_worker(
            move |connection| m6::live_package_locator(connection, &owner, &extension_id),
            m6::unavailable,
        )
        .await
    }

    async fn has_background_authority(
        &self,
        owner: PrincipalId,
        extension_id: String,
    ) -> Result<bool, M6Error> {
        self.request_worker(
            move |connection| m6::has_background_authority(connection, &owner, &extension_id),
            m6::unavailable,
        )
        .await
    }

    async fn has_scoped_background_work(
        &self,
        daemon_epoch: String,
        now_ms: u64,
    ) -> Result<bool, M6Error> {
        self.request_worker(
            move |connection| m6::has_scoped_background_work(connection, &daemon_epoch, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn create_install_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionInstallPlanDraft,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(
            move |connection| m6::create_install_plan(connection, &owner, draft, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn create_uninstall_plan(
        &self,
        owner: PrincipalId,
        draft: ExtensionUninstallPlanDraft,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(
            move |connection| m6::create_uninstall_plan(connection, &owner, draft, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn accept_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        consent: Option<alcomd_application::ExtensionInstallConsent>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ExtensionApplyOutcome, M6Error> {
        self.request_worker(
            move |connection| m6::accept_plan(connection, &owner, plan_id, consent, &key, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn installation_source(
        &self,
        owner: PrincipalId,
        expected: ExtensionRecord,
    ) -> Result<Option<alcomd_application::ExtensionInstallationSource>, M6Error> {
        self.request_worker(
            move |connection| m6::installation_source(connection, &owner, &expected),
            m6::unavailable,
        )
        .await
    }
    async fn get_plan(&self, plan_id: PlanId) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_worker(
            move |connection| m6::get_plan(connection, plan_id),
            m6::unavailable,
        )
        .await
    }

    async fn begin_apply(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<ExtensionPlanRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::begin_apply(connection, operation_id, now_ms)
        })
        .await
    }

    async fn append_filesystem_journal(
        &self,
        entry: ExtensionFilesystemJournalEntry,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |connection| m6::append_filesystem_journal(connection, entry),
            m6::unavailable,
        )
        .await
    }

    async fn next_filesystem_journal_step(
        &self,
        operation_id: OperationId,
    ) -> Result<u64, M6Error> {
        self.request_worker(
            move |connection| m6::next_filesystem_journal_step(connection, operation_id),
            m6::unavailable,
        )
        .await
    }

    async fn filesystem_journal_has_phase(
        &self,
        operation_id: OperationId,
        phase: alcomd_application::ExtensionJournalPhase,
    ) -> Result<bool, M6Error> {
        self.request_worker(
            move |connection| m6::filesystem_journal_has_phase(connection, operation_id, phase),
            m6::unavailable,
        )
        .await
    }

    async fn recover_operations(&self, now_ms: u64) -> Result<Vec<OperationId>, M6Error> {
        self.request_worker(
            move |connection| m6::recover_operations(connection, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn finish_install(
        &self,
        operation_id: OperationId,
        live_locator: String,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |connection| m6::finish_install(connection, operation_id, &live_locator, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn finish_uninstall(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |connection| m6::finish_uninstall(connection, operation_id, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn complete_operation(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |connection| m6::complete_operation(connection, operation_id, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn fail_operation(
        &self,
        operation_id: OperationId,
        code: alcomd_application::M6ErrorCode,
        diagnostic_id: String,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_worker(
            move |connection| {
                m6::fail_operation(connection, operation_id, code, diagnostic_id, now_ms)
            },
            m6::unavailable,
        )
        .await
    }

    async fn enable(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::set_desired(
                connection,
                &owner,
                &extension_id,
                expected,
                &key,
                true,
                now_ms,
                None,
                None,
            )
        })
        .await
    }

    async fn enable_consented(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
        activation: alcomd_application::VerifiedExtensionActivation,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::set_desired(
                connection,
                &owner,
                &extension_id,
                expected,
                &key,
                true,
                now_ms,
                Some(activation),
                None,
            )
        })
        .await
    }

    async fn enable_resources(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
        evidence: alcomd_application::ExtensionEnableEvidence,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::set_desired(
                connection,
                &owner,
                &extension_id,
                expected,
                &key,
                true,
                now_ms,
                evidence.activation,
                Some((evidence.package_digest, evidence.resources)),
            )
        })
        .await
    }

    async fn disable(
        &self,
        owner: PrincipalId,
        extension_id: String,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ExtensionRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::set_desired(
                connection,
                &owner,
                &extension_id,
                expected,
                &key,
                false,
                now_ms,
                None,
                None,
            )
        })
        .await
    }

    async fn set_grant(
        &self,
        owner: PrincipalId,
        mutation: ExtensionGrantMutation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ExtensionGrantRecord, M6Error> {
        self.request_extension_write(move |connection| {
            m6::set_grant(
                connection,
                &owner,
                &mutation.extension_id,
                &mutation.permission,
                &mutation.resource_kind,
                &mutation.resource_id,
                mutation.expected_revision,
                &key,
                mutation.grant,
                now_ms,
            )
        })
        .await
    }

    async fn data_get(
        &self,
        lease: ExtensionInstanceLease,
        key: String,
        now_ms: u64,
    ) -> Result<Option<ExtensionDataValue>, M6Error> {
        self.request_worker(
            move |connection| m6::data_get(connection, &lease, &key, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn data_set(
        &self,
        lease: ExtensionInstanceLease,
        key: String,
        value: Vec<u8>,
        expected: Option<Revision>,
        now_ms: u64,
    ) -> Result<ExtensionDataWriteResult, M6Error> {
        self.request_worker(
            move |connection| m6::data_set(connection, &lease, &key, &value, expected, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn data_delete(
        &self,
        lease: ExtensionInstanceLease,
        key: String,
        expected: Revision,
        now_ms: u64,
    ) -> Result<ExtensionDataWriteResult, M6Error> {
        self.request_worker(
            move |connection| m6::data_delete(connection, &lease, &key, expected, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn prepare_instance(
        &self,
        owner: PrincipalId,
        extension_id: String,
        daemon_epoch: String,
        now_ms: u64,
    ) -> Result<alcomd_application::ExtensionStartContext, M6Error> {
        self.request_extension_write(move |connection| {
            m6::prepare_instance(connection, &owner, &extension_id, &daemon_epoch, now_ms)
        })
        .await
    }

    async fn mark_instance_running(
        &self,
        lease: ExtensionInstanceLease,
        now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |connection| {
            m6::mark_instance_running(connection, &lease, now_ms)
        })
        .await
    }

    async fn mark_instance_stopped(
        &self,
        extension_id: String,
        _now_ms: u64,
    ) -> Result<(), M6Error> {
        self.request_extension_write(move |connection| {
            m6::mark_instance_stopped(connection, &extension_id)
        })
        .await
    }

    async fn renew_instance(
        &self,
        lease: ExtensionInstanceLease,
        now_ms: u64,
    ) -> Result<ExtensionInstanceLease, M6Error> {
        self.request_worker(
            move |connection| m6::renew_instance(connection, &lease, now_ms),
            m6::unavailable,
        )
        .await
    }

    async fn record_instance_crash(
        &self,
        lease: ExtensionInstanceLease,
        reason: String,
        now_ms: u64,
    ) -> Result<alcomd_application::ExtensionCrashDecision, M6Error> {
        self.request_extension_write(move |connection| {
            m6::record_instance_crash(connection, &lease, &reason, now_ms)
        })
        .await
    }

    async fn recover_instances(
        &self,
        daemon_epoch: String,
        now_ms: u64,
    ) -> Result<Vec<alcomd_application::ExtensionRuntimeTarget>, M6Error> {
        self.request_extension_write(move |connection| {
            m6::recover_instances(connection, &daemon_epoch, now_ms)
        })
        .await
    }

    async fn project_summary(
        &self,
        lease: ExtensionInstanceLease,
        project_id: String,
        now_ms: u64,
    ) -> Result<alcomd_application::ExtensionProjectSummary, M6Error> {
        self.request_worker(
            move |connection| m6::project_summary(connection, &lease, &project_id, now_ms),
            m6::unavailable,
        )
        .await
    }
}

impl M5UnityStore for StateStoreHandle {
    async fn register_installation(
        &self,
        owner: PrincipalId,
        observation: UnityInstallationObservation,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(UnityInstallationRecord, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::register_installation(connection, &owner, observation, &key, now_ms)
            },
            m5::unavailable,
        )
        .await
    }

    async fn get_installation(
        &self,
        owner: PrincipalId,
        id: UnityInstallationId,
    ) -> Result<UnityInstallationRecord, M5UnityError> {
        self.request_worker(
            move |connection| m5::get_installation(connection, &owner, id),
            m5::unavailable,
        )
        .await
    }

    async fn list_installations(
        &self,
        owner: PrincipalId,
        cursor: Option<UnityInstallationCursor>,
        limit: u32,
    ) -> Result<UnityInstallationPage, M5UnityError> {
        self.request_worker(
            move |connection| m5::list_installations(connection, &owner, cursor, limit),
            m5::unavailable,
        )
        .await
    }

    async fn remove_installation(
        &self,
        owner: PrincipalId,
        id: UnityInstallationId,
        expected: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(bool, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::remove_installation(connection, &owner, id, expected, &key, now_ms)
            },
            m5::unavailable,
        )
        .await
    }

    async fn synchronize_installations(
        &self,
        owner: PrincipalId,
        observations: Vec<UnityInstallationObservation>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(UnityInstallationPage, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::synchronize_installations(connection, &owner, observations, &key, now_ms)
            },
            m5::unavailable,
        )
        .await
    }

    async fn get_project_launch_config(
        &self,
        owner: PrincipalId,
        project_id: ProjectId,
    ) -> Result<ProjectUnityLaunchConfig, M5UnityError> {
        self.request_worker(
            move |connection| m5::get_project_launch_config(connection, &owner, project_id),
            m5::unavailable,
        )
        .await
    }

    async fn set_project_launch_config(
        &self,
        owner: PrincipalId,
        project_id: ProjectId,
        arguments: Vec<String>,
        expected: Option<Revision>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(ProjectUnityLaunchConfig, bool, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::set_project_launch_config(
                    connection, &owner, project_id, arguments, expected, &key, now_ms,
                )
            },
            m5::unavailable,
        )
        .await
    }

    async fn clear_project_launch_config(
        &self,
        owner: PrincipalId,
        project_id: ProjectId,
        expected: Option<Revision>,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(ProjectUnityLaunchConfig, bool, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::clear_project_launch_config(
                    connection, &owner, project_id, expected, &key, now_ms,
                )
            },
            m5::unavailable,
        )
        .await
    }

    async fn accept_launch(
        &self,
        owner: PrincipalId,
        project: ProjectRecord,
        config: ProjectUnityLaunchConfig,
        installation_id: UnityInstallationId,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<(UnityLaunchRecord, bool), M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::accept_launch(
                    connection,
                    &owner,
                    project,
                    config,
                    installation_id,
                    &key,
                    now_ms,
                )
            },
            m5::unavailable,
        )
        .await
    }

    async fn replay_launch(
        &self,
        owner: PrincipalId,
        project: ProjectRecord,
        config: ProjectUnityLaunchConfig,
        installation_id: UnityInstallationId,
        key: IdempotencyKey,
    ) -> Result<Option<UnityLaunchRecord>, M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::replay_launch(connection, &owner, &project, &config, installation_id, &key)
            },
            m5::unavailable,
        )
        .await
    }

    async fn set_launch_state(
        &self,
        owner: PrincipalId,
        launch_id: UnityLaunchId,
        state: UnityLaunchState,
        spawn_accepted: bool,
    ) -> Result<UnityLaunchRecord, M5UnityError> {
        self.request_worker(
            move |connection| {
                m5::set_launch_state(connection, &owner, launch_id, state, spawn_accepted)
            },
            m5::unavailable,
        )
        .await
    }
}

impl M5BackupStore for StateStoreHandle {
    async fn replay_backup_create(
        &self,
        owner: PrincipalId,
        project_id: ProjectId,
        expected_revision: Revision,
        options: BackupCreateOptions,
        key: IdempotencyKey,
    ) -> Result<Option<BackupCreateOutcome>, M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::replay_backup_create(
                    connection,
                    &owner,
                    project_id,
                    expected_revision,
                    options,
                    &key,
                )
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn accept_backup_create(
        &self,
        owner: PrincipalId,
        request: BackupCreateRequest,
        options: BackupCreateOptions,
        key: IdempotencyKey,
    ) -> Result<BackupCreateOutcome, M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::accept_backup_create(connection, &owner, request, options, &key)
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn begin_backup_create(
        &self,
        operation_id: OperationId,
        updated_at_ms: u64,
    ) -> Result<BackupOperationRecord, M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::begin_backup_create(connection, operation_id, updated_at_ms)
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn record_backup_checkpoint(
        &self,
        operation_id: OperationId,
        phase: BackupPhase,
        evidence: Option<BackupArchiveEvidence>,
        updated_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::record_backup_checkpoint(
                    connection,
                    operation_id,
                    phase,
                    evidence,
                    updated_at_ms,
                )
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn complete_backup_create(
        &self,
        operation_id: OperationId,
        archive_name: String,
        completed_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::complete_backup_create(
                    connection,
                    operation_id,
                    archive_name,
                    completed_at_ms,
                )
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn fail_backup_create(
        &self,
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::fail_backup_create(
                    connection,
                    operation_id,
                    &error_code,
                    &diagnostic_id,
                    completed_at_ms,
                )
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn defer_backup_recovery(
        &self,
        operation_id: OperationId,
        diagnostic_id: String,
        updated_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup::defer_backup_recovery(
                    connection,
                    operation_id,
                    &diagnostic_id,
                    updated_at_ms,
                )
            },
            m5_backup::unavailable,
        )
        .await
    }

    async fn recover_backup_operations(
        &self,
        recovered_at_ms: u64,
    ) -> Result<Vec<OperationId>, M5BackupError> {
        self.request_worker(
            move |connection| m5_backup::recover_backup_operations(connection, recovered_at_ms),
            m5_backup::unavailable,
        )
        .await
    }

    async fn replay_backup_restore(
        &self,
        owner: PrincipalId,
        input: BackupRestoreInput,
        key: IdempotencyKey,
    ) -> Result<Option<BackupCreateOutcome>, M5BackupError> {
        self.request_worker(
            move |connection| m5_backup_restore::replay(connection, &owner, &input, &key),
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn accept_backup_restore(
        &self,
        owner: PrincipalId,
        input: BackupRestoreInput,
        request: BackupRestoreRequest,
        key: IdempotencyKey,
        created_at_ms: u64,
    ) -> Result<BackupCreateOutcome, M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup_restore::accept(connection, &owner, &input, request, &key, created_at_ms)
            },
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn begin_backup_restore(
        &self,
        operation_id: OperationId,
        updated_at_ms: u64,
    ) -> Result<BackupRestoreOperationRecord, M5BackupError> {
        self.request_worker(
            move |connection| m5_backup_restore::begin(connection, operation_id, updated_at_ms),
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn record_backup_restore_checkpoint(
        &self,
        operation_id: OperationId,
        phase: BackupRestorePhase,
        restored: Option<RestoredProject>,
        updated_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup_restore::checkpoint(
                    connection,
                    operation_id,
                    phase,
                    restored,
                    updated_at_ms,
                )
            },
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn complete_backup_restore(
        &self,
        operation_id: OperationId,
        restored: RestoredProject,
        completed_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup_restore::complete(connection, operation_id, restored, completed_at_ms)
            },
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn finish_backup_restore_success(
        &self,
        operation_id: OperationId,
        completed_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup_restore::finish_success(connection, operation_id, completed_at_ms)
            },
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn fail_backup_restore(
        &self,
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
    ) -> Result<(), M5BackupError> {
        self.request_worker(
            move |connection| {
                m5_backup_restore::fail(
                    connection,
                    operation_id,
                    &error_code,
                    &diagnostic_id,
                    completed_at_ms,
                )
            },
            m5_backup_restore::unavailable,
        )
        .await
    }

    async fn recover_backup_restore_operations(
        &self,
        recovered_at_ms: u64,
    ) -> Result<Vec<OperationId>, M5BackupError> {
        self.request_worker(
            move |connection| m5_backup_restore::recover(connection, recovered_at_ms),
            m5_backup_restore::unavailable,
        )
        .await
    }
}

impl M7CopyStore for StateStoreHandle {
    async fn replay_project_copy_plan(
        &self,
        owner: PrincipalId,
        fingerprint: String,
        key: IdempotencyKey,
    ) -> Result<Option<ProjectCopyPlanOutcome>, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::replay_plan(connection, &owner, &fingerprint, &key),
            m7_copy::unavailable,
        )
        .await
    }

    async fn create_project_copy_plan(
        &self,
        owner: PrincipalId,
        draft: ProjectCopyPlanDraft,
        fingerprint: String,
    ) -> Result<ProjectCopyPlanOutcome, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::create_plan(connection, &owner, draft, &fingerprint),
            m7_copy::unavailable,
        )
        .await
    }

    async fn get_project_copy_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
    ) -> Result<ProjectCopyPlanRecord, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::get_plan(connection, &owner, plan_id),
            m7_copy::unavailable,
        )
        .await
    }

    async fn replay_project_copy_apply(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        key: IdempotencyKey,
    ) -> Result<Option<ProjectCopyApplyOutcome>, M7CopyError> {
        self.request_worker(
            move |connection| {
                m7_copy::replay_apply(connection, &owner, plan_id, expected_revision, &key)
            },
            m7_copy::unavailable,
        )
        .await
    }

    async fn accept_project_copy(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ProjectCopyApplyOutcome, M7CopyError> {
        self.request_worker(
            move |connection| {
                m7_copy::accept(connection, &owner, plan_id, expected_revision, &key, now_ms)
            },
            m7_copy::unavailable,
        )
        .await
    }

    async fn begin_project_copy(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<ProjectCopyOperationRecord, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::begin_operation(connection, operation_id, now_ms),
            m7_copy::unavailable,
        )
        .await
    }

    async fn record_project_copy_checkpoint(
        &self,
        operation_id: OperationId,
        phase: ProjectCopyPhase,
        inventory: Option<ProjectCopyInventoryEvidence>,
        published: Option<PublishedProjectCopy>,
        now_ms: u64,
    ) -> Result<(), M7CopyError> {
        self.request_worker(
            move |connection| {
                m7_copy::checkpoint(
                    connection,
                    operation_id,
                    phase,
                    inventory,
                    published,
                    now_ms,
                )
            },
            m7_copy::unavailable,
        )
        .await
    }

    async fn complete_project_copy(
        &self,
        operation_id: OperationId,
        published: PublishedProjectCopy,
        now_ms: u64,
    ) -> Result<(), M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::complete(connection, operation_id, published, now_ms),
            m7_copy::unavailable,
        )
        .await
    }

    async fn finish_project_copy_success(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::finish_success(connection, operation_id, now_ms),
            m7_copy::unavailable,
        )
        .await
    }

    async fn fail_project_copy(
        &self,
        operation_id: OperationId,
        code: String,
        diagnostic_id: String,
        now_ms: u64,
    ) -> Result<(), M7CopyError> {
        self.request_worker(
            move |connection| {
                m7_copy::fail(connection, operation_id, &code, &diagnostic_id, now_ms)
            },
            m7_copy::unavailable,
        )
        .await
    }

    async fn recover_project_copy_operations(
        &self,
        now_ms: u64,
    ) -> Result<Vec<OperationId>, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::recover(connection, now_ms),
            m7_copy::unavailable,
        )
        .await
    }

    async fn project_copy_cancel_requested(
        &self,
        operation_id: OperationId,
    ) -> Result<bool, M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::cancellation_requested(connection, operation_id),
            m7_copy::unavailable,
        )
        .await
    }

    async fn finish_project_copy_cancelled(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7CopyError> {
        self.request_worker(
            move |connection| m7_copy::finish_cancelled(connection, operation_id, now_ms),
            m7_copy::unavailable,
        )
        .await
    }
}

impl M7DeleteStore for StateStoreHandle {
    async fn create_project_delete_plan(
        &self,
        owner: PrincipalId,
        draft: ProjectDeletePlanDraft,
    ) -> Result<ProjectDeletePlanOutcome, M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::create_plan(connection, &owner, draft),
            m7_delete::unavailable,
        )
        .await
    }

    async fn get_project_delete_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
    ) -> Result<ProjectDeletePlanRecord, M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::get_plan(connection, &owner, plan_id),
            m7_delete::unavailable,
        )
        .await
    }

    async fn replay_project_delete_apply(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        key: IdempotencyKey,
    ) -> Result<Option<ProjectDeleteApplyOutcome>, M7DeleteError> {
        self.request_worker(
            move |connection| {
                m7_delete::replay_apply(connection, &owner, plan_id, expected_revision, &key)
            },
            m7_delete::unavailable,
        )
        .await
    }

    async fn accept_project_delete(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        expected_revision: Revision,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<ProjectDeleteApplyOutcome, M7DeleteError> {
        self.request_worker(
            move |connection| {
                m7_delete::accept(connection, &owner, plan_id, expected_revision, &key, now_ms)
            },
            m7_delete::unavailable,
        )
        .await
    }

    async fn begin_project_delete(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<ProjectDeleteOperationRecord, M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::begin_operation(connection, operation_id, now_ms),
            m7_delete::unavailable,
        )
        .await
    }

    async fn record_project_delete_checkpoint(
        &self,
        operation_id: OperationId,
        phase: ProjectDeletePhase,
        evidence: ProjectDeleteFilesystemEvidence,
        now_ms: u64,
    ) -> Result<(), M7DeleteError> {
        self.request_worker(
            move |connection| {
                m7_delete::checkpoint(connection, operation_id, phase, evidence, now_ms)
            },
            m7_delete::unavailable,
        )
        .await
    }

    async fn commit_project_delete(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::commit_registry(connection, operation_id, now_ms),
            m7_delete::unavailable,
        )
        .await
    }

    async fn finish_project_delete_success(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::finish_success(connection, operation_id, now_ms),
            m7_delete::unavailable,
        )
        .await
    }

    async fn fail_project_delete(
        &self,
        operation_id: OperationId,
        code: String,
        diagnostic_id: String,
        disposition: alcomd_application::ProjectDeleteFailureDisposition,
        now_ms: u64,
    ) -> Result<(), M7DeleteError> {
        self.request_worker(
            move |connection| {
                m7_delete::fail(
                    connection,
                    operation_id,
                    &code,
                    &diagnostic_id,
                    disposition,
                    now_ms,
                )
            },
            m7_delete::unavailable,
        )
        .await
    }

    async fn recover_project_delete_operations(
        &self,
        now_ms: u64,
    ) -> Result<Vec<OperationId>, M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::recover(connection, now_ms),
            m7_delete::unavailable,
        )
        .await
    }

    async fn project_delete_cancel_requested(
        &self,
        operation_id: OperationId,
    ) -> Result<bool, M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::cancellation_requested(connection, operation_id),
            m7_delete::unavailable,
        )
        .await
    }

    async fn finish_project_delete_cancelled(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7DeleteError> {
        self.request_worker(
            move |connection| m7_delete::finish_cancelled(connection, operation_id, now_ms),
            m7_delete::unavailable,
        )
        .await
    }
}

impl M7UnityMigrationStore for StateStoreHandle {
    async fn create_unity_migration_plan(
        &self,
        owner: PrincipalId,
        draft: UnityMigrationPlanDraft,
    ) -> Result<UnityMigrationPlanOutcome, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::create_plan(connection, &owner, draft),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn get_unity_migration_plan(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
    ) -> Result<UnityMigrationPlanRecord, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::get_plan(connection, &owner, plan_id),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn replay_unity_migration_apply(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        key: IdempotencyKey,
    ) -> Result<Option<UnityMigrationApplyOutcome>, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::replay_apply(connection, &owner, plan_id, &key),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn accept_unity_migration(
        &self,
        owner: PrincipalId,
        plan_id: PlanId,
        key: IdempotencyKey,
        now_ms: u64,
    ) -> Result<UnityMigrationApplyOutcome, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::accept(connection, &owner, plan_id, &key, now_ms),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn begin_unity_migration(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<UnityMigrationOperationRecord, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::begin_operation(connection, operation_id, now_ms),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn record_unity_migration_checkpoint(
        &self,
        operation_id: OperationId,
        phase: UnityMigrationPhase,
        evidence: UnityMigrationEvidence,
        now_ms: u64,
        diagnostic_id: Option<String>,
    ) -> Result<(), M7UnityMigrationError> {
        self.request_worker(
            move |connection| {
                m7_unity_migration::checkpoint(
                    connection,
                    operation_id,
                    phase,
                    evidence,
                    now_ms,
                    diagnostic_id,
                )
            },
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn commit_unity_migration_project(
        &self,
        operation_id: OperationId,
        observation: ProjectObservation,
        now_ms: u64,
    ) -> Result<(), M7UnityMigrationError> {
        self.request_worker(
            move |connection| {
                m7_unity_migration::commit_project(connection, operation_id, observation, now_ms)
            },
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn finish_unity_migration_success(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::finish_success(connection, operation_id, now_ms),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn fail_unity_migration(
        &self,
        operation_id: OperationId,
        code: String,
        diagnostic_id: String,
        now_ms: u64,
    ) -> Result<(), M7UnityMigrationError> {
        self.request_worker(
            move |connection| {
                m7_unity_migration::fail(connection, operation_id, &code, &diagnostic_id, now_ms)
            },
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn recover_unity_migrations(
        &self,
        now_ms: u64,
    ) -> Result<Vec<OperationId>, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::recover(connection, now_ms),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn unity_migration_cancel_requested(
        &self,
        operation_id: OperationId,
    ) -> Result<bool, M7UnityMigrationError> {
        self.request_worker(
            move |connection| m7_unity_migration::cancellation_requested(connection, operation_id),
            m7_unity_migration::unavailable,
        )
        .await
    }

    async fn finish_unity_migration_cancelled(
        &self,
        operation_id: OperationId,
        now_ms: u64,
    ) -> Result<(), M7UnityMigrationError> {
        self.request_worker(
            move |connection| {
                m7_unity_migration::finish_cancelled(connection, operation_id, now_ms)
            },
            m7_unity_migration::unavailable,
        )
        .await
    }
}

impl StateStore for StateStoreHandle {
    async fn has_unfinished_operations(&self) -> Result<bool, StoreError> {
        self.request(|reply| Command::HasUnfinishedOperations { reply })
            .await
    }

    fn event_commits(&self) -> watch::Receiver<EventCommitWatermark> {
        self.inner.event_commits.clone()
    }

    async fn create_state_check(
        &self,
        owner: PrincipalId,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
    ) -> Result<CreateOperationOutcome, StoreError> {
        self.request(|reply| Command::CreateStateCheck {
            owner,
            idempotency_key,
            created_at_ms,
            reply,
        })
        .await
    }

    async fn get_operation(
        &self,
        owner: PrincipalId,
        operation_id: OperationId,
    ) -> Result<OperationRecord, StoreError> {
        self.request(|reply| Command::GetOperation {
            owner,
            operation_id,
            reply,
        })
        .await
    }

    async fn list_operations(
        &self,
        owner: PrincipalId,
        cursor: Option<OperationCursor>,
        limit: u32,
        active_only: bool,
    ) -> Result<OperationPage, StoreError> {
        self.request(|reply| Command::ListOperations {
            owner,
            cursor,
            limit,
            active_only,
            reply,
        })
        .await
    }

    async fn cancel_operation(
        &self,
        owner: PrincipalId,
        operation_id: OperationId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        updated_at_ms: u64,
    ) -> Result<(OperationRecord, bool), StoreError> {
        self.request(|reply| Command::CancelOperation {
            owner,
            operation_id,
            expected_revision,
            idempotency_key,
            updated_at_ms,
            reply,
        })
        .await
    }

    async fn list_events(
        &self,
        owner: PrincipalId,
        after_sequence: u64,
        limit: u32,
    ) -> Result<EventPage, StoreError> {
        self.request(|reply| Command::ListEvents {
            owner,
            after_sequence,
            limit,
            reply,
        })
        .await
    }

    async fn begin_state_check(
        &self,
        operation_id: OperationId,
        updated_at_ms: u64,
    ) -> Result<OperationRecord, StoreError> {
        self.request(|reply| Command::BeginStateCheck {
            operation_id,
            updated_at_ms,
            reply,
        })
        .await
    }

    async fn check_integrity(&self) -> Result<CheckClassification, StoreError> {
        self.request(|reply| Command::CheckIntegrity { reply })
            .await
    }

    async fn check_foreign_keys(&self) -> Result<CheckClassification, StoreError> {
        self.request(|reply| Command::CheckForeignKeys { reply })
            .await
    }

    async fn cancellation_requested(&self, operation_id: OperationId) -> Result<bool, StoreError> {
        self.request(|reply| Command::CancellationRequested {
            operation_id,
            reply,
        })
        .await
    }

    async fn finish_state_check(
        &self,
        operation_id: OperationId,
        result: StateCheckResult,
        completed_at_ms: u64,
    ) -> Result<OperationRecord, StoreError> {
        self.request(|reply| Command::FinishStateCheck {
            operation_id,
            result,
            completed_at_ms,
            reply,
        })
        .await
    }

    async fn finish_cancelled(
        &self,
        operation_id: OperationId,
        completed_at_ms: u64,
    ) -> Result<OperationRecord, StoreError> {
        self.request(|reply| Command::FinishCancelled {
            operation_id,
            completed_at_ms,
            reply,
        })
        .await
    }

    async fn finish_failed(
        &self,
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
    ) -> Result<OperationRecord, StoreError> {
        self.request(|reply| Command::FinishFailed {
            operation_id,
            error_code,
            diagnostic_id,
            completed_at_ms,
            reply,
        })
        .await
    }

    async fn recover(&self, recovered_at_ms: u64) -> Result<Vec<OperationId>, StoreError> {
        self.request(|reply| Command::Recover {
            recovered_at_ms,
            reply,
        })
        .await
    }
}

enum Command {
    HasUnfinishedOperations {
        reply: oneshot::Sender<Result<bool, StoreError>>,
    },
    WithLogContext(
        alcomd_application::LogWriteContext,
        Option<Box<alcomd_application::ToolInvocation>>,
        Box<Command>,
    ),
    M3(Box<dyn FnOnce(&mut rusqlite::Connection) -> bool + Send>),
    CreateStateCheck {
        owner: PrincipalId,
        idempotency_key: IdempotencyKey,
        created_at_ms: u64,
        reply: oneshot::Sender<Result<CreateOperationOutcome, StoreError>>,
    },
    GetOperation {
        owner: PrincipalId,
        operation_id: OperationId,
        reply: oneshot::Sender<Result<OperationRecord, StoreError>>,
    },
    ListOperations {
        owner: PrincipalId,
        cursor: Option<OperationCursor>,
        limit: u32,
        active_only: bool,
        reply: oneshot::Sender<Result<OperationPage, StoreError>>,
    },
    CancelOperation {
        owner: PrincipalId,
        operation_id: OperationId,
        expected_revision: Revision,
        idempotency_key: IdempotencyKey,
        updated_at_ms: u64,
        reply: oneshot::Sender<Result<(OperationRecord, bool), StoreError>>,
    },
    ListEvents {
        owner: PrincipalId,
        after_sequence: u64,
        limit: u32,
        reply: oneshot::Sender<Result<EventPage, StoreError>>,
    },
    BeginStateCheck {
        operation_id: OperationId,
        updated_at_ms: u64,
        reply: oneshot::Sender<Result<OperationRecord, StoreError>>,
    },
    CheckIntegrity {
        reply: oneshot::Sender<Result<CheckClassification, StoreError>>,
    },
    CheckForeignKeys {
        reply: oneshot::Sender<Result<CheckClassification, StoreError>>,
    },
    CancellationRequested {
        operation_id: OperationId,
        reply: oneshot::Sender<Result<bool, StoreError>>,
    },
    FinishStateCheck {
        operation_id: OperationId,
        result: StateCheckResult,
        completed_at_ms: u64,
        reply: oneshot::Sender<Result<OperationRecord, StoreError>>,
    },
    FinishCancelled {
        operation_id: OperationId,
        completed_at_ms: u64,
        reply: oneshot::Sender<Result<OperationRecord, StoreError>>,
    },
    FinishFailed {
        operation_id: OperationId,
        error_code: String,
        diagnostic_id: String,
        completed_at_ms: u64,
        reply: oneshot::Sender<Result<OperationRecord, StoreError>>,
    },
    Recover {
        recovered_at_ms: u64,
        reply: oneshot::Sender<Result<Vec<OperationId>, StoreError>>,
    },
}

fn publish_event_watermark(
    connection: &rusqlite::Connection,
    commits: &watch::Sender<EventCommitWatermark>,
    extensions_changed: bool,
) -> Result<(), rusqlite::Error> {
    if !connection.is_autocommit() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let (sequence, log_sequence): (i64, i64) = connection.query_row(
        "SELECT max(coalesce((SELECT seq FROM sqlite_sequence WHERE name='events'), 0),
                    (SELECT coalesce(MAX(sequence), 0) FROM events)),
                max(coalesce((SELECT seq FROM sqlite_sequence WHERE name='operation_log_entries'), 0),
                    (SELECT coalesce(MAX(sequence), 0) FROM operation_log_entries))",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let sequence = u64::try_from(sequence).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let log_sequence = u64::try_from(log_sequence).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let logs_changed = commits.borrow().log_sequence != log_sequence;
    let resources_revision = commits
        .borrow()
        .resources_revision
        .checked_add(u64::from(extensions_changed || logs_changed))
        .filter(|value| *value <= i64::MAX as u64)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    commits.send_if_modified(|current| {
        if current.sequence == sequence
            && current.resources_revision == resources_revision
            && current.available
        {
            return false;
        }
        current.sequence = sequence;
        current.log_sequence = log_sequence;
        if logs_changed {
            current.logs_revision = resources_revision;
        }
        if extensions_changed {
            current.extensions_revision = resources_revision;
        }
        current.resources_revision = resources_revision;
        current.available = true;
        true
    });
    Ok(())
}

fn run_worker(
    mut connection: rusqlite::Connection,
    mut receiver: mpsc::Receiver<Command>,
    commits: watch::Sender<EventCommitWatermark>,
) {
    while let Some(command) = receiver.blocking_recv() {
        let (command, log_context, tool_context) = match command {
            Command::WithLogContext(context, tool, command) => {
                (*command, context, tool.map(|v| *v))
            }
            command => (
                command,
                alcomd_application::LogWriteContext::default(),
                None,
            ),
        };
        let _log = operation_logs::ContextGuard::install(log_context);
        let _tool = m8_tools::ContextGuard::install(tool_context);
        let changes = connection.total_changes();
        let was_autocommit = connection.is_autocommit();
        let mut extensions_changed = false;
        match command {
            Command::HasUnfinishedOperations { reply } => {
                let _ = reply.send(sqlite::has_unfinished_operations(&connection));
            }
            Command::WithLogContext(..) => {
                unreachable!("log context is unwrapped once at the worker boundary")
            }
            Command::M3(work) => extensions_changed = work(&mut connection),
            Command::CreateStateCheck {
                owner,
                idempotency_key,
                created_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::create_state_check(
                    &mut connection,
                    &owner,
                    &idempotency_key,
                    created_at_ms,
                ));
            }
            Command::GetOperation {
                owner,
                operation_id,
                reply,
            } => {
                let _ = reply.send(sqlite::load_owned_operation(
                    &connection,
                    &owner,
                    operation_id,
                ));
            }
            Command::ListOperations {
                owner,
                cursor,
                limit,
                active_only,
                reply,
            } => {
                let _ = reply.send(sqlite::list_operations(
                    &connection,
                    &owner,
                    cursor,
                    limit,
                    active_only,
                ));
            }
            Command::CancelOperation {
                owner,
                operation_id,
                expected_revision,
                idempotency_key,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::cancel_operation(
                    &mut connection,
                    &owner,
                    operation_id,
                    expected_revision,
                    &idempotency_key,
                    updated_at_ms,
                ));
            }
            Command::ListEvents {
                owner,
                after_sequence,
                limit,
                reply,
            } => {
                let _ = reply.send(sqlite::list_events(
                    &connection,
                    &owner,
                    after_sequence,
                    limit,
                ));
            }
            Command::BeginStateCheck {
                operation_id,
                updated_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::begin_state_check(
                    &mut connection,
                    operation_id,
                    updated_at_ms,
                ));
            }
            Command::CheckIntegrity { reply } => {
                let _ = reply.send(sqlite::check_integrity(&connection));
            }
            Command::CheckForeignKeys { reply } => {
                let _ = reply.send(sqlite::check_foreign_keys(&connection));
            }
            Command::CancellationRequested {
                operation_id,
                reply,
            } => {
                let _ = reply.send(sqlite::cancellation_requested(&connection, operation_id));
            }
            Command::FinishStateCheck {
                operation_id,
                result,
                completed_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::finish_state_check(
                    &mut connection,
                    operation_id,
                    result,
                    completed_at_ms,
                ));
            }
            Command::FinishCancelled {
                operation_id,
                completed_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::finish_cancelled(
                    &mut connection,
                    operation_id,
                    completed_at_ms,
                ));
            }
            Command::FinishFailed {
                operation_id,
                error_code,
                diagnostic_id,
                completed_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::finish_failed(
                    &mut connection,
                    operation_id,
                    &error_code,
                    &diagnostic_id,
                    completed_at_ms,
                ));
            }
            Command::Recover {
                recovered_at_ms,
                reply,
            } => {
                let _ = reply.send(sqlite::recover(&mut connection, recovered_at_ms));
            }
        }
        // Notification is independent of the reply receiver still existing.
        // Rolled-back changes may affect total_changes, but cannot advance the
        // committed event tail. Pure reads never inspect the event tail.
        if (connection.total_changes() != changes || !was_autocommit && connection.is_autocommit())
            && publish_event_watermark(&connection, &commits, extensions_changed).is_err()
        {
            commits.send_modify(|value| value.available = false);
        }
    }
}
