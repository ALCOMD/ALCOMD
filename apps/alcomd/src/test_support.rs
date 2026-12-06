//! Test-only startup and ownership of the real per-user daemon endpoint.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use alcomd_platform::{BindError, DataConfig, IpcConfig, IpcListener};
use tokio::sync::Mutex;
use tokio::task::{JoinError, JoinHandle};

static TEST_DATA_SEQUENCE: AtomicU64 = AtomicU64::new(1);

// This module is compiled only with test-kill-gates. Keep the existing bounded
// timeout diagnostics here; Portable UI runtime code has no logging sink.
pub(crate) fn trace_host_ui_dispatch_expired() {
    eprintln!("test Host UI dispatch limit: remaining_ms=0");
}

pub(crate) fn trace_host_invocation_deadline(export: &str, timeout: std::time::Duration) {
    eprintln!(
        "test Host invocation deadline: export={export} budget_ms={}",
        timeout.as_millis()
    );
}

pub(crate) fn trace_host_read_limit(
    phase: &str,
    timeout: std::time::Duration,
    reason: &std::sync::mpsc::RecvTimeoutError,
) {
    eprintln!(
        "test Host read limit: phase={phase} budget_ms={} reason={reason}",
        timeout.as_millis()
    );
}

/// A ready test daemon that retains endpoint ownership until the handle drops.
///
/// Keeping the listener separate from the serving task prevents a failed task
/// from releasing the endpoint while a test is still connecting clients.
#[must_use = "keep the test daemon alive until its clients have finished"]
pub struct TestDaemon {
    task: JoinHandle<Result<(), BindError>>,
    _listener: Arc<Mutex<IpcListener>>,
    applications: Arc<super::Applications>,
}

/// Records calls from the real Core desktop use case without opening a system application.
#[derive(Debug, Default)]
pub struct ObservedDesktop {
    pub calls: std::sync::Mutex<Vec<(String, Option<PathBuf>)>>,
}

impl alcomd_platform::desktop::DesktopDriver for ObservedDesktop {
    fn open_unity_download(&self) -> Result<(), alcomd_platform::desktop::DesktopError> {
        self.calls
            .lock()
            .expect("desktop recorder lock")
            .push(("download".into(), None));
        Ok(())
    }

    fn open_directory(
        &self,
        path: &std::path::Path,
    ) -> Result<(), alcomd_platform::desktop::DesktopError> {
        self.calls
            .lock()
            .expect("desktop recorder lock")
            .push(("directory".into(), Some(path.to_owned())));
        Ok(())
    }

    fn focus_unity(
        &self,
        path: &std::path::Path,
    ) -> Result<(), alcomd_platform::desktop::DesktopError> {
        self.calls
            .lock()
            .expect("desktop recorder lock")
            .push(("focus".into(), Some(path.to_owned())));
        Ok(())
    }
}

impl TestDaemon {
    pub fn observe_desktop(&self) -> Arc<ObservedDesktop> {
        self.applications
            .desktop_driver
            .get_or_init(Default::default)
            .clone()
    }
    /// Exercises the existing application/real Host path with a deliberately narrowed UI caller.
    /// Native owner IPC has full authority; this is only a test-context constructor, not an authentication branch.
    pub async fn extension_activity_with_access(
        &self,
        access: alcomd_application::AccessContext,
        extension_id: String,
    ) -> Result<Vec<u8>, alcomd_application::M7Error> {
        let connection = alcomd_application::OperationId::new().to_string();
        let instance = alcomd_application::OperationId::new().to_string();
        let now = super::current_time_ms().expect("test clock");
        let opened = self
            .applications
            .m7
            .open(
                &access,
                connection.clone(),
                instance,
                extension_id,
                "zh-CN".into(),
                now,
            )
            .await?;
        let mut document = opened.snapshot.document;
        if String::from_utf8_lossy(&document).contains("\"actionId\":\"activity\"") {
            let action = br#"{"kind":"activate","actionId":"activity"}"#.to_vec();
            let fingerprint = alcomd_extensions::portable_ui_action_fingerprint(&action);
            let result = self
                .applications
                .m7
                .dispatch(
                    &access,
                    &connection,
                    &opened.session.session_id,
                    opened.snapshot.snapshot_revision,
                    1,
                    alcomd_application::OperationId::new().to_string(),
                    action,
                    fingerprint,
                    super::current_time_ms().expect("test clock"),
                )
                .await;
            self.applications
                .m7
                .close_connection(&connection, super::current_time_ms().expect("test clock"))
                .await;
            document = result?.snapshot.document;
        } else {
            self.applications
                .m7
                .close_connection(&connection, super::current_time_ms().expect("test clock"))
                .await;
        }
        Ok(document)
    }
    /// Holds one authenticated Core projects.list before its use case. No production RPC or cancellation semantics change.
    pub async fn hold_next_runtime_project_list(&self) -> Arc<RuntimeCallGate> {
        let gate = Arc::new(RuntimeCallGate {
            entered: std::sync::atomic::AtomicBool::new(false),
            released: std::sync::atomic::AtomicBool::new(false),
            ready: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let mut slot = self.applications.runtime_call_gate.lock().await;
        assert!(slot.is_none(), "one observation call gate at a time");
        *slot = Some(Arc::clone(&gate));
        gate
    }
    /// A one-shot reply-loss gate after real OAuth commit. It retains no token payload.
    pub async fn hold_next_oauth_token_response(&self) -> Arc<OneTimeResponseGate> {
        let gate = Arc::new(OneTimeResponseGate {
            accepted: std::sync::atomic::AtomicBool::new(false),
            released: std::sync::atomic::AtomicBool::new(false),
            ready: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let mut slot = self.applications.oauth_token_response_gate.lock().await;
        assert!(slot.is_none(), "only one OAuth reply fault may be armed");
        *slot = Some(Arc::clone(&gate));
        gate
    }
    /// Lose one real ticket-bearing observer reply; no ticket payload is captured.
    pub async fn hold_next_transport_binding_response(&self) -> Arc<OneTimeResponseGate> {
        let gate = Arc::new(OneTimeResponseGate {
            accepted: std::sync::atomic::AtomicBool::new(false),
            released: std::sync::atomic::AtomicBool::new(false),
            ready: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        });
        let mut slot = self
            .applications
            .transport_binding_response_gate
            .lock()
            .await;
        assert!(slot.is_none(), "one observer response fault at a time");
        *slot = Some(Arc::clone(&gate));
        gate
    }
    pub fn mcp_apply_request_count(&self) -> u64 {
        self.applications
            .mcp_apply_request_count
            .load(Ordering::Relaxed)
    }

    /// Holds one successful, authenticated MCP Apply response after its real
    /// acceptance transaction. Only the existing test-only feature exposes this.
    pub async fn hold_next_mcp_apply_response(
        &self,
        truncate_on_release: bool,
    ) -> Arc<McpWriteResponseGate> {
        self.hold_next_mcp_write_response(McpWriteResponseKind::Apply, truncate_on_release)
            .await
    }

    /// Holds one successful MCP backup response after Core accepts the task.
    pub async fn hold_next_mcp_backup_response(&self) -> Arc<McpWriteResponseGate> {
        self.hold_next_mcp_write_response(McpWriteResponseKind::Backup, false)
            .await
    }

    pub async fn truncate_next_mcp_template_removal_response(&self) -> Arc<McpWriteResponseGate> {
        self.hold_next_mcp_write_response(McpWriteResponseKind::TemplateRemoval, true)
            .await
    }

    async fn hold_next_mcp_write_response(
        &self,
        kind: McpWriteResponseKind,
        truncate_on_release: bool,
    ) -> Arc<McpWriteResponseGate> {
        let gate = Arc::new(McpWriteResponseGate {
            kind,
            accepted: Mutex::new(None),
            ready: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
            truncate_on_release,
        });
        let mut slot = self.applications.mcp_write_response_gate.lock().await;
        assert!(slot.is_none(), "only one response fault may be armed");
        *slot = Some(Arc::clone(&gate));
        gate
    }

    /// Requests cancellation of the serving task without releasing ownership.
    pub fn abort(&self) {
        self.task.abort();
    }

    /// Reports whether the serving task has finished.
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

pub struct RuntimeCallGate {
    entered: std::sync::atomic::AtomicBool,
    released: std::sync::atomic::AtomicBool,
    ready: tokio::sync::Notify,
    release: tokio::sync::Notify,
}
impl RuntimeCallGate {
    pub(super) async fn intercept(&self) {
        self.entered.store(true, Ordering::Release);
        self.ready.notify_waiters();
        loop {
            let notified = self.release.notified();
            if self.released.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
    pub async fn entered(&self) {
        loop {
            let notified = self.ready.notified();
            if self.entered.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
    pub fn release(&self) {
        self.released.store(true, Ordering::Release);
        self.release.notify_waiters();
    }
}
impl Drop for RuntimeCallGate {
    fn drop(&mut self) {
        self.release();
    }
}

pub struct OneTimeResponseGate {
    accepted: std::sync::atomic::AtomicBool,
    released: std::sync::atomic::AtomicBool,
    ready: tokio::sync::Notify,
    release: tokio::sync::Notify,
}
impl OneTimeResponseGate {
    pub(super) async fn intercept(&self) {
        self.accepted.store(true, Ordering::Release);
        self.ready.notify_waiters();
        loop {
            let notified = self.release.notified();
            if self.released.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
    pub async fn accepted(&self) {
        loop {
            let notified = self.ready.notified();
            if self.accepted.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
    pub fn release(&self) {
        self.released.store(true, Ordering::Release);
        self.release.notify_waiters();
    }
}

impl Future for TestDaemon {
    type Output = Result<Result<(), BindError>, JoinError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.get_mut().task).poll(context)
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Initializes and binds the daemon before allowing the test to connect.
///
/// Initialization errors, including an existing daemon, return before a client
/// can be created. Windows uses its unchanged, unique current-user endpoint.
pub async fn start_with_data_until<F>(
    ipc: IpcConfig,
    data: DataConfig,
    shutdown: F,
) -> Result<TestDaemon, BindError>
where
    F: Future<Output = ()> + Send + 'static,
{
    start(ipc, data, shutdown, None, None, None).await
}

/// Trusts one explicit fixture certificate for the VPM reader and package cache.
pub async fn start_with_package_source_until<F>(
    ipc: IpcConfig,
    data: DataConfig,
    certificate: &[u8],
    shutdown: F,
) -> Result<TestDaemon, BindError>
where
    F: Future<Output = ()> + Send + 'static,
{
    let reader = alcomd_vpm::VpmReader::with_test_certificate(certificate).map_err(|_| {
        BindError::Io(std::io::Error::other(
            "VPM fixture trust initialization failed",
        ))
    })?;
    start(ipc, data, shutdown, None, None, Some(reader)).await
}

/// Injects only a transport with an explicitly trusted test CA; real RPC/install validation remains unchanged.
pub async fn start_with_extension_source_until<F>(
    ipc: IpcConfig,
    data: DataConfig,
    source: Arc<dyn alcomd_application::ExtensionSourceFetcher>,
    shutdown: F,
) -> Result<TestDaemon, BindError>
where
    F: Future<Output = ()> + Send + 'static,
{
    start(ipc, data, shutdown, None, Some(source), None).await
}

pub async fn start_until<F>(ipc: IpcConfig, shutdown: F) -> Result<TestDaemon, BindError>
where
    F: Future<Output = ()> + Send + 'static,
{
    let directory = TemporaryDataDirectory::new();
    let data = DataConfig::isolated(directory.0.clone());
    start(ipc, data, shutdown, Some(directory), None, None).await
}

async fn start<F>(
    ipc: IpcConfig,
    data: DataConfig,
    shutdown: F,
    temporary_data: Option<TemporaryDataDirectory>,
    source: Option<Arc<dyn alcomd_application::ExtensionSourceFetcher>>,
    vpm_reader: Option<alcomd_vpm::VpmReader>,
) -> Result<TestDaemon, BindError>
where
    F: Future<Output = ()> + Send + 'static,
{
    let storage_root = data
        .data_directory()
        .ok_or_else(|| BindError::Io(std::io::Error::other("test daemon requires isolated data")))?
        .join("test-user-directories");
    let (listener, applications) = super::initialize_daemon_with_adapters(
        ipc,
        data,
        Arc::new(TestStorageDirectories(storage_root)),
        source,
        vpm_reader,
    )
    .await?;
    let listener = Arc::new(Mutex::new(listener));
    let task_listener = Arc::clone(&listener);
    let test_applications = Arc::clone(&applications);
    let task = tokio::spawn(async move {
        let mut listener = task_listener.lock().await;
        let result = super::run_listener(&mut listener, applications, shutdown)
            .await
            .map_err(BindError::Io);
        drop(listener);
        drop(temporary_data);
        result
    });
    Ok(TestDaemon {
        task,
        _listener: listener,
        applications: test_applications,
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum McpWriteResponseKind {
    Apply,
    Backup,
    TemplateRemoval,
}

/// Test-only transport fault; never changes a request, its identity or its result.
pub struct McpWriteResponseGate {
    pub(crate) kind: McpWriteResponseKind,
    accepted: Mutex<Option<serde_json::Value>>,
    ready: tokio::sync::Notify,
    release: tokio::sync::Notify,
    truncate_on_release: bool,
}

#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpWriteReceipt {
    pub operation_id: String,
    pub replayed: bool,
}

impl McpWriteResponseGate {
    pub async fn accepted(&self) -> McpWriteReceipt {
        serde_json::from_value(self.committed_result().await).expect("accepted Operation receipt")
    }

    pub async fn committed_result(&self) -> serde_json::Value {
        loop {
            let ready = self.ready.notified();
            if let Some(accepted) = self.accepted.lock().await.as_ref() {
                return accepted.clone();
            }
            ready.await;
        }
    }

    pub fn release(&self) {
        self.release.notify_one();
    }

    pub(crate) async fn intercept(
        &self,
        stream: &mut alcomd_platform::IpcStream,
        response: &serde_json::Value,
    ) -> std::io::Result<bool> {
        use tokio::io::AsyncWriteExt;
        let accepted_value = if self.kind == McpWriteResponseKind::TemplateRemoval
            || response["result"]["operationId"].is_string()
        {
            response["result"].clone()
        } else {
            serde_json::json!({"operationId":response["result"]["coreEffect"]["operationId"],"replayed":response["result"]["replayed"]})
        };
        *self.accepted.lock().await = Some(accepted_value);
        self.ready.notify_one();
        self.release.notified().await;
        if self.truncate_on_release {
            let payload = serde_json::to_vec(response).map_err(std::io::Error::other)?;
            let frame = alcomd_protocol::encode_frame(&payload).map_err(std::io::Error::other)?;
            // Send the real length prefix and only half of the real response,
            // then close this connection. No fabricated business response.
            stream.write_all(&frame[..4 + payload.len() / 2]).await?;
            stream.flush().await?;
            return Ok(true);
        }
        Ok(false)
    }
}

struct TemporaryDataDirectory(PathBuf);

struct TestStorageDirectories(PathBuf);

impl alcomd_application::StorageDirectoryPlatform for TestStorageDirectories {
    fn default_directories(
        &self,
    ) -> Result<alcomd_application::StorageDirectories, alcomd_application::OfficialGuiError> {
        Ok(alcomd_application::StorageDirectories {
            project_directory: self.0.join("Projects").to_string_lossy().into_owned(),
            backup_directory: self.0.join("Backups").to_string_lossy().into_owned(),
        })
    }

    fn normalize_directory(
        &self,
        path: &str,
    ) -> Result<String, alcomd_application::OfficialGuiError> {
        alcomd_platform::normalize_storage_directory(path)
            .map_err(|_| alcomd_application::OfficialGuiError::InvalidInput)
    }
}

impl TemporaryDataDirectory {
    fn new() -> Self {
        let sequence = TEST_DATA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        #[cfg(target_os = "macos")]
        let base = PathBuf::from("/private/tmp");
        #[cfg(not(target_os = "macos"))]
        let base = std::env::temp_dir();
        Self(base.join(format!(
            "alcomd-daemon-test-{}-{sequence}",
            std::process::id()
        )))
    }
}

impl Drop for TemporaryDataDirectory {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use alcomd_platform::DaemonInstance;
    use alcomd_protocol::{
        HelloResult, METHOD_SYSTEM_HELLO, METHOD_SYSTEM_STATUS, RPC_VERSION, SuccessResponse,
        SystemStatusResult,
    };
    use serde_json::json;
    use tokio::sync::oneshot;

    use super::*;

    static IPC_TEST_LOCK: Mutex<()> = Mutex::const_new(());

    async fn connect_lifecycle_client(ipc: &IpcConfig) -> alcomd_platform::IpcStream {
        let mut stream = alcomd_platform::connect(ipc)
            .await
            .expect("connect real IPC");
        crate::write_json_frame(
            &mut stream,
            &json!({
                "id": "lifecycle-hello", "method": METHOD_SYSTEM_HELLO,
                "params": { "rpcVersion": RPC_VERSION, "client": {
                    "name": "lifecycle-test", "version": "1.0.0", "instanceId": "lifecycle-test"
                }, "capabilities": [alcomd_protocol::CAPABILITY_EVENTS_LIVE_V1] }
            }),
        )
        .await
        .expect("hello");
        let _: SuccessResponse<HelloResult> = read_response(&mut stream).await;
        stream
    }

    async fn start_lifecycle_daemon(fixture: &Fixture) -> TestDaemon {
        start_with_data_until(
            fixture.ipc.clone(),
            DataConfig::isolated(fixture.directory.0.join("data")),
            std::future::pending(),
        )
        .await
        .expect("start isolated lifecycle daemon")
    }

    async fn assert_idle_stopped(daemon: &mut TestDaemon) {
        tokio::time::timeout(Duration::from_secs(8), daemon)
            .await
            .expect("automatic exit deadline")
            .expect("join daemon")
            .expect("graceful automatic exit");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_waits_for_first_client_and_every_connection_to_close() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(
            !daemon.is_finished(),
            "startup must allow the spawning client to connect"
        );
        let first = connect_lifecycle_client(&fixture.ipc).await;
        let mut second = connect_lifecycle_client(&fixture.ipc).await;
        drop(first);
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!daemon.is_finished(), "one open client keeps Core running");
        crate::write_json_frame(
            &mut second,
            &json!({"id":"still-ready", "method":METHOD_SYSTEM_STATUS,"params":{}}),
        )
        .await
        .expect("write status after another client closes");
        let status: SuccessResponse<SystemStatusResult> = read_response(&mut second).await;
        assert_eq!(status.result.state, "ready");
        drop(second);
        assert_idle_stopped(&mut daemon).await;
        drop(daemon);
        // Ownership is released and the same persisted profile can start again.
        let mut restarted = start_lifecycle_daemon(&fixture).await;
        let client = connect_lifecycle_client(&fixture.ipc).await;
        drop(client);
        assert_idle_stopped(&mut restarted).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_is_cancelled_when_a_client_reconnects_during_handoff() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        drop(connect_lifecycle_client(&fixture.ipc).await);
        tokio::time::sleep(Duration::from_millis(400)).await;
        let replacement = connect_lifecycle_client(&fixture.ipc).await;
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(
            !daemon.is_finished(),
            "the old idle deadline cannot close a new connection"
        );
        drop(replacement);
        assert_idle_stopped(&mut daemon).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_counts_an_event_subscription_without_ordinary_rpc_clients() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        let ordinary = connect_lifecycle_client(&fixture.ipc).await;
        let mut events = connect_lifecycle_client(&fixture.ipc).await;
        crate::write_json_frame(&mut events, &json!({"id":"subscribe","method":alcomd_protocol::METHOD_EVENTS_SUBSCRIBE,"params":{}})).await.expect("subscribe on the dedicated event stream");
        let _: SuccessResponse<alcomd_protocol::EventsSubscribeResult> =
            read_response(&mut events).await;
        drop(ordinary);
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(
            !daemon.is_finished(),
            "the event stream is a live client connection"
        );
        drop(events);
        assert_idle_stopped(&mut daemon).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_waits_for_another_principals_durable_task_to_finish() {
        use alcomd_application::{IdempotencyKey, PrincipalId, StateStore};
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        let client = connect_lifecycle_client(&fixture.ipc).await;
        let owner = PrincipalId::parse("extension:idle-task").expect("other task owner");
        let task = daemon
            .applications
            .store
            .create_state_check(
                owner.clone(),
                IdempotencyKey::parse("idle-task").expect("durable task key"),
                1,
            )
            .await
            .expect("accepted unscheduled durable work");
        drop(client);
        tokio::time::sleep(Duration::from_millis(2300)).await;
        assert!(
            !daemon.is_finished(),
            "durable nonterminal work survives all client exits"
        );
        assert!(
            daemon
                .applications
                .m2
                .has_unfinished_operations()
                .await
                .expect("global task query with no clients")
        );
        daemon
            .applications
            .m2
            .recover()
            .await
            .expect("schedule durable work with no clients");
        assert_idle_stopped(&mut daemon).await;
        assert_eq!(
            daemon
                .applications
                .store
                .get_operation(owner, task.operation_id)
                .await
                .expect("load task after automatic exit")
                .state,
            alcomd_application::OperationState::Succeeded
        );
        assert!(
            !daemon
                .applications
                .m2
                .has_unfinished_operations()
                .await
                .expect("no unfinished task after completion")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_also_stops_an_unclaimed_startup() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        assert_idle_stopped(&mut daemon).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_shutdown_releases_the_real_endpoint_after_empty_repository_startup() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        let client = connect_lifecycle_client(&fixture.ipc).await;
        let repositories = alcomd_application::M3RegistryStore::list_repositories(
            &daemon.applications.store,
            alcomd_application::PrincipalId::local_owner(),
            None,
            10,
        )
        .await
        .expect("startup repository list");
        assert!(repositories.repositories.is_empty());
        drop(client);
        assert_idle_stopped(&mut daemon).await;
        drop(daemon);
        drop(DaemonInstance::acquire(&fixture.ipc).expect("automatic exit released the endpoint"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "requires the separately built, synthetic-signed ALCOMD_VRCHAT_TEST_PACKAGE"]
    async fn independent_vrchat_package_enables_in_isolated_core_without_client_transport() {
        use alcomd_application::{
            AccessContext, ExtensionDesiredState, ExtensionInstallConsent, ExtensionSourceKind,
            IdempotencyKey, OperationState, ResourceOrigin, ResourceProvider, StateStore,
            oauth_hex,
        };

        let path = std::env::var("ALCOMD_VRCHAT_TEST_PACKAGE").expect("fixture path");
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let mut daemon = start_lifecycle_daemon(&fixture).await;
        let apps = &daemon.applications;
        let access = AccessContext::local_owner();
        let now = || crate::current_time_ms().expect("clock");
        let key = |value| IdempotencyKey::parse(value).expect("fixture key");
        let evidence = apps
            .m6
            .inspect_install(&access, ExtensionSourceKind::LocalOwnerSelected, path)
            .await
            .expect("production package engine");
        let extension_id = evidence.extension_id.clone();
        assert_eq!(extension_id, "com.vrclearn.alcomd-vrchat-resources");
        let package_digest = evidence.package_digest;
        let plan = apps
            .m6
            .plan_install(&access, evidence, None, package_digest, now())
            .await
            .expect("install plan");
        let operation = apps
            .m6
            .apply(
                &access,
                plan.plan_id,
                key("vrchat-core-install"),
                "install",
                Some(ExtensionInstallConsent {
                    plan_fingerprint: oauth_hex(&plan.plan_fingerprint),
                    installation_terms_accepted: false,
                    required_permissions_accepted: false,
                }),
                now(),
            )
            .await
            .expect("accept install")
            .operation_id;
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let state = apps
                    .store
                    .get_operation(access.principal().clone(), operation)
                    .await
                    .expect("install job")
                    .state;
                if state == OperationState::Succeeded {
                    break;
                }
                assert_ne!(state, OperationState::Failed);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("install job completion");

        let installed = apps
            .m6
            .get(&access, extension_id.clone())
            .await
            .expect("installed package");
        assert_eq!(
            installed.desired_state,
            ExtensionDesiredState::InstalledDisabled
        );
        let origin = ResourceOrigin::Intrinsic {
            provider: ResourceProvider::Extension {
                extension_id: extension_id.clone(),
            },
        };
        assert!(
            apps.m3
                .list_repositories(&access, None, 10)
                .await
                .expect("installed repositories")
                .repositories
                .is_empty()
        );
        assert!(
            !apps
                .project_create
                .list_templates(&access, None, None)
                .await
                .expect("installed templates")
                .templates
                .iter()
                .any(|template| template.origin == origin)
        );

        let enabled = apps
            .m6
            .enable(
                &access,
                extension_id.clone(),
                installed.revision,
                key("vrchat-core-enable"),
                now(),
            )
            .await
            .expect("enable independent package");
        let repositories = apps
            .m3
            .list_repositories(&access, None, 10)
            .await
            .expect("enabled repositories")
            .repositories;
        assert_eq!(repositories.len(), 2);
        assert!(repositories.iter().all(|repo| repo.origin == origin));
        assert_eq!(
            apps.project_create
                .list_templates(&access, None, None)
                .await
                .expect("enabled templates")
                .templates
                .iter()
                .filter(|template| template.origin == origin)
                .count(),
            6
        );

        apps.m6
            .disable(
                &access,
                extension_id,
                enabled.revision,
                key("vrchat-core-disable"),
                now(),
            )
            .await
            .expect("disable independent package");
        assert!(
            apps.m3
                .list_repositories(&access, None, 10)
                .await
                .expect("disabled repositories")
                .repositories
                .is_empty()
        );
        assert!(
            !apps
                .project_create
                .list_templates(&access, None, None)
                .await
                .expect("disabled templates")
                .templates
                .iter()
                .any(|template| template.origin == origin)
        );
        assert_idle_stopped(&mut daemon).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn occupied_endpoint_fails_before_initializing_test_data() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let listener = IpcListener::bind(&fixture.ipc).expect("own the fixture endpoint");
        let data = fixture.directory.0.join("data");
        let result = start_with_data_until(
            fixture.ipc.clone(),
            DataConfig::isolated(data.clone()),
            std::future::pending(),
        )
        .await;
        assert!(matches!(result, Err(BindError::AlreadyRunning)));
        assert!(
            !data.exists(),
            "the rejected startup must not open its store"
        );
        drop(listener);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn initialization_failure_returns_without_publishing_an_endpoint() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let invalid_data = fixture.directory.0.join("data-file");
        fs::write(&invalid_data, b"not a directory").expect("invalid data fixture");
        let result = start_with_data_until(
            fixture.ipc.clone(),
            DataConfig::isolated(invalid_data.clone()),
            std::future::pending(),
        )
        .await;
        assert!(matches!(result, Err(BindError::Io(_))));
        assert_eq!(
            fs::read(invalid_data).expect("preserved file"),
            b"not a directory"
        );
        let listener = IpcListener::bind(&fixture.ipc).expect("failed startup released ownership");
        drop(listener);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn successful_start_is_ready_for_real_rpc_and_retains_ownership_after_shutdown() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let (stop, shutdown) = oneshot::channel();
        let mut daemon = start_with_data_until(
            fixture.ipc.clone(),
            DataConfig::isolated(fixture.directory.0.join("data")),
            async move {
                let _ = shutdown.await;
            },
        )
        .await
        .expect("start fixture daemon");

        let mut stream = alcomd_platform::connect(&fixture.ipc)
            .await
            .expect("ready endpoint accepts the first connection");
        crate::write_json_frame(
            &mut stream,
            &json!({
                "id": "ownership-hello",
                "method": METHOD_SYSTEM_HELLO,
                "params": {
                    "rpcVersion": RPC_VERSION,
                    "client": {
                        "name": "daemon-ownership-test",
                        "version": "1",
                        "instanceId": "daemon-ownership-test"
                    },
                    "capabilities": []
                }
            }),
        )
        .await
        .expect("write hello");
        let hello: SuccessResponse<HelloResult> = read_response(&mut stream).await;
        assert_eq!(hello.result.rpc_version, RPC_VERSION);
        crate::write_json_frame(
            &mut stream,
            &json!({"id": "ownership-status", "method": METHOD_SYSTEM_STATUS, "params": {}}),
        )
        .await
        .expect("write status");
        let status: SuccessResponse<SystemStatusResult> = read_response(&mut stream).await;
        assert_eq!(status.result.state, "ready");
        drop(stream);

        stop.send(()).expect("request fixture shutdown");
        tokio::time::timeout(Duration::from_secs(30), &mut daemon)
            .await
            .expect("fixture shutdown timeout")
            .expect("join fixture daemon")
            .expect("fixture daemon shutdown");
        assert!(matches!(
            DaemonInstance::acquire(&fixture.ipc),
            Err(BindError::AlreadyRunning)
        ));
        drop(daemon);
        drop(DaemonInstance::acquire(&fixture.ipc).expect("dropped handle released ownership"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn failed_serving_task_cannot_release_the_test_owned_endpoint() {
        let _serial = IPC_TEST_LOCK.lock().await;
        let fixture = Fixture::new();
        let (fail, failure) = oneshot::channel();
        let mut daemon = start_with_data_until(
            fixture.ipc.clone(),
            DataConfig::isolated(fixture.directory.0.join("data")),
            async move {
                let _ = failure.await;
                panic!("fixture serving task failure");
            },
        )
        .await
        .expect("start fixture daemon");
        fail.send(()).expect("trigger fixture task failure");
        let result = tokio::time::timeout(Duration::from_secs(30), &mut daemon)
            .await
            .expect("fixture failure timeout");
        assert!(result.is_err_and(|error| error.is_panic()));
        assert!(matches!(
            DaemonInstance::acquire(&fixture.ipc),
            Err(BindError::AlreadyRunning)
        ));
        drop(daemon);
        drop(DaemonInstance::acquire(&fixture.ipc).expect("dropped handle released ownership"));
    }

    async fn read_response<T: serde::de::DeserializeOwned>(
        stream: &mut alcomd_platform::IpcStream,
    ) -> T {
        let payload = tokio::time::timeout(Duration::from_secs(30), crate::read_frame(stream))
            .await
            .expect("fixture RPC response timeout")
            .expect("read fixture response")
            .expect("fixture response frame");
        serde_json::from_slice(&payload).expect("typed fixture response")
    }

    struct Fixture {
        directory: TemporaryDataDirectory,
        ipc: IpcConfig,
    }

    impl Fixture {
        fn new() -> Self {
            let directory = TemporaryDataDirectory::new();
            fs::create_dir_all(&directory.0).expect("fixture root");
            #[cfg(unix)]
            let ipc = IpcConfig::isolated(directory.0.join("runtime"));
            #[cfg(windows)]
            let ipc = IpcConfig::default();
            Self { directory, ipc }
        }
    }
}
