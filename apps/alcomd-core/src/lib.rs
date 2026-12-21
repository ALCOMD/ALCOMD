//! M2 daemon lifecycle, local RPC transport, and application adapter.

use std::collections::HashSet;
use std::future::Future;
use std::io;
use std::path::Path;
use std::sync::Arc;

use alcomd_application::{
    AccessContext, Application, ApplicationError, EventRecord as ApplicationEvent, IdempotencyKey,
    M3Application, M4Application, M5BackupApplication as BackupService,
    M5UnityApplication as M5Application, M6Application, M7CopyApplication as ProjectCopyService,
    M7DeleteApplication as ProjectDeleteService, M7OfficialApplication,
    M7UnityMigrationApplication as UnityMigrationService, OperationCursor, OperationId,
    OperationRecord, OperationState as DomainState, ResourceLockCoordinator, Revision, StateStore,
    StoreErrorKind, UserPackageApplication as UserPackageService,
};
use alcomd_platform::CoreStartupFailure as Startup;
use alcomd_platform::{BindError, DaemonInstance, DataConfig, IpcConfig, IpcListener, IpcStream};
use alcomd_protocol::{
    CAPABILITY_EVENTS_REPLAY_V1, CAPABILITY_OPERATIONS_V1, CAPABILITY_STATE_CHECK_V1,
    ConnectionRole, ErrorResponse, Event, EventsListParams, EventsListResult, HelloParams,
    HelloResult, METHOD_EVENTS_LIST, METHOD_OPERATIONS_CANCEL, METHOD_OPERATIONS_GET,
    METHOD_OPERATIONS_LIST, METHOD_STATE_CHECK, METHOD_SYSTEM_HELLO, METHOD_SYSTEM_STATUS,
    Operation, OperationAccepted, OperationPhase, OperationProgress, OperationState,
    OperationWriteResult, OperationsCancelParams, OperationsGetParams, OperationsListCursor,
    OperationsListParams, OperationsListResult, RPC_VERSION, RequestEnvelope, RpcError,
    StateCheckParams, SystemStatusResult, decode_frame_length, encode_frame,
};
use alcomd_store::StateStoreHandle;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn prune_repository_preferences(settings: &M7OfficialApplication, store: &StateStoreHandle) {
    let result = settings
        .prune_repository_preferences(|ids| async move {
            store.missing_repository_ids(ids).await.map_err(|error| {
                alcomd_application::OfficialGuiError::Unavailable.with_source(error)
            })
        })
        .await;
    if let Err(error) = result {
        eprintln!("Could not prune preferences for removed repositories: {error}");
    }
}

fn preflight_data_layout(database: &Path) -> io::Result<()> {
    let path_error = |_: io::Error| io::Error::other(Startup::DataPath);
    let directory = database
        .parent()
        .ok_or_else(|| io::Error::other("state path has no parent"))?;
    let config = directory.join("config");
    for path in [directory, config.as_path()] {
        match std::fs::symlink_metadata(path) {
            Ok(_) => {
                alcomd_platform::resolve_plain_storage_directory(path).map_err(path_error)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(io::Error::other(Startup::DataPath)),
        }
    }
    alcomd_store::preflight_state_database(database).map_err(io::Error::other)?;
    alcomd_store::preflight_config(&config.join("settings.toml")).map_err(io::Error::other)?;
    if !database.try_exists().map_err(path_error)? && directory.try_exists().map_err(path_error)? {
        let data = DataConfig::isolated(directory.to_owned());
        let registration =
            alcomd_platform::core_installation_registration(&data).map_err(path_error)?;
        for entry in std::fs::read_dir(directory).map_err(path_error)? {
            let entry = entry.map_err(path_error)?;
            if entry.file_name() == "config" {
                continue;
            }
            // An interrupted initialization can leave service directories here.
            // A complete profile reset removes the root. Never trust stray files
            // or activate a package solely because it exists on disk.
            if matches!(
                entry.file_name().to_str(),
                Some(
                    "extensions"
                        | "templates"
                        | "package-cache"
                        | "backups"
                        | "unity-migration-recovery"
                        | "user-package-staging"
                )
            ) {
                alcomd_platform::resolve_plain_storage_directory(&entry.path())
                    .map_err(path_error)?;
                continue;
            }
            if entry.path() == registration {
                alcomd_platform::open_plain_file(&entry.path()).map_err(path_error)?;
                continue;
            }
            return Err(io::Error::other(Startup::DataLayout));
        }
        if config.try_exists().map_err(path_error)? {
            for entry in std::fs::read_dir(&config).map_err(path_error)? {
                let name = entry.map_err(path_error)?.file_name();
                if name != "settings.toml"
                    && name != "settings.toml.new"
                    && name != "settings.toml.bak"
                {
                    return Err(io::Error::other(Startup::Settings));
                }
            }
        }
    }
    Ok(())
}

/// Checks the current user's persistent data before selecting a new runtime.
#[cfg(any(windows, target_os = "linux"))]
fn check_installation_data(data: &DataConfig) -> io::Result<()> {
    preflight_data_layout(
        &alcomd_platform::state_database_location(data)
            .map_err(|_| io::Error::other(Startup::DataPath))?,
    )
}

mod client_catalog;
mod client_registry_rpc;
mod desktop_rpc;
mod entry;
mod events_rpc;
mod hub_platform;
mod idle_shutdown;
mod import_rpc;
mod logs_rpc;
#[cfg(feature = "state-initializer")]
mod native_state_import;
mod product_download;
mod product_update_rpc;
#[cfg(feature = "state-initializer")]
pub use native_state_import::{check_native_state, import_native_state};
#[cfg(feature = "state-initializer")]
mod state_initializer;
#[cfg(feature = "state-initializer")]
pub use state_initializer::{
    initialize_state_once, initialize_state_request, verify_state_request,
};
mod external_write_rpc;
mod m3_rpc;
mod m4_rpc;
mod m5_backup_rpc;
mod m5_platform;
mod m5_rpc;
mod m6_rpc;
mod m6_runtime;
mod m7_candidates_rpc;
mod m7_copy_rpc;
mod m7_delete_rpc;
mod m7_official_rpc;
mod m7_rpc;
mod m7_unity_migration_rpc;
mod m7_user_packages_rpc;
mod m8_packages_rpc;
mod m8_project_assets_rpc;
mod m8_runtime_rpc;
mod m8_tools_rpc;
mod m8_transport_rpc;
mod project_create_rpc;
mod project_discovery_platform;
mod project_paths_rpc;
mod repository_list_rpc;
mod storage_platform;

// Keep the async entry and its callees in one crate so the binary does not
// instantiate a second copy of the daemon's futures.
pub use entry::run_daemon_command;

fn optional_apply_revision(value: Option<u64>) -> Result<Option<Revision>, ()> {
    value
        .map(|value| Revision::new(value).ok_or(()))
        .transpose()
}

#[cfg(test)]
mod repository_batch_tests;
#[cfg(test)]
mod vrcfury_install_test;

#[cfg(feature = "test-kill-gates")]
pub mod test_support;

type M2Application = Application<StateStoreHandle>;
type M3ReadApplication = M3Application<StateStoreHandle, alcomd_vpm::VpmReader>;
type ProjectDiscoveryApplication = alcomd_application::ProjectDiscoveryApplication<
    StateStoreHandle,
    alcomd_vpm::VpmReader,
    project_discovery_platform::PlatformProjectDiscovery,
>;
type RepositoryListApplication = alcomd_application::RepositoryListApplication<
    StateStoreHandle,
    alcomd_vpm::RepositoryListFileAdapter,
>;
type M4PackageApplication =
    M4Application<StateStoreHandle, alcomd_vpm::PackageEngine<StateStoreHandle>>;
type M5UnityApplication = M5Application<StateStoreHandle, m5_platform::PlatformUnityAdapter>;
type ProjectCreateApplication = alcomd_application::ProjectCreateApplication<
    StateStoreHandle,
    alcomd_vpm::ProjectCreateEngine<StateStoreHandle>,
>;
type BackupApplication =
    BackupService<StateStoreHandle, alcomd_vpm::BackupEngine, M5UnityApplication>;
type M6ExtensionApplication = M6Application<
    StateStoreHandle,
    alcomd_extensions::ExtensionEngine<StateStoreHandle>,
    m6_runtime::PlatformExtensionRuntime,
>;
type M7OfficialGuiApplication = M7OfficialApplication;
type ProjectCandidateApplication = alcomd_application::ProjectCandidateApplication<
    StateStoreHandle,
    alcomd_vpm::ProjectCandidateEngine,
    alcomd_vpm::VpmReader,
>;
type ProjectCopyApplication =
    ProjectCopyService<StateStoreHandle, alcomd_vpm::ProjectCopyEngine, M5UnityApplication>;
type ProjectDeleteApplication =
    ProjectDeleteService<StateStoreHandle, alcomd_vpm::ProjectDeleteEngine, M5UnityApplication>;
type UserPackageApplication = UserPackageService<StateStoreHandle, alcomd_vpm::UserPackageEngine>;
type UnityMigrationApplication = UnityMigrationService<
    StateStoreHandle,
    alcomd_vpm::UnityMigrationEngine<StateStoreHandle>,
    M5UnityApplication,
>;

struct Applications {
    product_updates: product_update_rpc::Updates,
    imports: import_rpc::Imports,
    #[cfg(feature = "test-kill-gates")]
    desktop_driver: std::sync::OnceLock<Arc<test_support::ObservedDesktop>>,
    client_registry: alcomd_application::ClientRegistry,
    client_catalog: client_catalog::ClientCatalog,
    tools_cursor_key: [u8; 32],
    mcp_runtime: alcomd_application::McpRuntimeObservations,
    mcp_transport: alcomd_application::McpTransportObservations,
    #[cfg(feature = "test-kill-gates")]
    runtime_call_gate: tokio::sync::Mutex<Option<Arc<test_support::RuntimeCallGate>>>,
    extension_runtime: m6_runtime::PlatformExtensionRuntime,
    #[cfg(feature = "test-kill-gates")]
    mcp_write_response_gate: tokio::sync::Mutex<Option<Arc<test_support::McpWriteResponseGate>>>,
    #[cfg(feature = "test-kill-gates")]
    mcp_apply_request_count: std::sync::atomic::AtomicU64,
    store: StateStoreHandle,
    m2: M2Application,
    m3: M3ReadApplication,
    repository_auto_refresh:
        alcomd_application::RepositoryAutoRefresh<StateStoreHandle, alcomd_vpm::VpmReader>,
    repository_refresh_requested: tokio::sync::Notify,
    project_discovery: ProjectDiscoveryApplication,
    repository_lists: RepositoryListApplication,
    m4: M4PackageApplication,
    m5: M5UnityApplication,
    project_create: ProjectCreateApplication,
    backups: BackupApplication,
    m6: M6ExtensionApplication,
    m7: m7_rpc::Pages,
    official_gui: M7OfficialGuiApplication,
    candidates: ProjectCandidateApplication,
    project_copy: ProjectCopyApplication,
    project_delete: ProjectDeleteApplication,
    user_packages: UserPackageApplication,
    unity_migration: UnityMigrationApplication,
}

/// Initializes the authoritative store, recovers Operations, then binds IPC.
async fn serve_with_data_until<F>(
    ipc: IpcConfig,
    data: DataConfig,

    shutdown: F,
) -> Result<(), BindError>
where
    F: Future<Output = ()>,
{
    let (listener, applications) = initialize_daemon_with_directories(
        ipc,
        data.clone(),
        Arc::new(storage_platform::PlatformStorageDirectories(data)),
    )
    .await?;
    recover_startup_credentials(&applications).await?;
    run_initialized_daemon(listener, applications, shutdown).await
}

async fn run_initialized_daemon<F>(
    mut listener: IpcListener,
    applications: Arc<Applications>,
    shutdown: F,
) -> Result<(), BindError>
where
    F: Future<Output = ()>,
{
    run_listener(&mut listener, applications, shutdown)
        .await
        .map_err(BindError::Io)
}

/// Initializes the selected user's store and optionally serves IPC after publishing the install.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
async fn register_installation<F>(
    data: DataConfig,
    serve_until: Option<F>,
    verified_official_payload: bool,
    #[cfg(windows)] maintenance_watch: Option<alcomd_platform::WindowsMaintenanceWatch>,
) -> Result<(), BindError>
where
    F: Future<Output = ()>,
{
    let executable = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    alcomd_platform::linux_installation_runtime(&executable, &data)
        .map_err(|_| io::Error::other(Startup::Installation))?;
    #[cfg(target_os = "macos")]
    alcomd_platform::macos_installation_runtime(&executable)
        .map_err(|_| io::Error::other(Startup::Installation))?;
    #[cfg(windows)]
    alcomd_platform::windows_installation_runtime(&executable)
        .map_err(|_| io::Error::other(Startup::Installation))?;
    let (listener, applications) = initialize_daemon_with_directories(
        IpcConfig::default(),
        data.clone(),
        Arc::new(storage_platform::PlatformStorageDirectories(data.clone())),
    )
    .await?;
    recover_startup_credentials(&applications).await?;
    if verified_official_payload {
        // The official runtime has already been verified. A damaged or read-only
        // display catalog must never prevent product initialization or direct use.
        let _ = applications.client_catalog.declare_official(true).await;
    }
    if let Some(shutdown) = serve_until {
        #[cfg(windows)]
        if let Some(watch) = maintenance_watch {
            let requested = || watch.requested();
            let mut listener = listener;
            return run_listener_with_maintenance(
                &mut listener,
                applications,
                shutdown,
                Some(&requested),
            )
            .await
            .map_err(BindError::Io);
        }
        return run_initialized_daemon(listener, applications, shutdown).await;
    }
    Ok(())
}

/// Retires only the bundled display declarations during verified product maintenance.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
async fn unregister_official_clients(data: &DataConfig) -> Result<(), BindError> {
    let _instance = DaemonInstance::acquire(&IpcConfig::default())?;
    let database = alcomd_platform::state_database_location(data)?;
    if !database.try_exists()? {
        return Ok(());
    }
    let directory = database
        .parent()
        .ok_or_else(|| io::Error::other("state path has no parent"))?;
    client_catalog::ClientCatalog::open(directory)
        .declare_official(false)
        .await?;
    Ok(())
}

async fn recover_startup_credentials(applications: &Applications) -> Result<(), BindError> {
    applications
        .m3
        .recover_repository_credentials()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Credentials)))
}

async fn initialize_daemon_with_directories(
    ipc: IpcConfig,
    data: DataConfig,
    directory_platform: Arc<dyn alcomd_application::StorageDirectoryPlatform>,
) -> Result<(IpcListener, Arc<Applications>), BindError> {
    initialize_daemon_with_adapters(
        ipc,
        data,
        directory_platform,
        None,
        #[cfg(feature = "test-kill-gates")]
        None,
    )
    .await
}

async fn initialize_daemon_with_adapters(
    ipc: IpcConfig,
    data: DataConfig,
    directory_platform: Arc<dyn alcomd_application::StorageDirectoryPlatform>,
    source: Option<Arc<dyn alcomd_application::ExtensionSourceFetcher>>,

    #[cfg(feature = "test-kill-gates")] vpm_reader: Option<alcomd_vpm::VpmReader>,
) -> Result<(IpcListener, Arc<Applications>), BindError> {
    let endpoint_error = |error| match error {
        // Another starter may be about to publish the endpoint. Let clients
        // wait for it rather than reporting a failed startup.
        BindError::AlreadyRunning => BindError::AlreadyRunning,
        BindError::Io(_) => BindError::Io(io::Error::other(Startup::Endpoint)),
    };
    let instance = DaemonInstance::acquire(&ipc).map_err(endpoint_error)?;
    let candidate = alcomd_platform::state_database_location(&data)
        .map_err(|_| io::Error::other(Startup::DataPath))?;
    preflight_data_layout(&candidate)?;
    let database = alcomd_platform::state_database_path(&data)
        .map_err(|_| io::Error::other(Startup::DataPath))?;
    let data_root = database
        .parent()
        .ok_or_else(|| BindError::Io(io::Error::other("state path has no parent")))?
        .to_path_buf();
    let cache_root = data_root.join("package-cache");
    let settings_path = data_root.join("config").join("settings.toml");
    let store = StateStoreHandle::open(database).map_err(io::Error::other)?;
    let m2 = M2Application::new(store.clone());
    m2.recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Tasks)))?;
    let official_gui = M7OfficialApplication::new(
        Arc::new(alcomd_store::FileConfigStore::new(settings_path)),
        Arc::new(hub_platform::PlatformUnityHubAdapter),
        Arc::new(hub_platform::PlatformUnityHubLauncher::default()),
        directory_platform,
    );
    official_gui
        .initialize_settings()
        .await
        .map_err(|_| io::Error::other(Startup::Settings))?;
    #[cfg(not(feature = "test-kill-gates"))]
    let vpm_reader: Option<alcomd_vpm::VpmReader> = None;
    let reader = vpm_reader
        .map_or_else(
            || alcomd_vpm::VpmReader::with_settings(official_gui.clone()),
            Ok,
        )
        .map_err(|_| BindError::Io(io::Error::other(Startup::Packages)))?;
    let engine = alcomd_vpm::PackageEngine::new(store.clone(), reader.clone(), cache_root.clone())
        .map_err(|_| BindError::Io(io::Error::other(Startup::Packages)))?;
    let locks = Arc::new(ResourceLockCoordinator::default());
    let m4 = M4PackageApplication::with_locks(store.clone(), engine, Arc::clone(&locks));
    m4.recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Packages)))?;
    let unity = M5Application::new(
        store.clone(),
        m5_platform::PlatformUnityAdapter,
        Arc::new(official_gui.clone()),
    );
    let unity_migration_engine = alcomd_vpm::UnityMigrationEngine::new(
        store.clone(),
        reader.clone(),
        cache_root.clone(),
        data_root.join("unity-migration-recovery"),
    )
    .map_err(|_| BindError::Io(io::Error::other(Startup::Migration)))?;
    let unity_migration = UnityMigrationService::with_locks(
        store.clone(),
        unity_migration_engine,
        unity.clone(),
        Arc::clone(&locks),
    );
    unity_migration
        .recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Migration)))?;
    let project_create_engine =
        alcomd_vpm::ProjectCreateEngine::new(store.clone(), reader.clone(), cache_root.clone())
            .map_err(|_| BindError::Io(io::Error::other(Startup::Projects)))?;
    let project_create = alcomd_application::ProjectCreateApplication::with_locks(
        store.clone(),
        project_create_engine.clone(),
        Arc::clone(&locks),
    );
    project_create
        .seed_builtin_templates()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Projects)))?;
    project_create
        .recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Projects)))?;
    let project_copy = ProjectCopyService::with_locks(
        store.clone(),
        alcomd_vpm::ProjectCopyEngine,
        unity.clone(),
        Arc::clone(&locks),
    );
    project_copy
        .recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Projects)))?;
    let project_delete = ProjectDeleteService::with_locks(
        store.clone(),
        alcomd_vpm::ProjectDeleteEngine,
        unity.clone(),
        Arc::clone(&locks),
    );
    project_delete
        .recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Projects)))?;
    let user_packages = UserPackageService::new(
        store.clone(),
        alcomd_vpm::UserPackageEngine::new(
            cache_root.clone(),
            data_root.join("user-package-staging"),
        )
        .map_err(|_| BindError::Io(io::Error::other(Startup::Packages)))?,
    );
    let extension_runtime = m6_runtime::PlatformExtensionRuntime::new();
    let extension_engine =
        alcomd_extensions::ExtensionEngine::new(store.clone(), data_root.join("extensions"))
            .map_err(|_| BindError::Io(io::Error::other(Startup::Extensions)))?
            .with_template_importer(project_create.template_archive_write_lock(), move |bytes| {
                project_create_engine.prepare_extension_template(bytes)
            })
            .with_source_fetcher(match source {
                Some(source) => source,
                None => Arc::new(
                    alcomd_vpm::ExtensionSourceHttp::new(
                        data_root.join("extensions/source-cache"),
                        Some(official_gui.clone()),
                    )
                    .map_err(|_| BindError::Io(io::Error::other(Startup::Extensions)))?,
                ),
            });
    let m6 = M6Application::new(
        store.clone(),
        extension_engine,
        extension_runtime.clone(),
        Arc::clone(&locks),
    );
    prune_repository_preferences(&official_gui, &store).await;
    let m7 = m7_rpc::Pages::new(extension_runtime.clone());
    if let Ok(defaults) = official_gui
        .observe_storage_directories(&alcomd_application::ConfigSnapshot::default())
        .await
    {
        let prepared_directory = defaults.project_directory;
        let _ = tokio::task::spawn_blocking(move || {
            alcomd_platform::prepare_storage_directory(std::path::Path::new(&prepared_directory))
        })
        .await;
    }
    let backups = BackupService::with_locks(
        store.clone(),
        alcomd_vpm::BackupEngine::new(data_root.join("backups"))
            .map_err(|_| BindError::Io(io::Error::other(Startup::Backups)))?,
        unity.clone(),
        Arc::clone(&locks),
    )
    .with_directory_provider(Arc::new(storage_platform::ConfiguredBackupDirectory(
        official_gui.clone(),
    )));
    backups
        .recover()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Backups)))?;
    let candidates = ProjectCandidateApplication::new(
        store.clone(),
        alcomd_vpm::ProjectCandidateEngine,
        reader.clone(),
        official_gui.clone(),
    )
    .with_locks(Arc::clone(&locks));
    let m3 = M3ReadApplication::with_locks(store.clone(), reader.clone(), Arc::clone(&locks));
    let repository_auto_refresh =
        alcomd_application::RepositoryAutoRefresh::new(m3.clone(), official_gui.clone());
    let mut tools_cursor_key = [0u8; 32];
    getrandom::fill(&mut tools_cursor_key)
        .map_err(|_| BindError::Io(io::Error::other(Startup::Tools)))?;
    store
        .tool_recover_startup()
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Tools)))?;
    let applications = Arc::new(Applications {
        product_updates: product_update_rpc::Updates::new(&data),
        imports: import_rpc::Imports::new(data_root.join("import-staging")),
        #[cfg(feature = "test-kill-gates")]
        desktop_driver: std::sync::OnceLock::new(),
        client_registry: alcomd_application::ClientRegistry::default(),
        client_catalog: client_catalog::ClientCatalog::open(&data_root),
        tools_cursor_key,
        mcp_runtime: alcomd_application::McpRuntimeObservations::new(),
        mcp_transport: alcomd_application::McpTransportObservations::new(),
        #[cfg(feature = "test-kill-gates")]
        runtime_call_gate: tokio::sync::Mutex::new(None),
        extension_runtime,
        #[cfg(feature = "test-kill-gates")]
        mcp_write_response_gate: tokio::sync::Mutex::new(None),
        #[cfg(feature = "test-kill-gates")]
        mcp_apply_request_count: std::sync::atomic::AtomicU64::new(0),
        store: store.clone(),
        m2,
        m3,
        repository_auto_refresh,
        repository_refresh_requested: tokio::sync::Notify::new(),
        project_discovery: ProjectDiscoveryApplication::with_locks(
            store.clone(),
            reader,
            project_discovery_platform::PlatformProjectDiscovery,
            official_gui.clone(),
            Arc::clone(&locks),
        ),
        repository_lists: RepositoryListApplication::new(
            store.clone(),
            alcomd_vpm::RepositoryListFileAdapter::new(data_root.clone()),
        )
        .with_settings(official_gui.clone()),
        m4,
        m5: unity,
        project_create,
        backups,
        m6,
        m7,
        official_gui,
        candidates,
        project_copy,
        project_delete,
        user_packages,
        unity_migration,
    });
    applications
        .extension_runtime
        .attach(Arc::downgrade(&applications));
    applications
        .m6
        .recover(current_time_ms().map_err(|_| io::Error::other(Startup::Clock))?)
        .await
        .map_err(|_| BindError::Io(io::Error::other(Startup::Extensions)))?;

    let listener = instance.bind().map_err(endpoint_error)?;
    Ok((listener, applications))
}

fn current_time_ms() -> Result<u64, BindError> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| BindError::Io(io::Error::other("system clock is before Unix epoch")))?;
    u64::try_from(duration.as_millis())
        .map_err(|_| BindError::Io(io::Error::other("system clock exceeds supported range")))
}

async fn run_listener<F>(
    listener: &mut IpcListener,
    applications: Arc<Applications>,
    shutdown: F,
) -> io::Result<()>
where
    F: Future<Output = ()>,
{
    run_listener_with_maintenance(listener, applications, shutdown, None).await
}

type UninstallProbe<'a> = &'a (dyn Fn() -> io::Result<bool> + Send + Sync);

async fn maintain_extensions(applications: &Applications, restoring: bool) -> io::Result<()> {
    if restoring {
        applications
            .m6
            .resume_runtime(current_time_ms().map_err(bind_as_io)?)
            .await
            .map_err(|_| io::Error::other("Backend resume failed"))?;
    }
    let mut followers = [false; 3];
    let mut runtime_tick = tokio::time::interval(std::time::Duration::from_millis(250));
    runtime_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        runtime_tick.tick().await;
        let connected = applications
            .client_registry
            .connected_clients(alcomd_platform::PRODUCT_CLIENT_NAMES);
        if followers != connected {
            applications
                .m6
                .clients_changed()
                .await
                .map_err(|_| io::Error::other("Extension client lifecycle failed"))?;
            followers = connected;
        }
        applications
            .m6
            .maintain_runtime(current_time_ms().map_err(bind_as_io)?)
            .await
            .map_err(|_| io::Error::other("Extension runtime maintenance failed"))?;
        applications
            .m7
            .maintain(current_time_ms().map_err(bind_as_io)?)
            .await;
    }
}

async fn run_listener_with_maintenance<F>(
    listener: &mut IpcListener,
    applications: Arc<Applications>,
    shutdown: F,
    uninstall_probe: Option<UninstallProbe<'_>>,
) -> io::Result<()>
where
    F: Future<Output = ()>,
{
    let mut connections = tokio::task::JoinSet::new();
    let (stop_admitting, _) = tokio::sync::watch::channel(false);
    let mut uninstalling = false;
    #[cfg(windows)]
    let mut pending_report: (Vec<u32>, Option<std::fs::File>) = (Vec::new(), None);
    let mut uninstall_probe_reported = false;
    let mut uninstall_tick = tokio::time::interval(std::time::Duration::from_millis(250));
    uninstall_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Poll one persistent maintenance future alongside IPC. A slow backend
    // shutdown must not delay new handshakes or spawn overlapping ticks.
    let mut runtime_maintenance = Box::pin(maintain_extensions(&applications, false));
    let mut discovery_tick = tokio::time::interval(std::time::Duration::from_secs(30));
    discovery_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let discovery_notify = applications.official_gui.project_discovery_notify();
    let mut commits = applications.store.event_commits();
    let mut extensions_revision = commits.borrow_and_update().extensions_revision;
    let project_recovery_notify = applications.project_discovery.project_recovery_notify();
    let mut discovery_tasks: tokio::task::JoinSet<
        Result<
            alcomd_application::ProjectDiscoveryReport,
            alcomd_application::ProjectDiscoveryError,
        >,
    > = tokio::task::JoinSet::new();
    let mut discovery_requested = false;
    let mut repository_refresh_tasks = tokio::task::JoinSet::new();
    let idle = idle_shutdown::wait(&applications, idle_shutdown::STARTUP_GRACE, false);
    tokio::pin!(idle);
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            biased;
            () = &mut shutdown => break,
            _ = uninstall_tick.tick(), if uninstall_probe.is_some() => {
                match uninstall_probe.expect("enabled uninstall probe")() {
                    Ok(requested) => {
                        uninstall_probe_reported = false;
                        if requested != uninstalling {
                            if requested {
                                // Drop the old future and its extension locks. Restoration
                                // runs only when the listener resumes polling this branch.
                                runtime_maintenance = Box::pin(maintain_extensions(&applications, true));
                            } else {
                                #[cfg(windows)]
                                { pending_report=(Vec::new(),None); }
                                applications.extension_runtime.resume().await;
                            }
                            uninstalling = requested;
                            stop_admitting.send_replace(requested);
                            idle.set(idle_shutdown::wait(&applications, idle_shutdown::DISCONNECTED_GRACE, uninstalling));
                        }
                    }
                    Err(error) if !uninstall_probe_reported => {
                        eprintln!("Core could not check installer maintenance: {error}");
                        uninstall_probe_reported = true;
                    }
                    Err(_) => {}
                }
            }
            result = listener.accept(), if !uninstalling && connections.len() < alcomd_application::CLIENT_CONNECTION_LIMIT => {
                let stream = result?;
                let applications = Arc::clone(&applications);
                let maintenance = stop_admitting.subscribe();
                connections.spawn(async move {
                    let _ = serve_connection(stream, applications, maintenance).await;
                });
            }
            result = connections.join_next(), if !connections.is_empty() => {
                let _ = result;
                if connections.is_empty() {
                    idle.set(idle_shutdown::wait(&applications, idle_shutdown::DISCONNECTED_GRACE, uninstalling));
                }
            }
            () = &mut idle, if connections.is_empty() => {
                if discovery_tasks.is_empty() && repository_refresh_tasks.is_empty() {
                    if !uninstalling { break; }
                    let pending=applications.extension_runtime.maintenance().await;
                    if pending.is_empty(){break}
                    #[cfg(windows)]
                    if pending_report.0!=pending{
                        pending_report.1.take();
                        match alcomd_platform::report_windows_pending_backends(&std::env::current_exe()?,&pending){
                            Ok(report)=>pending_report=(pending,report),
                            Err(error)=>eprintln!("Could not report pending extension processes: {error}"),
                        }
                    }
                }
                idle.set(idle_shutdown::wait(&applications, idle_shutdown::DISCONNECTED_GRACE, uninstalling));
            }
            _ = discovery_tick.tick(), if !uninstalling => discovery_requested = true,
            () = applications.repository_refresh_requested.notified(), if !uninstalling && repository_refresh_tasks.is_empty() => {
                let maintenance = applications.repository_auto_refresh.clone();
                repository_refresh_tasks.spawn(async move {
                    // Keep first paint independent of refresh I/O and coalesce bursts of reads.
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    match maintenance.refresh_due().await {
                        Ok(outcomes) => {
                            for (id, result) in outcomes {
                                if let Err(code) = result {
                                    eprintln!("Automatic repository refresh {id} failed: {code:?}");
                                }
                            }
                        }
                        Err(error) => eprintln!("Automatic repository refresh unavailable: {:?}", error.code()),
                    }
                });
            }
            _ = repository_refresh_tasks.join_next(), if !repository_refresh_tasks.is_empty() => {}
            () = discovery_notify.notified(), if !uninstalling => discovery_requested = true,
            () = project_recovery_notify.notified(), if !uninstalling => discovery_requested = true,
            Ok(()) = commits.changed(), if !uninstalling => {
                let revision = commits.borrow_and_update().extensions_revision;
                if revision != extensions_revision {
                    extensions_revision = revision;
                    prune_repository_preferences(&applications.official_gui, &applications.store).await;
                }
            }
            _ = discovery_tasks.join_next(), if !discovery_tasks.is_empty() => {}
            result = &mut runtime_maintenance, if !uninstalling => return result,
        }
        if !uninstalling && discovery_requested && discovery_tasks.is_empty() {
            discovery_requested = false;
            let discovery = applications.project_discovery.clone();
            let store = applications.store.clone();
            discovery_tasks.spawn(async move {
                alcomd_application::with_log_caller(
                    store,
                    &AccessContext::local_owner(),
                    discovery.scan(),
                )
                .await
            });
        }
    }

    drop(runtime_maintenance);
    discovery_tasks.abort_all();
    repository_refresh_tasks.shutdown().await;
    while discovery_tasks.join_next().await.is_some() {}
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    let _ = applications.client_catalog.flush().await;
    applications
        .m6
        .shutdown_runtime(uninstalling)
        .await
        .map_err(|_| io::Error::other("Extension runtime shutdown failed"))?;
    Ok(())
}

fn bind_as_io(error: BindError) -> io::Error {
    match error {
        BindError::Io(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

#[derive(Clone)]
struct ConnectionState {
    role: Option<ConnectionRole>,
    connection_id: String,
    client_instance_id: Option<String>,
    actor: String,
    handshake_complete: bool,
    capabilities: HashSet<String>,
}

impl ConnectionState {
    fn complete_handshake(&mut self, action: &mut DispatchAction) {
        let Some(capabilities) = action.complete_handshake.take() else {
            return;
        };
        self.role = action.role;
        self.handshake_complete = true;
        self.capabilities = capabilities;
        self.client_instance_id = action.client_instance_id.take();
        let source = if self.is_mcp() { "MCP" } else { "Local IPC" };
        self.actor = connection_log_actor(source, action.reported.as_ref());
    }

    fn is_mcp(&self) -> bool {
        matches!(self.role, Some(ConnectionRole::Mcp))
    }

    fn is_transport_observer(&self) -> bool {
        matches!(self.role, Some(ConnectionRole::McpTransportObserver))
    }
}

fn connection_log_actor(source: &str, reported: Option<&alcomd_protocol::ClientInfo>) -> String {
    let Some(name) =
        reported.and_then(|client| alcomd_application::observed_client_name(&client.name))
    else {
        return source.to_owned();
    };
    // Persist display names only. Values that resemble paths, URLs, or credentials
    // remain connection observations and are omitted from the durable log label.
    let actor = format!("{source} · {name}");
    if actor.len() > alcomd_application::LOG_MAX_ACTOR_BYTES
        || name.contains(['/', '\\', ':', '=', '@'])
    {
        return source.to_owned();
    }
    actor
}

async fn serve_connection(
    mut stream: IpcStream,
    applications: Arc<Applications>,
    mut maintenance: tokio::sync::watch::Receiver<bool>,
) -> io::Result<()> {
    let mut state = ConnectionState {
        role: None,
        connection_id: OperationId::new().to_string(),
        client_instance_id: None,
        actor: "Local IPC".to_owned(),
        handshake_complete: false,
        capabilities: HashSet::new(),
    };
    let mut observed_connection = None;
    let result = async {
        loop {
            let payload = match read_connection_frame(&mut stream, &mut maintenance).await? {
                Some(payload) => payload,
                None => return Ok(()),
            };
            #[cfg(feature = "test-kill-gates")]
            let mcp_request = if state.is_mcp() {
                serde_json::from_slice::<Value>(&payload).ok()
            } else {
                None
            };
            #[cfg(feature = "test-kill-gates")]
            let mcp_method = mcp_request.as_ref().and_then(|v| v["method"].as_str());
            #[cfg(feature = "test-kill-gates")]
            if mcp_method == Some(alcomd_protocol::METHOD_PACKAGES_APPLY_PLAN) {
                applications
                    .mcp_apply_request_count
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            let is_tool_call=serde_json::from_slice::<Value>(&payload).is_ok_and(|v|matches!(v["method"].as_str(),Some(alcomd_protocol::METHOD_EXTENSION_MCP_TOOLS_CALL | alcomd_protocol::METHOD_EXTENSIONS_CLI_COMMANDS_INVOKE)));
            let mut action=if is_tool_call {
                // One in-flight typed RPC per connection. EOF revokes only this
                // invocation's authority; the detached finalizer preserves accepted work.
                let mut probe=[0u8;1];
                tokio::select! {
                    action=Box::pin(dispatch_payload(&payload,&state,&applications))=>action,
                    closed=tokio::io::AsyncReadExt::read(&mut stream,&mut probe)=>{closed?;return Ok(());}
                }
            }else{Box::pin(dispatch_payload(&payload,&state,&applications)).await};
            #[cfg(feature = "test-kill-gates")]
            let held_write = match mcp_method {
                Some(alcomd_protocol::METHOD_PACKAGES_APPLY_PLAN)
                    if action.response["result"]["operationId"].is_string() =>
                    Some(test_support::McpWriteResponseKind::Apply),
                Some(alcomd_protocol::METHOD_EXTENSION_MCP_TOOLS_CALL)
                    if action.response["result"]["operationIds"][0].is_string() =>
                    Some(test_support::McpWriteResponseKind::Apply),
                Some(alcomd_protocol::METHOD_BACKUPS_CREATE)
                    if action.response["result"]["operationId"].is_string() =>
                    Some(test_support::McpWriteResponseKind::Backup),
                Some(alcomd_protocol::METHOD_PROJECT_TEMPLATES_REMOVE)
                    if action.response["result"]["recordId"].is_string()
                        && action.response["result"]["revision"].is_u64() =>
                    Some(test_support::McpWriteResponseKind::TemplateRemoval),
                _ => None,
            };
            #[cfg(feature = "test-kill-gates")]
            if let Some(kind) = held_write {
                let gate = {
                    let mut slot = applications.mcp_write_response_gate.lock().await;
                    if slot.as_ref().is_some_and(|gate| gate.kind == kind) {
                        slot.take()
                    } else {
                        None
                    }
                };
                if let Some(gate) = gate
                    && gate.intercept(&mut stream, &action.response).await?
                {
                    return Ok(());
                }
            }
            state.complete_handshake(&mut action);
            // A request admitted before maintenance finishes dispatching. A
            // blocked reply can then close with the connection.
            let reply = async {
                if action.event_subscription.is_some() {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        write_json_frame(&mut stream, &action.response),
                    )
                    .await
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::TimedOut, "subscription ready timed out")
                    })?
                } else {
                    write_json_frame(&mut stream, &action.response).await
                }
            };
            tokio::select! {
                biased;
                result = reply => result?,
                _ = maintenance.wait_for(|stopping| *stopping) => return Ok(()),
            }
            if let Some(reported) = action.reported {
                let now = current_time_ms().unwrap_or(0);
                if state.is_mcp() {
                    applications.client_catalog.observe(
                        alcomd_protocol::ClientCatalogKind::Ai, [reported.name.as_str()], None);
                    observed_connection = Some(applications.mcp_runtime.connect(
                        state.connection_id.clone(), now));
                } else if !state.is_transport_observer() || reported.name == alcomd_platform::PRODUCT_MCP_CLIENT_NAME {
                    applications.client_catalog.observe(
                        alcomd_protocol::ClientCatalogKind::Native, [reported.name.as_str()],
                        Some(alcomd_protocol::ClientCatalogTransport::Ipc));
                    applications.client_registry.connect(
                        state.connection_id.clone(), now, Some(&reported.name));
                }
            }
            if let Some(subscription) = action.event_subscription {
                return tokio::select! {
                    biased;
                    _ = maintenance.wait_for(|stopping| *stopping) => Ok(()),
                    result = events_rpc::serve(&mut stream, subscription) => result,
                };
            }
            if action.close_after_response {
                return Ok(());
            }
        }
    }
    .await;
    applications.client_registry.closed(&state.connection_id);
    drop(observed_connection);
    applications.mcp_transport.forget(&state.connection_id);
    applications
        .m7
        .close_connection(&state.connection_id, current_time_ms().unwrap_or(0))
        .await;
    result
}

struct DispatchAction {
    role: Option<ConnectionRole>,
    response: Value,
    complete_handshake: Option<HashSet<String>>,
    client_instance_id: Option<String>,
    reported: Option<alcomd_protocol::ClientInfo>,
    close_after_response: bool,
    event_subscription: Option<alcomd_application::EventSubscription<StateStoreHandle>>,
}

async fn dispatch_payload(
    payload: &[u8],
    state: &ConnectionState,
    applications: &Applications,
) -> DispatchAction {
    let parsed_value: Value = match serde_json::from_slice(payload) {
        Ok(value) => value,
        Err(_) => return error_action(None, RpcError::invalid_request(), false),
    };
    let recovered_id = parsed_value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= alcomd_protocol::MAX_REQUEST_ID_BYTES)
        .map(str::to_owned);
    let request: RequestEnvelope = match serde_json::from_value(parsed_value) {
        Ok(request) => request,
        Err(_) => return error_action(recovered_id, RpcError::invalid_request(), false),
    };
    if request.validate().is_err() {
        return error_action(Some(request.id), RpcError::invalid_request(), false);
    }

    if request.method == METHOD_SYSTEM_HELLO {
        return dispatch_hello(request, state);
    }
    if !state.handshake_complete {
        return error_action(Some(request.id), RpcError::handshake_required(), false);
    }
    if state.is_transport_observer() {
        let access = AccessContext::new(
            alcomd_application::PrincipalId::parse("transport:mcp-transport-observer")
                .expect("fixed Principal"),
            [],
        );
        return m8_transport_rpc::dispatch(request, state, applications, &access);
    }
    let access = if state.is_mcp() {
        AccessContext::local_mcp().with_actor(state.actor.clone())
    } else {
        AccessContext::local_owner().with_actor(state.actor.clone())
    };
    let authentication = state
        .is_mcp()
        .then_some(alcomd_application::ToolAuthentication::LocalMcp);
    let public = alcomd_protocol::is_public_native_method(&request.method);
    let dispatch = dispatch_authenticated(request, state, applications, &access, payload, None);
    let action = if let Some(authentication) = authentication {
        alcomd_application::with_workflow_authentication(authentication, dispatch).await
    } else {
        dispatch.await
    };
    if public && !alcomd_protocol::has_safe_wire_numbers(&action.response) {
        return error_action(
            action.response["id"].as_str().map(str::to_owned),
            RpcError::internal(OperationId::new().to_string()),
            false,
        );
    }
    action
}

async fn dispatch_authenticated(
    request: RequestEnvelope,
    state: &ConnectionState,
    applications: &Applications,
    access: &AccessContext,
    payload: &[u8],
    extension: Option<&alcomd_application::ExtensionLogContext>,
) -> DispatchAction {
    let _observed_call = if access.is_mcp_client() {
        alcomd_application::ObservedCoreMethod::parse_static(&request.method).map(|method| {
            applications.mcp_runtime.begin_call(
                &state.connection_id,
                method,
                current_time_ms().unwrap_or(0),
            )
        })
    } else {
        None
    };
    #[cfg(feature = "test-kill-gates")]
    if access.is_mcp_client() && request.method == alcomd_protocol::METHOD_PROJECTS_LIST {
        let gate = applications.runtime_call_gate.lock().await.take();
        if let Some(gate) = gate {
            gate.intercept().await;
        }
    }
    if product_update_rpc::handles(&request.method) {
        return product_update_rpc::dispatch(request, applications, access).await;
    }
    if matches!(
        request.method.as_str(),
        alcomd_protocol::METHOD_IMPORT_PREVIEW | alcomd_protocol::METHOD_IMPORT_APPLY
    ) {
        return import_rpc::dispatch(request, state, applications, access, extension).await;
    }
    dispatch_business(request, state, applications, access, payload, extension).await
}

async fn dispatch_business(
    request: RequestEnvelope,
    state: &ConnectionState,
    applications: &Applications,
    access: &AccessContext,
    payload: &[u8],
    extension: Option<&alcomd_application::ExtensionLogContext>,
) -> DispatchAction {
    if let Some(method) = alcomd_application::ExternalMethod::parse(&request.method) {
        return external_write_rpc::dispatch(request, state, applications, access, method).await;
    }
    if request.method.starts_with("mcp.transport.") {
        return m8_transport_rpc::dispatch(request, state, applications, access);
    }
    if request.method.starts_with("clients.") {
        return client_registry_rpc::dispatch(request, state, applications, access).await;
    }
    if request.method.starts_with("desktop.") {
        return desktop_rpc::dispatch(request, state, applications, access).await;
    }
    if request.method == alcomd_protocol::METHOD_MCP_RUNTIME_SNAPSHOT {
        return m8_runtime_rpc::dispatch(request, state, applications, access);
    }
    if matches!(
        request.method.as_str(),
        alcomd_protocol::METHOD_MCP_PACKAGES_QUERY | alcomd_protocol::METHOD_MCP_PACKAGES_PLAN
    ) {
        return m8_packages_rpc::dispatch(request, state, applications, access, payload.len())
            .await;
    }
    if request.method == alcomd_protocol::METHOD_PROJECT_INVENTORY {
        return m8_project_assets_rpc::inventory(request, state, applications, access).await;
    }
    if matches!(
        request.method.as_str(),
        alcomd_protocol::METHOD_TEMPLATE_GET | alcomd_protocol::METHOD_TEMPLATE_EDIT
    ) {
        return m8_project_assets_rpc::templates(request, state, applications, access).await;
    }
    if matches!(
        request.method.as_str(),
        alcomd_protocol::METHOD_MCP_TOOLS_CATALOG
            | alcomd_protocol::METHOD_EXTENSION_MCP_TOOLS_CALL
            | alcomd_protocol::METHOD_EXTENSIONS_CLI_COMMANDS_LIST
            | alcomd_protocol::METHOD_EXTENSIONS_CLI_COMMANDS_INVOKE
    ) {
        return m8_tools_rpc::dispatch(request, state, applications, access).await;
    }
    let repository_read = matches!(
        request.method.as_str(),
        alcomd_protocol::METHOD_PACKAGES_QUERY_PROJECT_CANDIDATES
            | alcomd_protocol::METHOD_REPOSITORIES_LIST
            | alcomd_protocol::METHOD_REPOSITORIES_GET
            | alcomd_protocol::METHOD_REPOSITORIES_LIST_PACKAGES
    );
    let action = if m7_candidates_rpc::oversized_candidate_frame(&request.method, payload) {
        m7_candidates_rpc::failure(
            request.id,
            alcomd_application::CandidateQueryError::LimitExceeded,
        )
    } else if request.method == METHOD_SYSTEM_STATUS {
        dispatch_status(request, state)
    } else if let Some(context) = extension {
        alcomd_application::with_extension_log_caller(
            applications.store.clone(),
            access,
            context,
            Box::pin(dispatch_m2(request, state, applications, access)),
        )
        .await
    } else {
        alcomd_application::with_log_caller(
            applications.store.clone(),
            access,
            Box::pin(dispatch_m2(request, state, applications, access)),
        )
        .await
    };
    // A successful read only hints a separate Core maintenance command. Invalid or
    // unauthorized requests cannot trigger network access; query implementations stay pure.
    if repository_read && action.response.get("result").is_some() {
        applications.repository_refresh_requested.notify_one();
    }
    action
}

fn supported_capabilities() -> &'static [&'static str] {
    &[
        alcomd_protocol::CAPABILITY_CLIENTS_CATALOG_V1,
        alcomd_protocol::CAPABILITY_CLIENTS_CONNECTIONS_V1,
        alcomd_protocol::CAPABILITY_DESKTOP_ACTIONS_V1,
        alcomd_protocol::CAPABILITY_MCP_RUNTIME_READ_V1,
        alcomd_protocol::CAPABILITY_MCP_EXTENSION_TOOLS_V1,
        alcomd_protocol::CAPABILITY_EXTENSION_CLI_COMMANDS_V1,
        alcomd_protocol::CAPABILITY_MCP_TOOLS_NOTIFICATIONS_V1,
        alcomd_protocol::CAPABILITY_MCP_PACKAGES_CATALOG_PLAN_V1,
        alcomd_protocol::CAPABILITY_PROJECT_INVENTORY_V1,
        alcomd_protocol::CAPABILITY_MCP_TRANSPORT_REPORT_V1,
        alcomd_protocol::CAPABILITY_MCP_TRANSPORT_READ_V1,
        CAPABILITY_STATE_CHECK_V1,
        CAPABILITY_OPERATIONS_V1,
        CAPABILITY_EVENTS_REPLAY_V1,
        alcomd_protocol::CAPABILITY_EVENTS_LIVE_V1,
        alcomd_protocol::CAPABILITY_LOGS_READ_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_READ_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_REGISTRY_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_INITIALIZE_VPM_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_COPY_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_DELETE_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_UNITY_MIGRATION_V1,
        alcomd_protocol::CAPABILITY_REPOSITORIES_READ_V1,
        alcomd_protocol::CAPABILITY_REPOSITORIES_REGISTRY_V1,
        alcomd_protocol::CAPABILITY_REPOSITORIES_LIST_FILES_V1,
        alcomd_protocol::CAPABILITY_REPOSITORIES_LIST_IMPORT_V1,
        alcomd_protocol::CAPABILITY_PACKAGES_PLAN_V1,
        alcomd_protocol::CAPABILITY_PACKAGES_CANDIDATES_V1,
        alcomd_protocol::CAPABILITY_PACKAGES_APPLY_V1,
        alcomd_protocol::CAPABILITY_PACKAGES_USER_PACKAGES_V1,
        alcomd_protocol::CAPABILITY_UNITY_READ_V1,
        alcomd_protocol::CAPABILITY_UNITY_MANAGE_V1,
        alcomd_protocol::CAPABILITY_UNITY_LAUNCH_V1,
        alcomd_protocol::CAPABILITY_UNITY_HUB_OPEN_V1,
        alcomd_protocol::CAPABILITY_PROJECTS_CREATE_V1,
        alcomd_protocol::CAPABILITY_PROJECT_TEMPLATES_V1,
        alcomd_protocol::CAPABILITY_TEMPLATE_EDIT_V1,
        alcomd_protocol::CAPABILITY_BACKUPS_CREATE_V1,
        alcomd_protocol::CAPABILITY_BACKUPS_RESTORE_V1,
        alcomd_protocol::CAPABILITY_EXTENSIONS_LIFECYCLE_V1,
        alcomd_protocol::CAPABILITY_EXTENSIONS_REMOTE_INSTALL_V1,
        alcomd_protocol::CAPABILITY_EXTENSIONS_PAGES_V1,
    ]
}

fn dispatch_hello(request: RequestEnvelope, state: &ConnectionState) -> DispatchAction {
    if state.handshake_complete {
        return error_action(
            Some(request.id),
            RpcError::handshake_already_completed(),
            false,
        );
    }
    let hello: HelloParams = match serde_json::from_value(request.params) {
        Ok(hello) => hello,
        Err(_) => {
            return error_action(Some(request.id), RpcError::invalid_request(), false);
        }
    };
    if hello.validate().is_err() {
        return error_action(Some(request.id), RpcError::invalid_request(), false);
    }
    if hello.rpc_version != RPC_VERSION {
        return error_action(
            Some(request.id),
            RpcError::rpc_version_unsupported(hello.rpc_version),
            true,
        );
    }
    let role = hello.connection_role;
    let transport_observer = matches!(role, Some(ConnectionRole::McpTransportObserver));
    let supported = supported_capabilities();
    let client_instance_id = hello.client.instance_id.clone();
    let capabilities = hello
        .capabilities
        .into_iter()
        .filter(|capability| {
            supported.contains(&capability.as_str())
                && (!transport_observer
                    || capability == alcomd_protocol::CAPABILITY_MCP_TRANSPORT_REPORT_V1)
                && (transport_observer
                    || capability != alcomd_protocol::CAPABILITY_MCP_TRANSPORT_REPORT_V1)
        })
        .collect::<HashSet<_>>();
    let mut result_capabilities = capabilities.iter().cloned().collect::<Vec<_>>();
    result_capabilities.sort();
    let mut action = success_action(
        request.id,
        HelloResult::ready(result_capabilities, alcomd_store::CURRENT_DATA_SCHEMA),
        Some(capabilities),
    );
    action.client_instance_id = Some(client_instance_id);
    action.role = role;
    action.reported = Some(hello.client);
    action
}

fn dispatch_status(request: RequestEnvelope, state: &ConnectionState) -> DispatchAction {
    if request
        .params
        .as_object()
        .is_none_or(|params| !params.is_empty())
    {
        return error_action(Some(request.id), RpcError::invalid_request(), false);
    }
    let application_status = alcomd_application::system_status();
    let mut capabilities = state.capabilities.iter().cloned().collect::<Vec<_>>();
    capabilities.sort();
    success_action(
        request.id,
        SystemStatusResult {
            product: alcomd_protocol::PRODUCT_FAMILY.to_owned(),
            daemon_version: env!("CARGO_PKG_VERSION").to_owned(),
            rpc_version: RPC_VERSION,
            state: application_status.state().as_str().to_owned(),
            capabilities,
        },
        None,
    )
}

async fn dispatch_m2(
    request: RequestEnvelope,
    state: &ConnectionState,
    applications: &Applications,
    access: &AccessContext,
) -> DispatchAction {
    let application = &applications.m2;
    match request.method.as_str() {
        alcomd_protocol::METHOD_LOGS_READ => {
            logs_rpc::dispatch(request, state, &applications.store, access).await
        }
        alcomd_protocol::METHOD_EVENTS_SUBSCRIBE => {
            events_rpc::dispatch(request, state, application, access)
        }
        METHOD_STATE_CHECK => {
            if let Some(action) = require_capability(&request.id, state, CAPABILITY_STATE_CHECK_V1)
            {
                return action;
            }
            let params: StateCheckParams = match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(_) => return invalid(request.id),
            };
            let key = match IdempotencyKey::parse(params.idempotency_key) {
                Ok(key) => key,
                Err(_) => return invalid(request.id),
            };
            match application.state_check(access, key).await {
                Ok(outcome) => success_action(
                    request.id,
                    OperationAccepted {
                        operation_id: outcome.operation_id.to_string(),
                        replayed: outcome.replayed,
                    },
                    None,
                ),
                Err(error) => application_error(request.id, error),
            }
        }
        METHOD_OPERATIONS_GET => {
            if let Some(action) = require_capability(&request.id, state, CAPABILITY_OPERATIONS_V1) {
                return action;
            }
            let params: OperationsGetParams = match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(_) => return invalid(request.id),
            };
            let operation_id = match OperationId::parse(&params.operation_id) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            match application
                .get_operation(access, operation_id, params.include_progress_items)
                .await
            {
                Ok(operation) => match operation_snapshot(operation) {
                    Ok(operation) => success_action(request.id, operation, None),
                    Err(error) => error_action(Some(request.id), error, false),
                },
                Err(error) => application_error(request.id, error),
            }
        }
        METHOD_OPERATIONS_LIST => {
            if let Some(action) = require_capability(&request.id, state, CAPABILITY_OPERATIONS_V1) {
                return action;
            }
            let params: OperationsListParams = match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(_) => return invalid(request.id),
            };
            let cursor = match params.cursor.map(cursor_from_rpc).transpose() {
                Ok(cursor) => cursor,
                Err(()) => return invalid(request.id),
            };
            match application
                .list_operations(
                    access,
                    cursor,
                    params.limit.unwrap_or(100),
                    params.active_only,
                )
                .await
            {
                Ok(page) => {
                    let operations = page
                        .operations
                        .into_iter()
                        .map(operation_snapshot)
                        .collect::<Result<Vec<_>, _>>();
                    match operations {
                        Ok(operations) => success_action(
                            request.id,
                            OperationsListResult {
                                operations,
                                next_cursor: page.next_cursor.map(cursor_to_rpc),
                                active_count: page.active_count,
                            },
                            None,
                        ),
                        Err(error) => error_action(Some(request.id), error, false),
                    }
                }
                Err(error) => application_error(request.id, error),
            }
        }
        METHOD_OPERATIONS_CANCEL => {
            if let Some(action) = require_capability(&request.id, state, CAPABILITY_OPERATIONS_V1) {
                return action;
            }
            let params: OperationsCancelParams = match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(_) => return invalid(request.id),
            };
            let operation_id = match OperationId::parse(&params.operation_id) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            let revision = match Revision::new(params.expected_revision) {
                Some(value) => value,
                None => return invalid(request.id),
            };
            let key = match IdempotencyKey::parse(params.idempotency_key) {
                Ok(value) => value,
                Err(_) => return invalid(request.id),
            };
            match application
                .cancel_operation(access, operation_id, revision, key)
                .await
            {
                Ok((operation, replayed)) => match operation_snapshot(operation) {
                    Ok(operation) => success_action(
                        request.id,
                        OperationWriteResult {
                            operation,
                            replayed,
                        },
                        None,
                    ),
                    Err(error) => error_action(Some(request.id), error, false),
                },
                Err(error) => application_error(request.id, error),
            }
        }
        METHOD_EVENTS_LIST => {
            if let Some(action) =
                require_capability(&request.id, state, CAPABILITY_EVENTS_REPLAY_V1)
            {
                return action;
            }
            let params: EventsListParams = match serde_json::from_value(request.params) {
                Ok(params) => params,
                Err(_) => return invalid(request.id),
            };
            match application
                .list_events(access, params.after_sequence, params.limit.unwrap_or(100))
                .await
            {
                Ok(page) => {
                    let events = page
                        .events
                        .into_iter()
                        .map(event_to_rpc)
                        .collect::<Result<Vec<_>, _>>();
                    match events {
                        Ok(events) => success_action(
                            request.id,
                            EventsListResult {
                                events,
                                next_sequence: page.next_sequence,
                            },
                            None,
                        ),
                        Err(error) => error_action(Some(request.id), error, false),
                    }
                }
                Err(error) => application_error(request.id, error),
            }
        }
        _ if matches!(
            request.method.as_str(),
            alcomd_protocol::METHOD_SETTINGS_GET
        ) =>
        {
            m7_official_rpc::dispatch(request, state, &applications.official_gui, access).await
        }
        alcomd_protocol::METHOD_PACKAGES_QUERY_PROJECT_CANDIDATES => {
            m7_candidates_rpc::dispatch(request, state, &applications.candidates, access).await
        }
        _ if request.method.starts_with("packages.userPackages.") => {
            m7_user_packages_rpc::dispatch(request, state, &applications.user_packages, access)
                .await
        }
        _ if request.method.starts_with("packages.") => {
            m4_rpc::dispatch(request, state, &applications.m4, access).await
        }
        alcomd_protocol::METHOD_PROJECTS_REGISTER
        | alcomd_protocol::METHOD_PROJECTS_CREATE
        | alcomd_protocol::METHOD_PROJECTS_PLAN_COPY => {
            project_paths_rpc::dispatch(request, state, applications, access).await
        }
        alcomd_protocol::METHOD_PROJECTS_APPLY_COPY => {
            m7_copy_rpc::dispatch(request, state, &applications.project_copy, access).await
        }
        _ if matches!(
            request.method.as_str(),
            alcomd_protocol::METHOD_PROJECTS_PLAN_DELETE_DIRECTORY
                | alcomd_protocol::METHOD_PROJECTS_APPLY_DELETE_DIRECTORY
        ) =>
        {
            m7_delete_rpc::dispatch(request, state, &applications.project_delete, access).await
        }
        _ if matches!(
            request.method.as_str(),
            alcomd_protocol::METHOD_PROJECTS_PLAN_UNITY_MIGRATION
                | alcomd_protocol::METHOD_PROJECTS_APPLY_UNITY_MIGRATION
        ) =>
        {
            m7_unity_migration_rpc::dispatch(request, state, &applications.unity_migration, access)
                .await
        }
        _ if request.method.starts_with("unity.") => {
            m5_rpc::dispatch(request, state, &applications.m5, access).await
        }
        alcomd_protocol::METHOD_PROJECT_TEMPLATES_LIST
        | alcomd_protocol::METHOD_PROJECT_TEMPLATES_SAVE
        | alcomd_protocol::METHOD_PROJECT_TEMPLATES_EXPORT
        | alcomd_protocol::METHOD_PROJECT_TEMPLATES_REMOVE => {
            project_create_rpc::dispatch(request, state, &applications.project_create, access).await
        }
        _ if request.method.starts_with("backups.") => {
            m5_backup_rpc::dispatch(request, state, &applications.backups, access).await
        }
        _ if request.method.starts_with("extensions.") => {
            if matches!(
                request.method.as_str(),
                alcomd_protocol::METHOD_EXTENSIONS_PAGES_OPEN
                    | alcomd_protocol::METHOD_EXTENSIONS_PAGES_REFRESH
                    | alcomd_protocol::METHOD_EXTENSIONS_PAGES_DISPATCH
                    | alcomd_protocol::METHOD_EXTENSIONS_PAGES_CLOSE
            ) {
                m7_rpc::dispatch(request, state, applications, access).await
            } else {
                let disabling = request.method == alcomd_protocol::METHOD_EXTENSIONS_DISABLE;
                let action = m6_rpc::dispatch(request, state, &applications.m6, access).await;
                if disabling && action.response.get("result").is_some() {
                    prune_repository_preferences(&applications.official_gui, &applications.store)
                        .await;
                }
                action
            }
        }
        _ if matches!(
            request.method.as_str(),
            alcomd_protocol::METHOD_REPOSITORIES_LIST_IMPORT_INSPECT
                | alcomd_protocol::METHOD_REPOSITORIES_LIST_IMPORT_PREVIEW
                | alcomd_protocol::METHOD_REPOSITORIES_LIST_IMPORT_LIST_PACKAGES
                | alcomd_protocol::METHOD_REPOSITORIES_LIST_IMPORT_APPLY
                | alcomd_protocol::METHOD_REPOSITORIES_LIST_IMPORT_CANCEL
                | alcomd_protocol::METHOD_REPOSITORIES_PREVIEW_LIST_EXPORT
        ) =>
        {
            repository_list_rpc::dispatch(
                request,
                state,
                &applications.repository_lists,
                &applications.m3,
                access,
            )
            .await
        }
        alcomd_protocol::METHOD_PROJECTS_REFRESH_ALL => {
            m3_rpc::refresh_all_projects(
                request,
                state,
                &applications.m3,
                &applications.project_discovery,
                access,
            )
            .await
        }
        alcomd_protocol::METHOD_PROJECTS_INITIALIZE_VPM => {
            m3_rpc::initialize_vpm(request, state, &applications.m3, &applications.m5, access).await
        }
        _ => m3_rpc::dispatch(request, state, &applications.m3, access).await,
    }
}

fn require_capability(
    id: &str,
    state: &ConnectionState,
    capability: &str,
) -> Option<DispatchAction> {
    (!state.capabilities.contains(capability)).then(|| {
        error_action(
            Some(id.to_owned()),
            RpcError::capability_required(capability),
            false,
        )
    })
}

fn operation_snapshot(record: OperationRecord) -> Result<Operation, RpcError> {
    use alcomd_application::{WorkStage, WorkUnit};
    use alcomd_protocol::{PackageProgress, PackageStage, ProgressUnit};
    let measurement = record.measurement.as_ref();
    // A weighted checkpoint carries no work counter. Do not turn a percentage
    // into a second, fictitious number of steps alongside the overall bar.
    let counter =
        measurement.filter(|value| value.unit != WorkUnit::Percent || value.total.is_some());
    let overall_percent = record.overall_percent();
    let progress = if measurement.is_some()
        || record.progress_phase.is_some()
        || record.worker_phase.is_some()
        || overall_percent.is_some()
    {
        let phase = if measurement
            .is_some_and(|m| m.unit == WorkUnit::Packages && m.completed < m.total.unwrap_or(0))
            && !record.state.is_terminal()
        {
            OperationPhase::PreparingPackages
        } else if record.worker_phase.as_deref() == Some("archive_verified")
            && measurement.is_some_and(|m| m.unit == WorkUnit::Bytes)
            && !record.state.is_terminal()
        {
            OperationPhase::Extracting
        } else if measurement.is_some_and(|m| m.unit == WorkUnit::Steps)
            && record.progress_phase == Some(alcomd_application::FilesystemPhase::Accepted)
        {
            OperationPhase::Processing
        } else if let Some(phase) = record
            .worker_phase
            .as_deref()
            .or_else(|| record.progress_phase.map(|p| p.as_str()))
        {
            serde_json::from_value(serde_json::Value::String(phase.to_owned()))
                .map_err(|_| RpcError::internal(OperationId::new().to_string()))?
        } else if record.kind == "extensions.invoke" {
            OperationPhase::ExtensionReport
        } else {
            OperationPhase::Processing
        };
        let items = measurement
            .map(|value| value.items.as_slice())
            .unwrap_or_default();
        let package_activity = measurement.and_then(|m| m.activity).map(|activity| {
            if record.state.is_terminal() {
                alcomd_protocol::PackageActivity::default()
            } else {
                alcomd_protocol::PackageActivity {
                    downloading: activity.downloading,
                    verifying: activity.verifying,
                    extracting: activity.extracting,
                }
            }
        });
        let unit = |value| match value {
            WorkUnit::Bytes => ProgressUnit::Bytes,
            WorkUnit::Files => ProgressUnit::Files,
            WorkUnit::Packages => ProgressUnit::Packages,
            WorkUnit::Percent => ProgressUnit::Percent,
            WorkUnit::Steps => ProgressUnit::Steps,
            WorkUnit::Tasks => ProgressUnit::Tasks,
        };
        Some(OperationProgress {
            waiting_for: if record.state.is_terminal() {
                None
            } else {
                use alcomd_application::WorkWait;
                use alcomd_protocol::ProgressWait;
                match measurement.and_then(|m| m.waiting) {
                    Some(WorkWait::ResourceLock) => Some(ProgressWait::ResourceLock),
                    Some(WorkWait::FileInventory) => Some(ProgressWait::FileInventory),
                    None if phase == OperationPhase::UnityStarted => Some(ProgressWait::Unity),
                    None if phase == OperationPhase::Draining => {
                        Some(ProgressWait::ExtensionBackend)
                    }
                    None => None,
                }
            },
            children: measurement
                .into_iter()
                .flat_map(|m| &m.children)
                .map(|child| alcomd_protocol::ChildProgress {
                    id: child.id,
                    title: child.title.clone(),
                    weight: child.weight,
                    completed: child.work.map(|w| w.completed),
                    total: child.work.and_then(|w| w.total),
                    percent: child.work.and_then(|w| w.percentage()),
                    unit: child.work.map(|w| unit(w.unit)),
                })
                .collect(),
            phase,
            revision: record.progress_revision,
            overall_percent,
            // Success seals the overall bar. A counter is always the last
            // measured amount, including for partially reported child tasks.
            completed: counter.map(|value| value.completed),
            total: counter.and_then(|value| value.total),
            unit: counter.map(|value| unit(value.unit)),
            active_items: package_activity
                .map(|counts| counts.downloading + counts.verifying + counts.extracting),
            package_activity,
            items: items
                .iter()
                .map(|item| PackageProgress {
                    package_id: item.package_id.clone(),
                    stage: match item.stage {
                        WorkStage::Pending => PackageStage::Pending,
                        WorkStage::Downloading => PackageStage::Downloading,
                        WorkStage::Verifying => PackageStage::Verifying,
                        WorkStage::Extracting => PackageStage::Extracting,
                        WorkStage::Ready => PackageStage::Ready,
                    },
                    percent: item.percent,
                    completed: item.completed,
                    total: item.total,
                })
                .collect(),
        })
    } else {
        None
    };
    let result = record
        .result_json
        .map(|json| serde_json::from_str(&json))
        .transpose()
        .map_err(|_| RpcError::internal(OperationId::new().to_string()))?;
    Ok(Operation {
        operation_id: record.operation_id.to_string(),
        kind: record.kind,
        state: match record.state {
            DomainState::Queued => OperationState::Queued,
            DomainState::Planning => OperationState::Planning,
            DomainState::WaitingForInput => OperationState::WaitingForInput,
            DomainState::Running => OperationState::Running,
            DomainState::Cancelling => OperationState::Cancelling,
            DomainState::Succeeded => OperationState::Succeeded,
            DomainState::Failed => OperationState::Failed,
            DomainState::Cancelled => OperationState::Cancelled,
            DomainState::Interrupted => OperationState::Interrupted,
            DomainState::Recovering => OperationState::Recovering,
        },
        revision: record.revision.get(),
        created_at_ms: record.created_at_ms,
        updated_at_ms: record.updated_at_ms,
        started_at_ms: record.started_at_ms,
        completed_at_ms: record.completed_at_ms,
        result,
        error_code: record.error_code,
        diagnostic_id: record.diagnostic_id,
        progress,
    })
}

fn event_to_rpc(record: ApplicationEvent) -> Result<Event, RpcError> {
    let payload = serde_json::from_str(&record.payload_json)
        .map_err(|_| RpcError::internal(OperationId::new().to_string()))?;
    Ok(Event {
        sequence: record.sequence,
        event_id: record.event_id,
        kind: record.kind,
        aggregate_kind: record.aggregate_kind,
        aggregate_id: record.aggregate_id,
        aggregate_revision: record.aggregate_revision.get(),
        occurred_at_ms: record.occurred_at_ms,
        payload,
    })
}

fn cursor_from_rpc(cursor: OperationsListCursor) -> Result<OperationCursor, ()> {
    Ok(OperationCursor {
        created_at_ms: cursor.created_at_ms,
        operation_id: OperationId::parse(&cursor.operation_id).map_err(|_| ())?,
    })
}

fn cursor_to_rpc(cursor: OperationCursor) -> OperationsListCursor {
    OperationsListCursor {
        created_at_ms: cursor.created_at_ms,
        operation_id: cursor.operation_id.to_string(),
    }
}

fn application_rpc_error(error: ApplicationError) -> RpcError {
    match error {
        ApplicationError::PermissionDenied => RpcError::permission_denied(),
        ApplicationError::InvalidInput => RpcError::invalid_request(),
        ApplicationError::Store(error) => match error.kind() {
            StoreErrorKind::PermissionDenied => RpcError::permission_denied(),
            StoreErrorKind::OperationNotFound => RpcError::operation_not_found(),
            StoreErrorKind::RevisionConflict => RpcError::revision_conflict(),
            StoreErrorKind::IdempotencyConflict => RpcError::idempotency_conflict(),
            StoreErrorKind::OperationNotCancellable => RpcError::operation_not_cancellable(),
            StoreErrorKind::Unavailable => RpcError::store_unavailable(),
            StoreErrorKind::CorruptState => RpcError::internal(OperationId::new().to_string()),
        },
    }
}

fn application_error(id: String, error: ApplicationError) -> DispatchAction {
    error_action(Some(id), application_rpc_error(error), false)
}

fn invalid(id: String) -> DispatchAction {
    error_action(Some(id), RpcError::invalid_request(), false)
}

fn success_action<T: serde::Serialize>(
    id: String,
    result: T,
    handshake: Option<HashSet<String>>,
) -> DispatchAction {
    let result = serde_json::to_value(result).expect("approved response DTOs must serialize");
    success_value(id, result, handshake)
}

// Share envelope construction across DTOs and move the serialized result without copying it.
#[inline(never)]
fn success_value(
    id: String,
    result: serde_json::Value,
    handshake: Option<HashSet<String>>,
) -> DispatchAction {
    let mut fields = serde_json::Map::new();
    fields.insert("id".into(), serde_json::Value::String(id));
    fields.insert("result".into(), result);
    let response = serde_json::Value::Object(fields);
    DispatchAction {
        role: None,
        response,
        complete_handshake: handshake,
        client_instance_id: None,
        reported: None,
        close_after_response: false,
        event_subscription: None,
    }
}

fn error_action(id: Option<String>, error: RpcError, close: bool) -> DispatchAction {
    let response = serde_json::to_value(ErrorResponse { id, error })
        .expect("approved error DTO must serialize");
    DispatchAction {
        role: None,
        response,
        complete_handshake: None,
        client_instance_id: None,
        reported: None,
        close_after_response: close,
        event_subscription: None,
    }
}

async fn read_connection_frame(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
    maintenance: &mut tokio::sync::watch::Receiver<bool>,
) -> io::Result<Option<Vec<u8>>> {
    tokio::select! {
        biased;
        _ = maintenance.wait_for(|stopping| *stopping) => Ok(None),
        frame = read_frame(stream) => frame,
    }
}

async fn read_frame(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
) -> io::Result<Option<Vec<u8>>> {
    let mut prefix = [0_u8; 4];
    let count = stream.read(&mut prefix[..1]).await?;
    if count == 0 {
        return Ok(None);
    }
    stream.read_exact(&mut prefix[1..]).await?;
    let length = decode_frame_length(prefix)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut payload = vec![0_u8; length];
    stream.read_exact(&mut payload).await?;
    Ok(Some(payload))
}

async fn write_json_frame(stream: &mut IpcStream, value: &Value) -> io::Result<()> {
    let payload = serde_json::to_vec(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let frame = encode_frame(&payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    stream.write_all(&frame).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn uninstall_stops_waiting_for_an_incomplete_request_frame() {
        let (mut client, mut server) = tokio::io::duplex(128);
        let (request_uninstall, mut maintenance) = tokio::sync::watch::channel(false);
        let frame = encode_frame(br#"{"id":"pending"}"#).expect("encode request");
        client
            .write_all(&frame[..1])
            .await
            .expect("send a partial request");
        let mut incoming = Box::pin(read_connection_frame(&mut server, &mut maintenance));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), &mut incoming)
                .await
                .is_err(),
            "a partial request must remain incomplete"
        );
        request_uninstall.send_replace(true);
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(1), incoming)
                .await
                .expect("installer drain should wake the reader")
                .expect("close the connection without accepting a partial request"),
            None
        );

        let (mut client, mut server) = tokio::io::duplex(128);
        let mut maintenance = request_uninstall.subscribe();
        client.write_all(&frame).await.expect("queue a new request");
        assert_eq!(
            read_connection_frame(&mut server, &mut maintenance)
                .await
                .expect("close even if a frame is already queued"),
            None
        );
    }

    #[test]
    fn log_actor_distinguishes_names_within_each_source_without_storing_unsafe_labels() {
        let actor = |source, name: &str| {
            connection_log_actor(
                source,
                Some(&alcomd_protocol::ClientInfo {
                    name: name.to_owned(),
                    version: "test".to_owned(),
                    instance_id: "test".to_owned(),
                }),
            )
        };
        assert_eq!(actor("Local IPC", " Core "), "Local IPC · Core");
        assert_eq!(actor("MCP", "客户端"), "MCP · 客户端");
        for invalid in [
            "",
            "C:\\private\\client.exe",
            "secret=value",
            "name\nnext",
            &"项".repeat(32),
        ] {
            assert_eq!(actor("Local IPC", invalid), "Local IPC");
        }
    }

    #[test]
    fn observer_handshake_negotiates_only_reporting_and_never_selects_business_role() {
        let state = ConnectionState {
            role: None,
            connection_id: "observer-handshake".into(),
            client_instance_id: None,
            actor: "Local IPC".into(),
            handshake_complete: false,
            capabilities: HashSet::new(),
        };
        let action = dispatch_hello(
            RequestEnvelope {
                id: "observer".into(),
                method: METHOD_SYSTEM_HELLO.into(),
                params: serde_json::json!({
                    "rpcVersion": RPC_VERSION,
                    "client": {"name":"adapter","version":"1","instanceId":"test"},
                    "capabilities": [CAPABILITY_STATE_CHECK_V1, alcomd_protocol::CAPABILITY_MCP_TRANSPORT_REPORT_V1],
                    "connectionRole": "mcp-transport-observer",
                }),
            },
            &state,
        );
        assert!(matches!(
            action.role,
            Some(ConnectionRole::McpTransportObserver)
        ));
        assert_eq!(
            action.complete_handshake,
            Some(HashSet::from([
                alcomd_protocol::CAPABILITY_MCP_TRANSPORT_REPORT_V1.to_owned()
            ]))
        );
    }

    #[test]
    fn hello_dispatch_advertises_the_current_store_schema_and_negotiated_capabilities() {
        let state = ConnectionState {
            role: None,
            connection_id: "schema-handshake-test".to_owned(),
            client_instance_id: None,
            actor: "Local IPC".to_owned(),
            handshake_complete: false,
            capabilities: HashSet::new(),
        };
        let requested = [
            CAPABILITY_STATE_CHECK_V1,
            alcomd_protocol::CAPABILITY_CLIENTS_CONNECTIONS_V1,
            alcomd_protocol::CAPABILITY_MCP_EXTENSION_TOOLS_V1,
            "unsupported.test-capability",
        ];
        let action = dispatch_hello(
            RequestEnvelope {
                id: "schema-handshake".to_owned(),
                method: METHOD_SYSTEM_HELLO.to_owned(),
                params: serde_json::json!({
                    "rpcVersion": RPC_VERSION,
                    "client": {
                        "name": "schema-handshake-test",
                        "version": "1.0.0",
                        "instanceId": "schema-handshake-instance"
                    },
                    "capabilities": requested
                }),
            },
            &state,
        );
        let response: alcomd_protocol::SuccessResponse<HelloResult> =
            serde_json::from_value(action.response).expect("successful typed hello response");
        assert_eq!(response.id, "schema-handshake");
        assert_eq!(
            response.result.data_schema,
            alcomd_store::CURRENT_DATA_SCHEMA
        );
        assert_eq!(
            response.result.config_schema,
            alcomd_protocol::CONFIG_SCHEMA_VERSION
        );
        assert_eq!(
            response.result.capabilities,
            [
                alcomd_protocol::CAPABILITY_CLIENTS_CONNECTIONS_V1,
                alcomd_protocol::CAPABILITY_MCP_EXTENSION_TOOLS_V1,
                CAPABILITY_STATE_CHECK_V1,
            ]
        );
        assert_eq!(
            action.complete_handshake,
            Some(HashSet::from([
                CAPABILITY_STATE_CHECK_V1.to_owned(),
                alcomd_protocol::CAPABILITY_CLIENTS_CONNECTIONS_V1.to_owned(),
                alcomd_protocol::CAPABILITY_MCP_EXTENSION_TOOLS_V1.to_owned(),
            ]))
        );
        assert_eq!(
            action.client_instance_id.as_deref(),
            Some("schema-handshake-instance")
        );
        assert!(!action.close_after_response);
    }
}
