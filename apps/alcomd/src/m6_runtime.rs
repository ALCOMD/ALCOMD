use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use super::m9_runtime::{BackgroundIntegration, TICK_INTERVAL};

#[path = "m6_resource_calls.rs"]
mod resource_calls;
use alcomd_application::{
    ExtensionActivationKind, ExtensionInstanceLease, ExtensionInvocationKind,
    ExtensionProjectSummary, ExtensionRuntimePoll, ExtensionStartContext, ExtensionStopReason,
    ExtensionUiExport, ExtensionUiInvocationAuthority, M6Error, M6ErrorCode, M6HostApplication,
    M6RuntimeAdapter, M7RuntimeAdapter, OperationId, ProjectId, Revision,
};
use alcomd_extensions::{
    BACKGROUND_INTEGRATION_WORLD, BASE_EXTENSION_WORLD, HOST_PROTOCOL_VERSION, HostMessage,
    HostMessageBody, HostStableError, RuntimeLimits, bootstrap_nonce, invocation_context_id,
    read_host_message, write_host_message,
};
use alcomd_store::StateStoreHandle;
use serde_json::{Value, json};

#[derive(Clone)]
pub(super) struct PlatformExtensionRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    authority: M6HostApplication<StateStoreHandle>,
    store: StateStoreHandle,
    applications: Mutex<std::sync::Weak<super::Applications>>,
    tool_gate: tokio::sync::Semaphore,
    daemon_epoch: String,
    host_executable: PathBuf,
    processes: Mutex<HashMap<String, HostProcess>>,
    background_tick: Arc<tokio::sync::Semaphore>,
}

impl Drop for RuntimeInner {
    fn drop(&mut self) {
        if let Ok(processes) = self.processes.get_mut() {
            for process in processes.values_mut() {
                terminate(&mut process.child);
            }
            processes.clear();
        }
    }
}

struct HostProcess {
    child: Child,
    input: ChildStdin,
    output: Option<ChildStdout>,
    lease: ExtensionInstanceLease,
    daemon_sequence: u64,
    host_sequence: u64,
    background_active: bool,
    entry_only: bool,
    integration: Option<BackgroundIntegration>,
    cleared_before_disable: bool,
    host_resources: bool,
}

struct RuntimeInvocation {
    kind: ExtensionInvocationKind,
    ui_authority: Option<ExtensionUiInvocationAuthority>,
    mcp_authority: Option<alcomd_application::ToolInvocation>,
    mcp_connection: Option<Arc<super::ConnectionState>>,
}

impl PlatformExtensionRuntime {
    pub(super) fn new(store: StateStoreHandle) -> Result<Self, M6Error> {
        let executable =
            std::env::current_exe().map_err(|source| internal().with_source(source))?;
        let default_host = executable.with_file_name(format!(
            "alcomd-extension-host{}",
            std::env::consts::EXE_SUFFIX
        ));
        #[cfg(feature = "test-kill-gates")]
        let host_executable = std::env::var_os("ALCOMD_TEST_EXTENSION_HOST")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if default_host.is_file() {
                    return default_host;
                }
                executable
                    .parent()
                    .and_then(Path::parent)
                    .map(|parent| {
                        parent.join(format!(
                            "alcomd-extension-host{}",
                            std::env::consts::EXE_SUFFIX
                        ))
                    })
                    .unwrap_or(default_host)
            });
        #[cfg(not(feature = "test-kill-gates"))]
        let host_executable = default_host;
        if !host_executable.is_absolute() {
            return Err(internal());
        }
        Ok(Self {
            inner: Arc::new(RuntimeInner {
                authority: M6HostApplication::new(store.clone()),
                store,
                applications: Mutex::new(std::sync::Weak::new()),
                tool_gate: tokio::sync::Semaphore::new(1),
                daemon_epoch: OperationId::new().to_string(),
                host_executable,
                processes: Mutex::new(HashMap::new()),
                background_tick: Arc::new(tokio::sync::Semaphore::new(1)),
            }),
        })
    }
}

impl M6RuntimeAdapter for PlatformExtensionRuntime {
    fn daemon_epoch(&self) -> String {
        self.inner.daemon_epoch.clone()
    }

    async fn start(&self, context: ExtensionStartContext) -> Result<(), M6Error> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || start_host(&inner, context, None))
            .await
            .map_err(|_| internal())?
    }

    async fn stop(&self, extension_id: String, reason: ExtensionStopReason) -> Result<(), M6Error> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || stop_host(&inner, &extension_id, reason))
            .await
            .map_err(|_| internal())?
    }

    async fn clear_before_disable(&self, extension_id: String, lifecycle_generation: Revision) {
        let inner = Arc::clone(&self.inner);
        let _ = tokio::task::spawn_blocking(move || {
            let Ok(mut processes) = inner.processes.lock() else {
                return;
            };
            let Some(process) = processes.get_mut(&extension_id).filter(|process| {
                process.background_active
                    && process.lease.lifecycle_generation == lifecycle_generation
            }) else {
                return;
            };
            if process.integration.is_none() {
                return;
            }
            process.cleared_before_disable = deactivate_guest(&inner, process, "disabled").is_ok();
            if let Some(integration) = process.integration.as_mut() {
                integration.next_tick = Instant::now() + TICK_INTERVAL;
            }
        })
        .await;
    }

    async fn poll(&self) -> Result<ExtensionRuntimePoll, M6Error> {
        let inner = Arc::clone(&self.inner);
        let (poll, due) = tokio::task::spawn_blocking(move || poll_hosts(&inner))
            .await
            .map_err(|_| internal())??;
        if due && let Ok(slot) = Arc::clone(&self.inner.background_tick).try_acquire_owned() {
            let inner = Arc::clone(&self.inner);
            tokio::task::spawn_blocking(move || {
                let _slot = slot;
                run_background_tick(&inner);
            });
        }
        Ok(poll)
    }

    async fn update_lease(&self, lease: ExtensionInstanceLease) -> Result<(), M6Error> {
        let mut processes = self.inner.processes.lock().map_err(|_| internal())?;
        let process = processes
            .get_mut(&lease.extension_id)
            .filter(|process| process.lease.instance_id == lease.instance_id)
            .ok_or_else(|| error(M6ErrorCode::InstanceStale))?;
        process.lease = lease;
        Ok(())
    }

    async fn shutdown(&self) -> Result<(), M6Error> {
        let extension_ids = self
            .inner
            .processes
            .lock()
            .map_err(|_| internal())?
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for extension_id in extension_ids {
            self.stop(extension_id, ExtensionStopReason::DaemonShutdown)
                .await?;
        }
        Ok(())
    }
}

impl M7RuntimeAdapter for PlatformExtensionRuntime {
    async fn start_interactive(
        &self,
        context: ExtensionStartContext,
        authority: ExtensionUiInvocationAuthority,
    ) -> Result<(), M6Error> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || start_host(&inner, context, Some(authority)))
            .await
            .map_err(|_| internal())?
    }

    async fn active_lease(
        &self,
        extension_id: String,
    ) -> Result<Option<ExtensionInstanceLease>, M6Error> {
        Ok(self
            .inner
            .processes
            .lock()
            .map_err(|_| internal())?
            .get(&extension_id)
            .map(|process| process.lease.clone()))
    }

    async fn background_active(&self, extension_id: String) -> Result<bool, M6Error> {
        Ok(self
            .inner
            .processes
            .lock()
            .map_err(|_| internal())?
            .get(&extension_id)
            .is_some_and(|process| process.background_active))
    }

    async fn invoke_ui(
        &self,
        lease: ExtensionInstanceLease,
        authority: ExtensionUiInvocationAuthority,
        export: ExtensionUiExport,
    ) -> Result<Option<Vec<u8>>, M6Error> {
        let remaining_ms = authority.deadline_ms.saturating_sub(now_ms()?);
        if remaining_ms == 0 {
            #[cfg(feature = "test-kill-gates")]
            crate::test_support::trace_host_ui_dispatch_expired();
            return Err(error(M6ErrorCode::ResourceLimit));
        }
        let timeout = Duration::from_millis(remaining_ms.min(2_000));
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut processes = inner.processes.lock().map_err(|_| internal())?;
            let process = processes
                .get_mut(&lease.extension_id)
                .filter(|process| process.lease == lease)
                .ok_or_else(|| error(M6ErrorCode::InstanceStale))?;
            let (name, input, expects_document) = match export {
                ExtensionUiExport::Open { session_id, locale } => (
                    "ui.open",
                    json!({"sessionId": session_id, "locale": locale}),
                    true,
                ),
                ExtensionUiExport::Refresh { session_id } => {
                    ("ui.refresh", json!({"sessionId": session_id}), true)
                }
                ExtensionUiExport::Dispatch { session_id, action } => {
                    let action = serde_json::from_slice::<Value>(&action)
                        .map_err(|_| error(M6ErrorCode::InvalidInput))?;
                    (
                        "ui.dispatch",
                        json!({"sessionId": session_id, "action": action}),
                        true,
                    )
                }
                ExtensionUiExport::Close { session_id } => {
                    ("ui.close", json!({"sessionId": session_id}), false)
                }
            };
            let result = invoke(
                &inner,
                process,
                name,
                input,
                timeout,
                RuntimeInvocation {
                    mcp_authority: None,
                    mcp_connection: None,
                    kind: authority.kind,
                    ui_authority: Some(authority),
                },
            )?;
            if expects_document {
                serde_json::to_vec(&result)
                    .map(Some)
                    .map_err(|_| internal())
            } else {
                Ok(None)
            }
        })
        .await
        .map_err(|_| internal())?
    }

    async fn terminate_host(
        &self,
        extension_id: String,
    ) -> Result<Option<ExtensionInstanceLease>, M6Error> {
        let process = self
            .inner
            .processes
            .lock()
            .map_err(|_| internal())?
            .remove(&extension_id);
        Ok(process.map(|mut process| {
            terminate(&mut process.child);
            process.lease
        }))
    }
}

fn poll_hosts(inner: &RuntimeInner) -> Result<(ExtensionRuntimePoll, bool), M6Error> {
    let mut processes = match inner.processes.try_lock() {
        Ok(processes) => processes,
        Err(TryLockError::WouldBlock) => {
            return Ok((
                ExtensionRuntimePoll {
                    active: Vec::new(),
                    exited: Vec::new(),
                },
                false,
            ));
        }
        Err(TryLockError::Poisoned(_)) => return Err(internal()),
    };
    let exited_ids = processes
        .iter_mut()
        .filter_map(|(extension_id, process)| match process.child.try_wait() {
            Ok(Some(_)) | Err(_) => Some(extension_id.clone()),
            Ok(None) => None,
        })
        .collect::<Vec<_>>();
    let exited = exited_ids
        .iter()
        .filter_map(|extension_id| processes.remove(extension_id))
        .map(|process| process.lease)
        .collect();
    let active = processes
        .values()
        .map(|process| process.lease.clone())
        .collect();
    let due = processes
        .values()
        .any(|process| process.background_due_at(Instant::now()).is_some());
    Ok((ExtensionRuntimePoll { active, exited }, due))
}

impl HostProcess {
    fn background_due_at(&self, now: Instant) -> Option<Instant> {
        self.integration
            .as_ref()
            .filter(|integration| self.background_active && integration.next_tick <= now)
            .map(|integration| integration.next_tick)
    }
}

fn run_background_tick(inner: &RuntimeInner) {
    let Ok(mut processes) = inner.processes.try_lock() else {
        return;
    };
    let now = Instant::now();
    let Some(process) = processes
        .values_mut()
        .filter_map(|process| process.background_due_at(now).map(|due| (due, process)))
        .min_by_key(|(due, _)| *due)
        .map(|(_, process)| process)
    else {
        return;
    };
    let Some(integration) = process.integration.as_mut() else {
        return;
    };
    integration.next_tick = now + TICK_INTERVAL;
    process.cleared_before_disable = false;
    // Let the maintenance loop renew the lease before launching another bounded invocation.
    if !now_ms().is_ok_and(|now_ms| process.lease.expires_at_ms.saturating_sub(now_ms) > 30_000) {
        return;
    }
    let _ = invoke(
        inner,
        process,
        "background.tick",
        json!({}),
        Duration::from_secs(2),
        RuntimeInvocation {
            kind: ExtensionInvocationKind::Background,
            ui_authority: None,
            mcp_authority: None,
            mcp_connection: None,
        },
    );
}

fn start_host(
    inner: &RuntimeInner,
    context: ExtensionStartContext,
    activation_authority: Option<ExtensionUiInvocationAuthority>,
) -> Result<(), M6Error> {
    let component = PathBuf::from(&context.component_path);
    validate_component(&component)?;
    let host_resources = context.background_integration.host_resources;
    let integration = BackgroundIntegration::new(context.background_integration);
    let mut processes = inner.processes.lock().map_err(|_| internal())?;
    if let Some(mut existing) = processes.remove(&context.lease.extension_id) {
        terminate(&mut existing.child);
    }
    let mut child = spawn_host_process(
        &inner.host_executable,
        &context.lease.extension_id,
        &component,
    )?;
    let mut input = child.stdin.take().ok_or_else(internal)?;
    let output = child.stdout.take().ok_or_else(internal)?;
    let nonce = bootstrap_nonce();
    let bootstrap = HostMessage {
        protocol_version: HOST_PROTOCOL_VERSION,
        daemon_epoch: context.lease.daemon_epoch.clone(),
        instance_id: context.lease.instance_id.clone(),
        lifecycle_generation: context.lease.lifecycle_generation.get(),
        sequence: 1,
        body: HostMessageBody::Bootstrap {
            nonce: nonce.clone(),
            lease_id: context.lease.lease_id.clone(),
            extension_id: context.lease.extension_id.clone(),
            api_world: if integration.is_some() {
                BACKGROUND_INTEGRATION_WORLD
            } else {
                BASE_EXTENSION_WORLD
            }
            .to_owned(),
            host_resources,
            limits: RuntimeLimits::default(),
        },
    };
    if let Err(source) = write_host_message(&mut input, &bootstrap) {
        terminate(&mut child);
        return Err(error(M6ErrorCode::Crashed).with_source(source));
    }
    let (ready, output) =
        read_with_timeout(output, Duration::from_millis(5_000), &mut child, "ready")?;
    if !bound(&ready, &context.lease, 1)
        || !matches!(ready.body, HostMessageBody::Ready { nonce: value } if value == nonce)
    {
        terminate(&mut child);
        return Err(error(M6ErrorCode::Crashed));
    }
    let mut process = HostProcess {
        child,
        input,
        output: Some(output),
        lease: context.lease,
        daemon_sequence: 1,
        host_sequence: 1,
        background_active: context.activation_kind == ExtensionActivationKind::Background,
        entry_only: context.activation_kind == ExtensionActivationKind::BusinessEntry,
        integration,
        cleared_before_disable: false,
        host_resources,
    };
    let activation_kind = match context.activation_kind {
        ExtensionActivationKind::BusinessEntry => "business_entry",
        ExtensionActivationKind::Background => "background",
        ExtensionActivationKind::InteractiveUi => "interactive_ui",
    };
    let activation = json!({
        "extensionId": process.lease.extension_id,
        "instanceId": process.lease.instance_id,
        "apiMajor": 1,
        "lifecycleGeneration": process.lease.lifecycle_generation.get(),
        "kind": activation_kind
    });
    if context.activation_kind != ExtensionActivationKind::BusinessEntry
        && let Err(error) = invoke(
            inner,
            &mut process,
            "activate",
            activation,
            Duration::from_millis(5_000),
            RuntimeInvocation {
                mcp_authority: None,
                mcp_connection: None,
                kind: match context.activation_kind {
                    ExtensionActivationKind::BusinessEntry => {
                        ExtensionInvocationKind::BusinessEntry
                    }
                    ExtensionActivationKind::Background => ExtensionInvocationKind::Background,
                    ExtensionActivationKind::InteractiveUi => {
                        ExtensionInvocationKind::InteractiveUiRender
                    }
                },
                ui_authority: activation_authority,
            },
        )
    {
        terminate(&mut process.child);
        return Err(error);
    }
    processes.insert(process.lease.extension_id.clone(), process);
    Ok(())
}

fn spawn_host_process(
    executable: &Path,
    extension_id: &str,
    component: &Path,
) -> Result<Child, M6Error> {
    Command::new(executable)
        .arg("--extension")
        .arg(extension_id)
        .arg("--component")
        .arg(component)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if cfg!(feature = "test-kill-gates") {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|source| {
            error(M6ErrorCode::Crashed)
                .with_path(executable.display().to_string())
                .with_source(source)
        })
}

fn stop_host(
    inner: &RuntimeInner,
    extension_id: &str,
    reason: ExtensionStopReason,
) -> Result<(), M6Error> {
    let mut process = {
        let mut processes = inner.processes.lock().map_err(|_| internal())?;
        processes.remove(extension_id)
    };
    let Some(mut process) = process.take() else {
        return Ok(());
    };
    if matches!(
        reason,
        ExtensionStopReason::Disabled
            | ExtensionStopReason::PermissionRevoked
            | ExtensionStopReason::LeaseExpired
            | ExtensionStopReason::Uninstalling
    ) {
        // Those actions have already invalidated authority. Close before calling the guest.
        process.integration = None;
    }
    let reason = match reason {
        ExtensionStopReason::Disabled => "disabled",
        ExtensionStopReason::PermissionRevoked => "permission_revoked",
        ExtensionStopReason::LeaseExpired => "lease_expired",
        ExtensionStopReason::DaemonShutdown => "daemon_shutdown",
        ExtensionStopReason::Uninstalling => "uninstalling",
        ExtensionStopReason::InteractiveUiIdle => "interactive_ui_idle",
    };
    process.daemon_sequence = process
        .daemon_sequence
        .checked_add(1)
        .ok_or_else(internal)?;
    let _ = write_host_message(
        &mut process.input,
        &HostMessage {
            protocol_version: HOST_PROTOCOL_VERSION,
            daemon_epoch: process.lease.daemon_epoch.clone(),
            instance_id: process.lease.instance_id.clone(),
            lifecycle_generation: process.lease.lifecycle_generation.get(),
            sequence: process.daemon_sequence,
            body: HostMessageBody::RevokeLease {
                lease_id: process.lease.lease_id.clone(),
            },
        },
    );
    if !process.entry_only && !(reason == "disabled" && process.cleared_before_disable) {
        let _ = deactivate_guest(inner, &mut process, reason);
    }
    process.daemon_sequence = process
        .daemon_sequence
        .checked_add(1)
        .ok_or_else(internal)?;
    let _ = write_host_message(
        &mut process.input,
        &HostMessage {
            protocol_version: HOST_PROTOCOL_VERSION,
            daemon_epoch: process.lease.daemon_epoch.clone(),
            instance_id: process.lease.instance_id.clone(),
            lifecycle_generation: process.lease.lifecycle_generation.get(),
            sequence: process.daemon_sequence,
            body: HostMessageBody::Shutdown,
        },
    );
    wait_or_kill(&mut process.child, Duration::from_millis(2_000));
    Ok(())
}

fn deactivate_guest(
    inner: &RuntimeInner,
    process: &mut HostProcess,
    reason: &str,
) -> Result<Value, M6Error> {
    invoke(
        inner,
        process,
        "deactivate",
        json!({"reason": reason}),
        Duration::from_secs(2),
        RuntimeInvocation {
            kind: if reason == "interactive_ui_idle" {
                ExtensionInvocationKind::InteractiveUiClose
            } else {
                ExtensionInvocationKind::Background
            },
            ui_authority: None,
            mcp_authority: None,
            mcp_connection: None,
        },
    )
}

fn invoke(
    inner: &RuntimeInner,
    process: &mut HostProcess,
    export: &str,
    input: Value,
    timeout: Duration,
    invocation: RuntimeInvocation,
) -> Result<Value, M6Error> {
    process.daemon_sequence = process
        .daemon_sequence
        .checked_add(1)
        .ok_or_else(internal)?;
    let request_id = format!("export-{}", process.daemon_sequence);
    let context_id = invocation_context_id();
    let action_digest = if invocation.kind == ExtensionInvocationKind::InteractiveUiAction {
        let bytes = serde_json::to_vec(&input).map_err(|_| internal())?;
        Some(alcomd_extensions::portable_ui_action_fingerprint(&bytes))
    } else {
        None
    };
    write_host_message(
        &mut process.input,
        &HostMessage {
            protocol_version: HOST_PROTOCOL_VERSION,
            daemon_epoch: process.lease.daemon_epoch.clone(),
            instance_id: process.lease.instance_id.clone(),
            lifecycle_generation: process.lease.lifecycle_generation.get(),
            sequence: process.daemon_sequence,
            body: HostMessageBody::InvokeExport {
                request_id: request_id.clone(),
                invocation_context_id: context_id.clone(),
                export: export.to_owned(),
                input,
            },
        },
    )
    .map_err(|source| error(M6ErrorCode::Crashed).with_source(source))?;
    let deadline = Instant::now() + timeout;
    // Only IDs generated while handling this invocation may suppress a second report.
    // Keep UUID text only, never capability input, response data, or error objects.
    // The set is released with the existing invocation deadline, including failed calls.
    let mut reported_failures = HashSet::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            #[cfg(feature = "test-kill-gates")]
            crate::test_support::trace_host_invocation_deadline(export, timeout);
            terminate(&mut process.child);
            return Err(error(M6ErrorCode::ResourceLimit));
        }
        let output = process.output.take().ok_or_else(internal)?;
        let (message, returned) = read_with_timeout(output, remaining, &mut process.child, export)?;
        process.output = Some(returned);
        if !bound(&message, &process.lease, process.host_sequence + 1) {
            terminate(&mut process.child);
            return Err(error(M6ErrorCode::Crashed));
        }
        process.host_sequence = message.sequence;
        match message.body {
            HostMessageBody::CapabilityCall {
                call_id,
                invocation_context_id: returned_context_id,
                lease_id,
                capability,
                input,
            } => {
                if returned_context_id != context_id || lease_id != process.lease.lease_id {
                    terminate(&mut process.child);
                    return Err(error(M6ErrorCode::Crashed));
                }
                process.daemon_sequence = process
                    .daemon_sequence
                    .checked_add(1)
                    .ok_or_else(internal)?;
                let (result, response_error) = if invocation_cancelled(&invocation) {
                    (None, Some(cancelled_error()))
                } else {
                    let routed = if capability == "host-unity-sessions.current"
                        || capability.starts_with("host-local-ipc.")
                    {
                        route_background_integration(
                            inner,
                            process,
                            &invocation,
                            export,
                            &capability,
                            input,
                            deadline,
                        )
                    } else if capability.starts_with("host-resources.") {
                        match (
                            process.host_resources
                                && capability_allowed(invocation.kind, &capability),
                            invocation.ui_authority.as_ref(),
                            action_digest,
                        ) {
                            (true, Some(authority), Some(digest)) => {
                                Ok(tokio::runtime::Handle::current().block_on(
                                    resource_calls::execute(
                                        inner,
                                        process.lease.clone(),
                                        authority,
                                        &capability,
                                        input,
                                        digest,
                                    ),
                                ))
                            }
                            _ => Err(error(M6ErrorCode::PermissionDenied)),
                        }
                    } else {
                        route_capability(
                            inner,
                            process.lease.clone(),
                            &invocation,
                            &capability,
                            input,
                        )
                    };
                    match routed {
                        Ok(result) => (Some(result), None),
                        Err(error) => {
                            let response = stable_error(error);
                            if let Some(id) = response.diagnostic_id.as_ref() {
                                reported_failures.insert(id.clone());
                            }
                            (None, Some(response))
                        }
                    }
                };
                write_host_message(
                    &mut process.input,
                    &HostMessage {
                        protocol_version: HOST_PROTOCOL_VERSION,
                        daemon_epoch: process.lease.daemon_epoch.clone(),
                        instance_id: process.lease.instance_id.clone(),
                        lifecycle_generation: process.lease.lifecycle_generation.get(),
                        sequence: process.daemon_sequence,
                        body: HostMessageBody::CapabilityResult {
                            call_id,
                            result,
                            error: response_error,
                        },
                    },
                )
                .map_err(|source| error(M6ErrorCode::Crashed).with_source(source))?;
            }
            HostMessageBody::ExportResult {
                request_id: response_id,
                result: Some(result),
                error: None,
            } if response_id == request_id => return Ok(result),
            HostMessageBody::ExportResult {
                request_id: response_id,
                result: None,
                error: Some(error),
            } if response_id == request_id => return Err(host_error(error, &reported_failures)),
            _ => {
                terminate(&mut process.child);
                return Err(error(M6ErrorCode::Crashed));
            }
        }
    }
}

fn route_background_integration(
    inner: &RuntimeInner,
    process: &mut HostProcess,
    invocation: &RuntimeInvocation,
    export: &str,
    capability: &str,
    input: Value,
    deadline: Instant,
) -> Result<Value, M6Error> {
    if !process.background_active
        || invocation.kind != ExtensionInvocationKind::Background
        || !matches!(export, "background.tick" | "deactivate")
    {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    let integration = process
        .integration
        .as_mut()
        .ok_or_else(|| error(M6ErrorCode::PermissionDenied))?;
    let apps = inner
        .applications
        .lock()
        .map_err(|_| internal())?
        .upgrade()
        .ok_or_else(internal)?;
    tokio::runtime::Handle::current().block_on(integration.invoke(
        &apps,
        process.lease.clone(),
        capability,
        input,
        export == "background.tick",
        deadline.saturating_duration_since(Instant::now()),
    ))
}

fn route_capability(
    inner: &RuntimeInner,
    lease: ExtensionInstanceLease,
    invocation: &RuntimeInvocation,
    capability: &str,
    input: Value,
) -> Result<Value, M6Error> {
    if !capability_allowed(invocation.kind, capability) {
        return Err(error(M6ErrorCode::PermissionDenied));
    }
    let runtime = tokio::runtime::Handle::current();
    let authority = &inner.authority;
    if invocation.kind == ExtensionInvocationKind::BusinessEntry {
        let context = invocation
            .mcp_authority
            .clone()
            .ok_or_else(|| error(M6ErrorCode::PermissionDenied))?;
        let connection = invocation
            .mcp_connection
            .clone()
            .ok_or_else(|| error(M6ErrorCode::PermissionDenied))?;
        let apps = inner
            .applications
            .lock()
            .map_err(|_| internal())?
            .upgrade()
            .ok_or_else(internal)?;
        return runtime.block_on(super::m8_tools_rpc::business(
            &apps,
            &connection,
            context,
            capability,
            input,
        ));
    }
    match capability {
        "host-mcp-transport.snapshot" => {
            use alcomd_application::{
                ManagementError, ManagementErrorCode as E, McpTransportAuthorityStore,
            };
            let invalid = || json!({"error":ManagementError::from(E::InvalidArgument)});
            let ui = invocation
                .ui_authority
                .as_ref()
                .ok_or_else(|| error(M6ErrorCode::ScopeDenied))?;
            if invocation_cancelled(invocation) {
                return Ok(json!({"error":ManagementError::from(E::Cancelled)}));
            }
            let Ok(query) = serde_json::from_value::<alcomd_application::McpTransportQuery>(input)
            else {
                return Ok(invalid());
            };
            let apps = inner
                .applications
                .lock()
                .map_err(|_| internal())?
                .upgrade()
                .ok_or_else(internal)?;
            let access = runtime.block_on(inner.store.mcp_transport_access(
                lease,
                ui.clone(),
                now_ms()?,
            ));
            let result = access.and_then(|access| {
                let now =
                    super::current_time_ms().map_err(|_| ManagementError::from(E::Unavailable))?;
                apps.mcp_transport
                    .snapshot(query, access, now, std::time::Instant::now())
            });
            Ok(match result {
                Ok(value) => json!({"ok":value}),
                Err(failure) => json!({"error":failure}),
            })
        }
        "host-mcp-runtime.snapshot" => {
            use alcomd_application::{
                ManagementError, ManagementErrorCode as E, McpRuntimeAuthorityStore,
            };
            let invalid = || json!({"error":ManagementError::from(E::InvalidArgument)});
            let ui = invocation
                .ui_authority
                .as_ref()
                .ok_or_else(|| error(M6ErrorCode::ScopeDenied))?;
            if invocation_cancelled(invocation) {
                return Ok(json!({"error":ManagementError::from(E::Cancelled)}));
            }
            let Ok(query) =
                serde_json::from_value::<alcomd_application::RuntimeSnapshotQuery>(input)
            else {
                return Ok(invalid());
            };
            let apps = inner
                .applications
                .lock()
                .map_err(|_| internal())?
                .upgrade()
                .ok_or_else(internal)?;
            let access =
                runtime.block_on(inner.store.mcp_runtime_access(lease, ui.clone(), now_ms()?));
            let result = access.and_then(|access| {
                let now =
                    super::current_time_ms().map_err(|_| ManagementError::from(E::Unavailable))?;
                apps.mcp_runtime.snapshot(query, access, now)
            });
            Ok(match result {
                Ok(value) => json!({"ok":value}),
                Err(failure) => json!({"error":failure}),
            })
        }
        capability if capability.starts_with("host-mcp-clients.") => {
            let invalid = || json!({"error": alcomd_application::ManagementError::from(alcomd_application::ManagementErrorCode::InvalidArgument)});
            let ui = invocation
                .ui_authority
                .as_ref()
                .ok_or_else(|| error(M6ErrorCode::ScopeDenied))?;
            if invocation_cancelled(invocation) {
                return Ok(
                    json!({"error": alcomd_application::ManagementError::from(alcomd_application::ManagementErrorCode::Cancelled)}),
                );
            }
            let Some(mut input) = input.as_object().cloned() else {
                return Ok(invalid());
            };
            if input.contains_key("method") {
                return Ok(invalid());
            }
            if let Some(id) = input.get("clientId")
                && !id.as_str().is_some_and(|id| {
                    alcomd_application::McpClientId::parse(id)
                        .is_ok_and(|value| value.to_string() == id)
                })
            {
                return Ok(invalid());
            }
            input.insert(
                "method".into(),
                Value::String(
                    capability
                        .trim_start_matches("host-mcp-clients.")
                        .to_owned(),
                ),
            );
            let Ok(request) = serde_json::from_value(Value::Object(input)) else {
                return Ok(invalid());
            };
            let result =
                runtime.block_on(authority.mcp_management(lease, ui.clone(), request, now_ms()?));
            // Typed business result is distinct from the private channel's transport result.
            Ok(match result {
                Ok(value) => json!({"ok": value}),
                Err(failure) => json!({"error": failure}),
            })
        }
        "host-projects.get-summary" => {
            let project_id = input
                .get("projectId")
                .and_then(Value::as_str)
                .ok_or_else(|| error(M6ErrorCode::InvalidInput))?;
            ProjectId::parse(project_id).map_err(|_| error(M6ErrorCode::InvalidInput))?;
            if invocation.kind != ExtensionInvocationKind::Background {
                invocation
                    .ui_authority
                    .as_ref()
                    .ok_or_else(|| error(M6ErrorCode::ScopeDenied))?
                    .client_access
                    .require(alcomd_application::Permission::ProjectsRead)
                    .map_err(|_| error(M6ErrorCode::ScopeDenied))?;
            }
            let value = runtime.block_on(authority.project_summary(
                lease,
                project_id.to_owned(),
                now_ms()?,
            ))?;
            Ok(json!({"summary": project_summary(value)}))
        }
        "host-data.get" => {
            require_ui_data_authority(invocation, &lease)?;
            let key = input_string(&input, "key")?;
            let value = runtime.block_on(authority.data_get(lease, key, now_ms()?))?;
            Ok(json!({"value": value.map(|value| json!({
                "bytes": value.value,
                "keyRevision": value.key_revision.get(),
                "namespaceRevision": value.namespace_revision.get()
            }))}))
        }
        "host-data.set" => {
            require_ui_data_authority(invocation, &lease)?;
            let key = input_string(&input, "key")?;
            let value = input_bytes(&input, "value")?;
            let expected = input
                .get("expectedKeyRevision")
                .and_then(Value::as_u64)
                .map(|value| Revision::new(value).ok_or_else(|| error(M6ErrorCode::InvalidInput)))
                .transpose()?;
            let result =
                runtime.block_on(authority.data_set(lease, key, value, expected, now_ms()?))?;
            Ok(json!({
                "keyRevision": result.key_revision.get(),
                "namespaceRevision": result.namespace_revision.get()
            }))
        }
        "host-data.delete" => {
            require_ui_data_authority(invocation, &lease)?;
            let key = input_string(&input, "key")?;
            let expected = input
                .get("expectedKeyRevision")
                .and_then(Value::as_u64)
                .and_then(Revision::new)
                .ok_or_else(|| error(M6ErrorCode::InvalidInput))?;
            let result =
                runtime.block_on(authority.data_delete(lease, key, expected, now_ms()?))?;
            Ok(json!({
                "keyRevision": result.key_revision.get(),
                "namespaceRevision": result.namespace_revision.get()
            }))
        }
        _ => Err(error(M6ErrorCode::PermissionDenied)),
    }
}

fn capability_allowed(kind: ExtensionInvocationKind, capability: &str) -> bool {
    match kind {
        ExtensionInvocationKind::BusinessEntry => matches!(
            capability,
            "host-operations.projects.list"
                | "host-operations.projects.get"
                | "host-operations.packages.planUninstall"
                | "host-operations.packages.applyPlan"
                | "host-operations.operations.get"
                | "host-operations.operations.cancel"
        ),
        ExtensionInvocationKind::Background => matches!(
            capability,
            "host-projects.get-summary" | "host-data.get" | "host-data.set" | "host-data.delete"
        ),
        ExtensionInvocationKind::InteractiveUiRender => {
            matches!(
                capability,
                "host-projects.get-summary"
                    | "host-data.get"
                    | "host-mcp-runtime.snapshot"
                    | "host-mcp-transport.snapshot"
                    | "host-mcp-clients.list"
            )
        }
        ExtensionInvocationKind::InteractiveUiAction => matches!(
            capability,
            "host-projects.get-summary"
                | "host-data.get"
                | "host-data.set"
                | "host-data.delete"
                | "host-mcp-runtime.snapshot"
                | "host-mcp-transport.snapshot"
                | "host-mcp-clients.list"
                | "host-mcp-clients.create"
                | "host-mcp-clients.revoke"
                | "host-resources.register-repository"
                | "host-resources.save-template"
        ),
        ExtensionInvocationKind::InteractiveUiClose => false,
    }
}

fn invocation_cancelled(invocation: &RuntimeInvocation) -> bool {
    invocation
        .mcp_authority
        .as_ref()
        .is_some_and(|a| now_ms().map_or(true, |now| !a.is_current(now)))
        || invocation.ui_authority.as_ref().is_some_and(|authority| {
            !authority.is_current()
                || now_ms().map_or(true, |now_ms| now_ms >= authority.deadline_ms)
        })
}

fn require_ui_data_authority(
    invocation: &RuntimeInvocation,
    lease: &ExtensionInstanceLease,
) -> Result<(), M6Error> {
    if invocation.kind != ExtensionInvocationKind::Background {
        invocation
            .ui_authority
            .as_ref()
            .ok_or_else(|| error(M6ErrorCode::ScopeDenied))?
            .client_access
            .require_extension_ui_scope(&lease.extension_id)
            .map_err(|_| error(M6ErrorCode::ScopeDenied))?;
    }
    Ok(())
}

fn read_with_timeout(
    mut output: ChildStdout,
    timeout: Duration,
    child: &mut Child,
    _phase: &str,
) -> Result<(HostMessage, ChildStdout), M6Error> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = read_host_message(&mut output);
        let _ = sender.send((result, output));
    });
    match receiver.recv_timeout(timeout) {
        Ok((Ok(message), output)) => Ok((message, output)),
        Ok((Err(source), _)) => {
            terminate(child);
            Err(error(M6ErrorCode::Crashed).with_source(source))
        }
        Err(source) => {
            #[cfg(feature = "test-kill-gates")]
            crate::test_support::trace_host_read_limit(_phase, timeout, &source);
            terminate(child);
            Err(error(M6ErrorCode::ResourceLimit).with_source(source))
        }
    }
}

fn bound(message: &HostMessage, lease: &ExtensionInstanceLease, sequence: u64) -> bool {
    message.protocol_version == HOST_PROTOCOL_VERSION
        && message.daemon_epoch == lease.daemon_epoch
        && message.instance_id == lease.instance_id
        && message.lifecycle_generation == lease.lifecycle_generation.get()
        && message.sequence == sequence
}

fn stable_error(error: M6Error) -> HostStableError {
    let code = match error.code() {
        M6ErrorCode::PermissionDenied => "extension_permission_denied",
        M6ErrorCode::ScopeDenied => "extension_scope_denied",
        M6ErrorCode::InstanceStale => "extension_instance_stale",
        M6ErrorCode::ResourceLimit | M6ErrorCode::InvalidInput => "extension_resource_limit",
        M6ErrorCode::ProjectNotFound | M6ErrorCode::NotInstalled => "project_not_found",
        M6ErrorCode::RevisionConflict => "revision_conflict",
        M6ErrorCode::DataQuotaExceeded => "extension_data_quota_exceeded",
        _ => "internal_error",
    };
    HostStableError {
        code: code.to_owned(),
        diagnostic_id: (code == "internal_error").then(|| {
            error
                .diagnostic_id()
                .map(str::to_owned)
                .unwrap_or_else(|| alcomd_application::OperationId::new().to_string())
        }),
    }
}

fn cancelled_error() -> HostStableError {
    HostStableError {
        code: "cancelled".to_owned(),
        diagnostic_id: None,
    }
}

fn host_error(source: HostStableError, reported_failures: &HashSet<String>) -> M6Error {
    let code = match source.code.as_str() {
        "extension_permission_denied" => M6ErrorCode::PermissionDenied,
        "extension_scope_denied" => M6ErrorCode::ScopeDenied,
        "extension_instance_stale" => M6ErrorCode::InstanceStale,
        "extension_resource_limit" => M6ErrorCode::ResourceLimit,
        "project_not_found" => M6ErrorCode::ProjectNotFound,
        "revision_conflict" => M6ErrorCode::RevisionConflict,
        "extension_data_quota_exceeded" => M6ErrorCode::DataQuotaExceeded,
        _ => M6ErrorCode::Crashed,
    };
    let mut failure = error(code).with_reason(match source.code.as_str() {
        "extension_permission_denied" => "extension host reported permission denied",
        "extension_scope_denied" => "extension host reported a scope denial",
        "extension_instance_stale" => "extension host reported a stale instance",
        "extension_resource_limit" => "extension host reported a resource limit",
        "project_not_found" => "extension host reported a missing project",
        "revision_conflict" => "extension host reported a revision conflict",
        "extension_data_quota_exceeded" => "extension host reported a data quota limit",
        "internal_error" => "extension host reported an internal failure",
        _ => "extension host reported an execution failure",
    });
    if let Some(id) = source
        .diagnostic_id
        .filter(|id| reported_failures.contains(id))
    {
        failure = failure.with_diagnostic_id(id);
    }
    failure
}

fn project_summary(value: ExtensionProjectSummary) -> Value {
    json!({
        "projectId": value.project_id,
        "displayName": value.display_name,
        "kind": value.kind,
        "unityVersion": value.unity_version,
        "revision": value.revision.get()
    })
}

fn input_string(input: &Value, field: &str) -> Result<String, M6Error> {
    input
        .get(field)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| error(M6ErrorCode::InvalidInput))
}

fn input_bytes(input: &Value, field: &str) -> Result<Vec<u8>, M6Error> {
    input
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| error(M6ErrorCode::InvalidInput))?
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|value| u8::try_from(value).ok())
                .ok_or_else(|| error(M6ErrorCode::InvalidInput))
        })
        .collect()
}

fn validate_component(path: &Path) -> Result<(), M6Error> {
    if !path.is_absolute()
        || path.file_name().and_then(|value| value.to_str()) != Some("extension.wasm")
    {
        return Err(error(M6ErrorCode::PackageInvalid));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|source| {
        error(M6ErrorCode::PackageInvalid)
            .with_path(path.display().to_string())
            .with_source(source)
    })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(error(M6ErrorCode::PackageInvalid));
    }
    Ok(())
}

fn wait_or_kill(child: &mut Child, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    terminate(child);
}

fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn now_ms() -> Result<u64, M6Error> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| internal())?;
    u64::try_from(duration.as_millis()).map_err(|_| internal())
}

fn error(code: M6ErrorCode) -> M6Error {
    M6Error::new(code)
}

fn internal() -> M6Error {
    error(M6ErrorCode::Internal)
}

impl PlatformExtensionRuntime {
    pub(super) fn host_executable(&self) -> PathBuf {
        self.inner.host_executable.clone()
    }
    pub(super) fn attach(&self, applications: std::sync::Weak<super::Applications>) {
        if let Ok(mut slot) = self.inner.applications.lock() {
            *slot = applications;
        }
    }
    pub(super) async fn invoke_tool(
        &self,
        provider: alcomd_application::ToolProvider,
        mut authority: alcomd_application::ToolInvocation,
        arguments: Value,
        connection: super::ConnectionState,
    ) -> Result<Value, alcomd_application::ToolError> {
        use alcomd_application::{M6Store, ToolError as E};
        let _permit = self
            .inner
            .tool_gate
            .try_acquire()
            .map_err(|_| E::ResourceLimit)?;
        let existing = self
            .active_lease(provider.record.extension_id.clone())
            .await
            .map_err(|_| E::ProviderUnavailable)?;
        let owned = existing.is_none();
        let lease = if let Some(lease) = existing {
            lease
        } else {
            let mut context = self
                .inner
                .store
                .prepare_instance(
                    provider.owner,
                    provider.record.extension_id.clone(),
                    self.daemon_epoch(),
                    now_ms().map_err(|_| E::Unavailable)?,
                )
                .await
                .map_err(|_| E::ProviderUnavailable)?;
            context.activation_kind = ExtensionActivationKind::BusinessEntry;
            let lease = context.lease.clone();
            let inner = Arc::clone(&self.inner);
            tokio::task::spawn_blocking(move || start_host(&inner, context, None))
                .await
                .map_err(|_| E::ProviderUnavailable)?
                .map_err(|_| E::ProviderUnavailable)?;
            self.inner
                .store
                .mark_instance_running(lease.clone(), now_ms().map_err(|_| E::Unavailable)?)
                .await
                .map_err(|_| E::ProviderUnavailable)?;
            lease
        };
        authority.lease = Some(lease.clone());
        let result = async {
            self.inner.store.tool_check(authority.clone(), None).await?;
            let inner = Arc::clone(&self.inner);
            let auth = authority.clone();
            tokio::task::spawn_blocking(move || {
                let mut processes = inner.processes.try_lock().map_err(|_| E::ResourceLimit)?;
                let process = processes
                    .get_mut(&auth.origin.extension_id)
                    .filter(|p| {
                        auth.lease.as_ref().is_some_and(|lease| {
                            p.lease.instance_id == lease.instance_id
                                && p.lease.lifecycle_generation == lease.lifecycle_generation
                                && p.lease.grant_revision == lease.grant_revision
                        })
                    })
                    .ok_or(E::ProviderUnavailable)?;
                let value = invoke(
                    &inner,
                    process,
                    if auth.kind == alcomd_application::ExtensionEntryKind::Cli {
                        "cli.invoke"
                    } else {
                        "mcp.invoke"
                    },
                    json!({"declaration":auth.declaration,"arguments":arguments}),
                    Duration::from_millis(5000),
                    RuntimeInvocation {
                        kind: ExtensionInvocationKind::BusinessEntry,
                        ui_authority: None,
                        mcp_authority: Some(auth),
                        mcp_connection: Some(Arc::new(connection)),
                    },
                )
                .map_err(|_| E::ProviderUnavailable)?;
                let reply: alcomd_application::ToolProviderOutcome =
                    serde_json::from_value(value).map_err(|_| E::ProviderUnavailable)?;
                if reply.fault && !owned {
                    terminate(&mut process.child);
                }
                Ok(reply)
            })
            .await
            .map_err(|_| E::ProviderUnavailable)?
        }
        .await;
        let fault = match &result {
            Ok(reply) => reply.fault,
            Err(E::ProviderUnavailable | E::OutputInvalid) => true,
            Err(_) => false,
        };
        if owned && fault {
            let _ = self
                .inner
                .store
                .record_instance_crash(
                    lease.clone(),
                    "mcp_tool_failed".into(),
                    now_ms().unwrap_or(0),
                )
                .await;
        }
        let result = match result {
            Ok(reply) => match reply.error {
                Some(e) => Err(e),
                None => Ok(reply.data),
            },
            Err(e) => Err(e),
        };
        authority.cancel();
        if owned {
            let _ = self
                .stop(
                    lease.extension_id.clone(),
                    ExtensionStopReason::InteractiveUiIdle,
                )
                .await;
            let _ = self
                .inner
                .store
                .mark_instance_stopped(lease.extension_id, now_ms().unwrap_or(0))
                .await;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capability_failure_only_accepts_core_issued_identity() {
        let id = OperationId::new().to_string();
        let response = stable_error(
            M6Error::new(M6ErrorCode::Internal)
                .with_diagnostic_id(id.clone())
                .with_source(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "private host-data failure",
                )),
        );
        assert_eq!(response.code, "internal_error");
        assert_eq!(response.diagnostic_id.as_deref(), Some(id.as_str()));
        let known = HashSet::from([id.clone()]);
        assert_eq!(
            host_error(response, &known).diagnostic_id(),
            Some(id.as_str())
        );
        let forged = host_error(
            HostStableError {
                code: "internal_error".into(),
                diagnostic_id: Some(OperationId::new().to_string()),
            },
            &known,
        );
        assert!(forged.diagnostic_id().is_none());
    }

    #[test]
    fn missing_host_and_component_keep_actual_io_cause_and_path() {
        use std::error::Error;
        let parent = std::env::temp_dir().join(OperationId::new().to_string());
        let component = parent.join("extension.wasm");
        let failure = validate_component(&component).expect_err("missing component");
        assert_eq!(failure.path(), Some(component.to_string_lossy().as_ref()));
        assert_eq!(
            failure
                .source()
                .expect("I/O cause")
                .downcast_ref::<std::io::Error>()
                .expect("original I/O error")
                .kind(),
            std::io::ErrorKind::NotFound
        );
        let executable = parent.join(format!(
            "alcomd-extension-host{}",
            std::env::consts::EXE_SUFFIX
        ));
        let failure = spawn_host_process(&executable, "dev.example.fixture", &component)
            .expect_err("missing executable");
        assert_eq!(failure.path(), Some(executable.to_string_lossy().as_ref()));
        assert_eq!(
            failure
                .source()
                .expect("I/O cause")
                .downcast_ref::<std::io::Error>()
                .expect("original I/O error")
                .kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn host_message_binding_rejects_forged_or_stale_authority() {
        let lease = ExtensionInstanceLease {
            lease_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            extension_id: "dev.example.fixture".to_owned(),
            instance_id: "00000000-0000-4000-8000-000000000002".to_owned(),
            principal_id: alcomd_application::PrincipalId::parse("extension-instance:test")
                .expect("principal"),
            publisher_fingerprint: format!("ed25519-sha256:{}", "a".repeat(64)),
            grant_revision: Revision::INITIAL,
            lifecycle_generation: Revision::INITIAL,
            daemon_epoch: "00000000-0000-4000-8000-000000000003".to_owned(),
            expires_at_ms: 60_000,
        };
        let message = HostMessage {
            protocol_version: HOST_PROTOCOL_VERSION,
            daemon_epoch: lease.daemon_epoch.clone(),
            instance_id: lease.instance_id.clone(),
            lifecycle_generation: lease.lifecycle_generation.get(),
            sequence: 7,
            body: HostMessageBody::Ready {
                nonce: "bounded-nonce".to_owned(),
            },
        };
        assert!(bound(&message, &lease, 7));

        let mut wrong_protocol = message.clone();
        wrong_protocol.protocol_version += 1;
        let mut wrong_epoch = message.clone();
        wrong_epoch.daemon_epoch = "00000000-0000-4000-8000-000000000099".to_owned();
        let mut wrong_instance = message.clone();
        wrong_instance.instance_id = "00000000-0000-4000-8000-000000000098".to_owned();
        let mut wrong_generation = message.clone();
        wrong_generation.lifecycle_generation += 1;
        let mut replayed_sequence = message;
        replayed_sequence.sequence -= 1;

        for forged in [
            wrong_protocol,
            wrong_epoch,
            wrong_instance,
            wrong_generation,
            replayed_sequence,
        ] {
            assert!(!bound(&forged, &lease, 7));
        }
    }

    #[test]
    fn ordinary_resource_writes_are_ui_actions_only() {
        for capability in [
            "host-resources.register-repository",
            "host-resources.save-template",
        ] {
            assert!(capability_allowed(
                ExtensionInvocationKind::InteractiveUiAction,
                capability
            ));
            for kind in [
                ExtensionInvocationKind::InteractiveUiRender,
                ExtensionInvocationKind::InteractiveUiClose,
                ExtensionInvocationKind::Background,
                ExtensionInvocationKind::BusinessEntry,
            ] {
                assert!(!capability_allowed(kind, capability));
            }
        }
    }

    #[test]
    fn portable_ui_capability_matrix_is_explicit_and_closed() {
        for kind in [
            ExtensionInvocationKind::Background,
            ExtensionInvocationKind::InteractiveUiClose,
            ExtensionInvocationKind::BusinessEntry,
        ] {
            assert!(!capability_allowed(kind, "host-mcp-runtime.snapshot"));
        }
        for kind in [
            ExtensionInvocationKind::InteractiveUiRender,
            ExtensionInvocationKind::InteractiveUiAction,
        ] {
            assert!(capability_allowed(kind, "host-mcp-runtime.snapshot"));
        }
        for capability in [
            "host-mcp-clients.list",
            "host-mcp-clients.create",
            "host-mcp-clients.revoke",
        ] {
            assert!(!capability_allowed(
                ExtensionInvocationKind::Background,
                capability
            ));
            assert!(!capability_allowed(
                ExtensionInvocationKind::InteractiveUiClose,
                capability
            ));
            assert!(capability_allowed(
                ExtensionInvocationKind::InteractiveUiAction,
                capability
            ));
            assert_eq!(
                capability_allowed(ExtensionInvocationKind::InteractiveUiRender, capability),
                matches!(capability, "host-mcp-clients.list")
            );
        }
        for capability in [
            "host-projects.get-summary",
            "host-data.get",
            "host-data.set",
            "host-data.delete",
        ] {
            assert!(capability_allowed(
                ExtensionInvocationKind::Background,
                capability
            ));
        }
        assert!(capability_allowed(
            ExtensionInvocationKind::InteractiveUiRender,
            "host-projects.get-summary"
        ));
        assert!(capability_allowed(
            ExtensionInvocationKind::InteractiveUiRender,
            "host-data.get"
        ));
        assert!(!capability_allowed(
            ExtensionInvocationKind::InteractiveUiRender,
            "host-data.set"
        ));
        assert!(!capability_allowed(
            ExtensionInvocationKind::InteractiveUiRender,
            "host-data.delete"
        ));
        assert!(capability_allowed(
            ExtensionInvocationKind::InteractiveUiAction,
            "host-data.set"
        ));
        assert!(capability_allowed(
            ExtensionInvocationKind::InteractiveUiAction,
            "host-data.delete"
        ));
        assert!(!capability_allowed(
            ExtensionInvocationKind::InteractiveUiClose,
            "host-data.get"
        ));
        assert!(!capability_allowed(
            ExtensionInvocationKind::InteractiveUiAction,
            "future-capability"
        ));
    }
}
