//! One supervised native process per installed extension. Pipe I/O has dedicated
//! threads so a stalled peer cannot block the async Core or another extension.
use super::Applications;
use alcomd_application::{
    self as app, ExtensionInstance as Instance, ExtensionStopReason as Reason, M6Error as Error,
    M6ErrorCode as Code, M6RuntimeAdapter,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, oneshot, watch};

const MAX_FRAME: usize = 1024 * 1024;
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(30);
type Reply = Result<Value, Error>;
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}
fn uid() -> String {
    app::OperationId::new().to_string()
}
#[derive(Default)]
struct Live {
    processes: Mutex<HashMap<String, Arc<Process>>>,
    apps: OnceLock<Weak<Applications>>,
    maintenance: AtomicBool,
}
#[derive(Clone)]
pub(super) struct PlatformExtensionRuntime {
    live: Arc<Live>,
    epoch: String,
}
struct Process {
    instance: Instance,
    mode_change: tokio::sync::Mutex<()>,
    reports: tokio::sync::Mutex<HashSet<String>>,
    child: Mutex<Child>,
    #[cfg(windows)]
    job: OnceLock<std::os::windows::io::OwnedHandle>,
    writer: SyncSender<Vec<u8>>,
    pending: Mutex<HashMap<String, oneshot::Sender<Reply>>>,
    calls: Mutex<HashMap<String, app::ExtensionLogContext>>,
    activity: Mutex<Activity>,
    inbound: Semaphore,
    active: Semaphore,
    ready: watch::Sender<Option<bool>>,
    failed: AtomicBool,
}
struct Activity {
    mode: app::ExtensionRunMode,
    following: bool,
    last: Instant,
    sessions: HashSet<String>,
    tasks: HashSet<String>,
    cancelling: HashSet<String>,
    reason: Option<Reason>,
    outstanding: usize,
    shutdown_sent: bool,
    stop_deadline: Option<Instant>,
}
impl Drop for Process {
    fn drop(&mut self) {
        let child = self.child.get_mut().unwrap_or_else(|e| e.into_inner());
        if !matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
struct Reservation<'a>(&'a Process);
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        let mut state = locked(&self.0.activity);
        state.outstanding -= 1;
        state.last = Instant::now();
    }
}
struct Pending<'a> {
    process: &'a Process,
    id: String,
    call_id: Option<String>,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if let Some(id) = &self.call_id {
            locked(&self.process.calls).remove(id);
        }
        if locked(&self.process.pending).remove(&self.id).is_some() {
            let _ = self
                .process
                .send(json!({"id":uid(),"method":"cancel","params":{"requestId":self.id}}));
        }
    }
}

// A disconnected client can drop the startup future at any await point.
// Do not leave an unconfirmed child occupying the extension's only slot.
struct Starting<'a>(&'a PlatformExtensionRuntime, &'a Arc<Process>);
impl Drop for Starting<'_> {
    fn drop(&mut self) {
        if !self.1.is_ready() {
            self.0.retire(self.1);
        }
    }
}
impl Process {
    fn is_ready(&self) -> bool {
        *self.ready.borrow() == Some(true)
    }
    async fn await_activation(&self) -> bool {
        let mut status = self.ready.subscribe();
        matches!(tokio::time::timeout(CONTROL_TIMEOUT, status.wait_for(Option::is_some)).await,
            Ok(Ok(result)) if *result == Some(true))
    }

    fn send(&self, value: Value) -> Result<(), Error> {
        let msg = serde_json::to_vec(&value).map_err(|_| Error::new(Code::InvalidInput))?;
        if msg.len() > MAX_FRAME {
            return Err(Error::new(Code::ResourceLimit));
        }
        self.writer.try_send(msg).map_err(|e| {
            Error::new(match e {
                std::sync::mpsc::TrySendError::Full(_) => Code::Busy,
                std::sync::mpsc::TrySendError::Disconnected(_) => Code::Crashed,
            })
        })
    }
    fn fail(&self) {
        self.failed.store(true, Ordering::Release);
        self.ready.send_if_modified(|status| {
            if status.is_some() {
                return false;
            }
            *status = Some(false);
            true
        });
        locked(&self.pending).clear();
    }
    fn exited(&self) -> bool {
        matches!(locked(&self.child).try_wait(), Ok(Some(_)))
    }
    fn terminate(&self) -> Result<(), Error> {
        let mut child = locked(&self.child);
        child
            .kill()
            .or_else(|err| {
                if child.try_wait()?.is_some() {
                    Ok(())
                } else {
                    Err(err)
                }
            })
            .map_err(|e| Error::new(Code::Busy).with_source(e))?;
        child
            .wait()
            .map_err(|e| Error::new(Code::Busy).with_source(e))?;
        Ok(())
    }
    fn request_stop(&self, reason: Reason) -> bool {
        let mut state = locked(&self.activity);
        if state.shutdown_sent || state.reason.is_some_and(|current| current != reason) {
            return false;
        }
        if reason == Reason::Idle
            && (state.following
                || !state.sessions.is_empty()
                || !state.tasks.is_empty()
                || state.outstanding != 0
                || (state.mode == app::ExtensionRunMode::OnDemand && state.last.elapsed() < IDLE))
        {
            return false;
        }
        if reason == Reason::Idle {
            state
                .stop_deadline
                .get_or_insert_with(|| Instant::now() + CONTROL_TIMEOUT);
        }
        state.reason = Some(reason);
        // Stop admitting work immediately. An update or installer waits for
        // dispatched calls to finish before sending the shutdown frame.
        if matches!(reason, Reason::Maintenance | Reason::Updating) && state.outstanding != 0 {
            return false;
        }
        state.shutdown_sent = self.send(json!({"id":uid(),"method":"shutdown","params":{"reason":format!("{reason:?}").to_ascii_lowercase()}})).is_ok();
        state.shutdown_sent
    }
    async fn exchange(
        &self,
        method: &str,
        params: Value,
        context: Option<app::ExtensionLogContext>,
        control: bool,
    ) -> Reply {
        if self.failed.load(Ordering::Acquire) {
            return Err(Error::new(Code::Crashed));
        }
        let _reservation = if control {
            None
        } else {
            let mut state = locked(&self.activity);
            if state.reason.is_some() || state.outstanding >= 72 {
                return Err(Error::new(Code::Busy));
            }
            state.outstanding += 1;
            Some(Reservation(self))
        };
        let timeout = if control {
            CONTROL_TIMEOUT
        } else {
            CALL_TIMEOUT
        };
        tokio::time::timeout(timeout, async {
            let _permit = if control {
                None
            } else {
                Some(
                    self.active
                        .acquire()
                        .await
                        .map_err(|_| Error::new(Code::Cancelled))?,
                )
            };
            if locked(&self.activity).reason.is_some() {
                return Err(Error::new(Code::Cancelled));
            }
            let id = uid();
            let (tx, rx) = oneshot::channel();
            let call_id = params
                .get("callId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let (Some(key), Some(ctx)) = (&call_id, context) {
                locked(&self.calls).insert(key.clone(), ctx);
            }
            let _pending = Pending {
                process: self,
                id: id.clone(),
                call_id,
            };
            locked(&self.pending).insert(id.clone(), tx);
            self.send(json!({"id":id,"method":method,"params":params}))?;
            rx.await.map_err(|_| Error::new(Code::Crashed))?
        })
        .await
        .map_err(|_| Error::new(Code::TimedOut))?
    }

    fn with_child(
        context: app::ExtensionStartContext,
        child: Child,
    ) -> (Arc<Self>, std::sync::mpsc::Receiver<Vec<u8>>) {
        let (writer, rx) = sync_channel::<Vec<u8>>(96);
        let process = Arc::new(Self {
            instance: context.instance,
            mode_change: tokio::sync::Mutex::new(()),
            reports: tokio::sync::Mutex::default(),
            child: Mutex::new(child),
            #[cfg(windows)]
            job: OnceLock::new(),
            writer,
            pending: Mutex::default(),
            calls: Mutex::default(),
            activity: Mutex::new(Activity {
                mode: context.mode,
                following: false,
                last: Instant::now(),
                sessions: HashSet::new(),
                tasks: HashSet::new(),
                cancelling: HashSet::new(),
                reason: None,
                outstanding: 0,
                shutdown_sent: false,
                stop_deadline: None,
            }),
            inbound: Semaphore::new(64),
            active: Semaphore::new(8),
            ready: watch::channel(None).0,
            failed: AtomicBool::new(false),
        });
        (process, rx)
    }
    fn spawn(context: app::ExtensionStartContext, live: &Arc<Live>) -> Result<Arc<Self>, Error> {
        let mut command = Command::new(&context.executable);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command
            .current_dir(&context.data_directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::new(Code::Crashed).with_source(e))?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| Error::new(Code::Internal))?;
        let mut output = child
            .stdout
            .take()
            .ok_or_else(|| Error::new(Code::Internal))?;
        let mut diagnostics = child
            .stderr
            .take()
            .ok_or_else(|| Error::new(Code::Internal))?;
        let (process, rx) = Self::with_child(context, child);
        #[cfg(windows)]
        {
            let job = alcomd_platform::bind_extension_process(&locked(&process.child))
                .map_err(|err| Error::new(Code::Crashed).with_source(err))?;
            process
                .job
                .set(job)
                .map_err(|_| Error::new(Code::Internal))?;
        }
        std::thread::spawn(move || {
            // Never forward arbitrary backend bytes to the user's terminal or durable log.
            let _ = std::io::copy(&mut diagnostics, &mut std::io::sink());
        });
        let weak = Arc::downgrade(&process);
        std::thread::spawn(move || {
            while let Ok(bytes) = rx.recv() {
                if input
                    .write_all(&(bytes.len() as u32).to_le_bytes())
                    .and_then(|()| input.write_all(&bytes))
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    if let Some(p) = weak.upgrade() {
                        p.fail()
                    }
                    break;
                }
            }
        });
        let weak = Arc::downgrade(&process);
        let live = Arc::downgrade(live);
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            while let Some(message) = read_frame(&mut output) {
                let Some(p) = weak.upgrade() else { break };
                let Some(id) = message["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128)
                    .map(str::to_owned)
                else {
                    break;
                };
                if let Some(method) = message["method"].as_str() {
                    let method = method.to_owned();
                    if p.inbound
                        .try_acquire()
                        .map(|permit| permit.forget())
                        .is_err()
                    {
                        let _ = p.send(
                            json!({"id":id,"error":{"code":"busy","message":"Too many callbacks"}}),
                        );
                        continue;
                    }
                    let live = live.clone();
                    handle.spawn(async move{
                        let reply=callback(&p,live,method,message["params"].clone()).await;
                        let response=match reply{
                            Ok(value)=>json!({"id":id,"result":value}),
                            Err(error)=>json!({"id":id,"error":error}),
                        };
                        if p.send(response).is_err(){let _=p.send(json!({"id":id,"error":{"code":"resource_limit","message":"Frame too large"}}));}
                        p.inbound.add_permits(1);
                    });
                } else if let Some(sender) = locked(&p.pending).remove(&id) {
                    let result = match (message.get("result"), message.get("error")) {
                        (Some(value), None) => Ok(value.clone()),
                        (None, Some(err)) => Err(Error::new(match err["code"].as_str() {
                            Some("invalid_input") => Code::InvalidInput,
                            Some("cancelled") => Code::Cancelled,
                            Some("busy") => Code::Busy,
                            Some("revision_conflict") => Code::RevisionConflict,
                            _ => Code::Internal,
                        })),
                        _ => Err(Error::new(Code::InvalidInput)),
                    };
                    let _ = sender.send(result);
                }
            }
            if let Some(p) = weak.upgrade() {
                p.fail()
            }
        });
        Ok(process)
    }
}
fn read_frame(reader: &mut impl Read) -> Option<Value> {
    let mut prefix = [0; 4];
    reader.read_exact(&mut prefix).ok()?;
    let length = u32::from_le_bytes(prefix) as usize;
    if !(1..=MAX_FRAME).contains(&length) {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

impl PlatformExtensionRuntime {
    pub(super) fn new() -> Self {
        Self {
            live: Arc::default(),
            epoch: uid(),
        }
    }
    pub(super) fn attach(&self, apps: Weak<Applications>) {
        let _ = self.live.apps.set(apps);
    }
    fn all(&self) -> Vec<Arc<Process>> {
        locked(&self.live.processes).values().cloned().collect()
    }
    fn find(&self, instance: &Instance) -> Result<Arc<Process>, Error> {
        locked(&self.live.processes)
            .get(&instance.extension_id)
            .filter(|p| p.instance == *instance && p.is_ready())
            .cloned()
            .ok_or_else(|| Error::new(Code::InstanceStale))
    }
    fn retire(&self, p: &Arc<Process>) {
        let mut processes = locked(&self.live.processes);
        if processes
            .get(&p.instance.extension_id)
            .is_some_and(|v| Arc::ptr_eq(v, p))
        {
            processes.remove(&p.instance.extension_id);
        }
        p.fail();
    }
    pub(super) async fn request(
        &self,
        instance: &Instance,
        method: &str,
        params: Value,
        context: Option<app::ExtensionLogContext>,
    ) -> Reply {
        let p = self.find(instance)?;
        let result = p.exchange(method, params, context, false).await?;
        self.find(instance)?;
        Ok(result)
    }
    pub(super) fn session(&self, instance: &Instance, id: String, open: bool) -> Result<(), Error> {
        let process = self.find(instance)?;
        let mut state = locked(&process.activity);
        if open {
            state.sessions.insert(id);
        } else {
            state.sessions.remove(&id);
            state.last = Instant::now();
        }
        Ok(())
    }
    async fn finish_process(&self, p: &Arc<Process>) {
        self.retire(p);
        if let Some(apps) = self.live.apps.get().and_then(Weak::upgrade) {
            let _ = apps
                .store
                .extension_tasks_interrupt(
                    p.instance.clone(),
                    super::current_time_ms().unwrap_or_default(),
                )
                .await;
        }
    }
    async fn notify_cancellation(&self, p: &Process) {
        let snapshot = locked(&p.activity).tasks.clone();
        if snapshot.is_empty() {
            return;
        }
        let Some(apps) = self.live.apps.get().and_then(Weak::upgrade) else {
            return;
        };
        let Ok(active) = apps.store.extension_tasks(p.instance.clone()).await else {
            return;
        };
        // Replaying the start of a completed task cannot pin an idle process.
        locked(&p.activity)
            .tasks
            .retain(|id| !snapshot.contains(id) || active.iter().any(|(task, _)| task == id));
        for (task_id, cancel) in active {
            if cancel {
                let mut state = locked(&p.activity);
                if state.tasks.contains(&task_id)
                    && !state.cancelling.contains(&task_id)
                    && p.send(json!({"id":uid(),"method":"cancel","params":{"taskId":task_id}}))
                        .is_ok()
                {
                    state.cancelling.insert(task_id);
                }
            }
        }
    }
    pub(super) async fn maintenance(&self) -> Vec<u32> {
        self.live.maintenance.store(true, Ordering::Release);
        let mut pending = Vec::new();
        for p in self.all() {
            p.request_stop(Reason::Maintenance);
            if p.exited() {
                self.retire_maintenance_exit(&p).await;
            } else {
                pending.push(locked(&p.child).id());
            }
        }
        pending.sort_unstable();
        pending
    }
    async fn retire_maintenance_exit(&self, p: &Arc<Process>) {
        self.finish_process(p).await;
        if let Some(apps) = self.live.apps.get().and_then(Weak::upgrade) {
            use alcomd_application::M6Store;
            let _ = apps
                .store
                .mark_instance_stopped(
                    p.instance.extension_id.clone(),
                    super::current_time_ms().unwrap_or_default(),
                )
                .await;
        }
    }
    pub(super) async fn resume(&self) {
        // Keep starts blocked until exits since the last maintenance poll have
        // been reconciled. A dead instance must not suppress a follower restart.
        for p in self.all() {
            if locked(&p.activity).reason != Some(Reason::Maintenance) {
                continue;
            }
            if p.exited() {
                self.retire_maintenance_exit(&p).await;
            } else {
                let mut state = locked(&p.activity);
                // A delivered shutdown cannot be withdrawn. Keep the reason until
                // poll retires the child, so the exit never counts as a crash.
                if state.shutdown_sent {
                    state
                        .stop_deadline
                        .get_or_insert_with(|| Instant::now() + CONTROL_TIMEOUT);
                } else {
                    state.reason = None;
                }
            }
        }
        self.live.maintenance.store(false, Ordering::Release);
    }
}

impl M6RuntimeAdapter for PlatformExtensionRuntime {
    fn daemon_epoch(&self) -> String {
        self.epoch.clone()
    }
    async fn start(
        &self,
        context: app::ExtensionStartContext,
        commit: impl Future<Output = Result<(), Error>> + Send,
    ) -> Result<(), Error> {
        let id = context.instance.extension_id.clone();
        let hello = json!({"protocol":1,"instanceId":context.instance.instance_id,"extensionId":id,"packageDigest":app::encode_hex(&context.instance.package_digest),"dataDirectory":context.data_directory,"runMode":context.mode});
        let p = {
            let mut processes = locked(&self.live.processes);
            if self.live.maintenance.load(Ordering::Acquire) || processes.contains_key(&id) {
                return Err(Error::new(Code::Busy));
            }
            let p = Process::spawn(context, &self.live)?;
            processes.insert(id, p.clone());
            p
        };
        let _starting = Starting(self, &p);
        if p.exchange("hello", hello.clone(), None, true).await? != hello || p.exited() {
            return Err(Error::new(Code::ApiUnsupported));
        }
        commit.await?;
        if p.failed.load(Ordering::Acquire) || p.exited() {
            return Err(Error::new(Code::Crashed));
        }
        p.ready.send_replace(Some(true));
        Ok(())
    }
    async fn running(&self, id: &str) -> Option<Instance> {
        locked(&self.live.processes)
            .get(id)
            .map(|p| p.instance.clone())
    }
    async fn stop(&self, id: String, reason: Reason) -> Result<(), Error> {
        let Some(p) = locked(&self.live.processes).get(&id).cloned() else {
            return Ok(());
        };
        p.request_stop(reason);
        let started = Instant::now();
        while !p.exited() {
            p.request_stop(reason);
            if started.elapsed()
                >= if reason == Reason::Updating {
                    CALL_TIMEOUT + CONTROL_TIMEOUT
                } else {
                    CONTROL_TIMEOUT
                }
            {
                if reason == Reason::Maintenance {
                    return Err(Error::new(Code::Busy));
                }
                p.terminate()?;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        self.finish_process(&p).await;
        Ok(())
    }
    async fn poll(&self) -> Vec<(Instance, Reason)> {
        let mut ended = Vec::new();
        for p in self.all() {
            if !p.is_ready() {
                continue;
            }
            let reason = {
                let mut state = locked(&p.activity);
                state.following = self.follows(state.mode);
                state.reason
            };
            if p.exited() || p.failed.load(Ordering::Acquire) {
                if !p.exited()
                    && self
                        .stop(p.instance.extension_id.clone(), Reason::Crashed)
                        .await
                        .is_err()
                {
                    continue;
                }
                if self.find(&p.instance).is_ok() {
                    self.finish_process(&p).await;
                }
                ended.push((p.instance.clone(), reason.unwrap_or(Reason::Crashed)));
            } else if matches!(reason, Some(Reason::Idle | Reason::Maintenance))
                || p.request_stop(Reason::Idle)
            {
                // Installer maintenance may drop this poll. The original deadline
                // belongs to the child, and ordinary polls never wait for it.
                let expired = locked(&p.activity)
                    .stop_deadline
                    .is_some_and(|deadline| Instant::now() >= deadline);
                if expired
                    && !self.live.maintenance.load(Ordering::Acquire)
                    && p.terminate().is_ok()
                {
                    self.finish_process(&p).await;
                    ended.push((p.instance.clone(), reason.unwrap_or(Reason::Idle)));
                }
            } else {
                self.notify_cancellation(&p).await;
            }
        }
        ended
    }
    fn follows(&self, mode: app::ExtensionRunMode) -> bool {
        use app::ExtensionRunMode::*;
        let index = match mode {
            OnDemand => return false,
            FollowCore => return true,
            FollowGui => 0,
            FollowCli => 1,
            FollowMcp => 2,
        };
        self.live
            .apps
            .get()
            .and_then(Weak::upgrade)
            .is_some_and(|apps| {
                apps.client_registry
                    .connected_clients(alcomd_platform::PRODUCT_CLIENT_NAMES)[index]
            })
    }
    async fn shutdown(&self, maintenance: bool) -> Result<(), Error> {
        let reason = if maintenance {
            Reason::Maintenance
        } else {
            Reason::DaemonShutdown
        };
        for p in self.all() {
            p.request_stop(reason);
        }
        for p in self.all() {
            self.stop(p.instance.extension_id.clone(), reason).await?;
        }
        Ok(())
    }
}

fn callback_error(code: &str) -> Value {
    json!({"code":code,"message":"Extension callback could not complete"})
}
fn callback_failure(error: app::ToolError) -> Value {
    callback_error(match error {
        app::ToolError::ResourceLimit => "resource_limit",
        app::ToolError::IdempotencyConflict => "idempotency_conflict",
        app::ToolError::RevisionConflict => "revision_conflict",
        app::ToolError::InvalidInput => "invalid_input",
        app::ToolError::Unavailable => "unavailable",
        _ => "extension_instance_stale",
    })
}
#[derive(serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ReportValue {
    Ratio(f64),
    Count {
        completed: u64,
        total: u64,
        unit: app::WorkUnit,
    },
    Unbounded {
        completed: u64,
        unit: app::WorkUnit,
    },
}

impl ReportValue {
    fn work(self) -> Option<app::WorkCount> {
        match self {
            Self::Ratio(value) if (0.0..=1.0).contains(&value) => {
                let percent = if value == 1.0 {
                    100
                } else {
                    ((100.0 * value).round() as u8).min(99)
                };
                Some(app::WorkCount::percent(percent))
            }
            Self::Count {
                completed,
                total,
                unit: unit @ (app::WorkUnit::Bytes | app::WorkUnit::Files | app::WorkUnit::Steps),
            } => Some(app::WorkCount {
                completed,
                total: Some(total),
                unit,
            }),
            Self::Unbounded {
                completed,
                unit: unit @ (app::WorkUnit::Bytes | app::WorkUnit::Files | app::WorkUnit::Steps),
            } => Some(app::WorkCount {
                completed,
                total: None,
                unit,
            }),
            _ => None,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
enum TaskProgress {
    Register {
        child_id: u32,
        title: String,
        weight: u32,
    },
    Child {
        child_id: u32,
        value: ReportValue,
    },
    Direct(ReportValue),
}

async fn callback(
    p: &Process,
    live: Weak<Live>,
    method: String,
    mut input: Value,
) -> Result<Value, Value> {
    let invalid = || callback_error("invalid_input");
    let stale = || callback_error("extension_instance_stale");
    let live = live.upgrade().ok_or_else(stale)?;
    let apps = live.apps.get().and_then(Weak::upgrade).ok_or_else(stale)?;
    if !p.await_activation().await
        || p.failed.load(Ordering::Acquire)
        || {
            let state = locked(&p.activity);
            let draining = matches!(state.reason, Some(Reason::Updating | Reason::Maintenance))
                && !state.shutdown_sent
                && input.get("callId").is_some();
            state.reason.is_some() && !draining && method != "task.complete"
        }
        || !locked(&live.processes)
            .get(&p.instance.extension_id)
            .is_some_and(|item| item.instance == p.instance)
    {
        return Err(stale());
    }
    let object = input.as_object_mut().ok_or_else(invalid)?;
    let call = object.remove("callId");
    let managed = call.is_some();
    let mut context = if let Some(id) = call {
        locked(&p.calls)
            .get(id.as_str().ok_or_else(invalid)?)
            .cloned()
            .ok_or_else(stale)?
    } else {
        app::ExtensionLogContext {
            instance: p.instance.clone(),
            owner: app::PrincipalId::local_owner(),
            actor: "Extension".into(),
            execution_id: p.instance.instance_id.clone(),
            parent_execution_id: None,
        }
    };
    match method.as_str() {
        "lifecycle.setMode" => {
            if object.len() != 1 {
                return Err(invalid());
            }
            let mode = serde_json::from_value(object.remove("mode").ok_or_else(invalid)?)
                .map_err(|_| invalid())?;
            let _guard = p.mode_change.lock().await;
            apps.m6
                .set_run_mode(p.instance.clone(), mode)
                .await
                .map_err(|_| stale())?;
            let mut state = locked(&p.activity);
            state.mode = mode;
            state.following = apps.extension_runtime.follows(mode);
            state.last = Instant::now();
            Ok(json!({"mode":mode}))
        }
        "activity.report" => {
            let report: app::ExtensionActivityReport =
                serde_json::from_value(input).map_err(|_| invalid())?;
            let ongoing = matches!(
                report.outcome,
                app::LogOutcome::Started | app::LogOutcome::Waiting
            );
            // Serialize autonomous admission and persistence per process. Concurrent
            // starts must not both acknowledge the last available slot.
            let mut reports = if managed {
                None
            } else {
                Some(p.reports.lock().await)
            };
            if let Some(active) = &reports {
                context.execution_id = report.execution_id.clone().unwrap_or_else(uid);
                let inactive = report
                    .execution_id
                    .as_ref()
                    .is_some_and(|id| !active.contains(id));
                let full = ongoing && report.execution_id.is_none() && active.len() >= 128;
                if inactive || full {
                    let execution = apps
                        .store
                        .autonomous_activity_receipt(context, report)
                        .await
                        .map_err(callback_failure)?
                        .ok_or_else(|| {
                            if full {
                                callback_error("resource_limit")
                            } else {
                                stale()
                            }
                        })?;
                    return Ok(json!({"accepted":false,"executionId":execution}));
                }
            }
            let (accepted, execution) = apps
                .store
                .record_extension_activity(context, report)
                .await
                .map_err(callback_failure)?;
            if accepted && let Some(active) = &mut reports {
                if ongoing {
                    active.insert(execution.clone());
                } else {
                    active.remove(&execution);
                }
            }
            Ok(json!({"accepted":accepted,"executionId":execution}))
        }
        "task.start" | "task.complete" | "task.progress" => {
            let id = object
                .remove("taskId")
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 64
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                })
                .ok_or_else(invalid)?;
            let now = super::current_time_ms().map_err(|_| stale())?;
            if method == "task.start" {
                if !object.is_empty() {
                    return Err(invalid());
                }
                if !managed {
                    context.execution_id = uid();
                }
                let operation = apps
                    .store
                    .extension_task_start(context, id.clone(), now)
                    .await
                    .map_err(callback_failure)?;
                locked(&p.activity).tasks.insert(id);
                return Ok(json!({"operationId":operation}));
            }
            // The store checks the exact instance binding and only accepts an
            // identical terminal outcome after completion. Progress is live-only.
            if method == "task.progress" && !locked(&p.activity).tasks.contains(&id) {
                return Err(stale());
            }
            let (outcome, progress) = if method == "task.progress" {
                let value = serde_json::from_value(object.remove("value").ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
                let report = match value {
                    TaskProgress::Register {
                        child_id,
                        title,
                        weight,
                    } => app::ExtensionProgress::Register {
                        id: child_id,
                        title,
                        weight,
                    },
                    TaskProgress::Child { child_id, value } => app::ExtensionProgress::Report {
                        id: child_id,
                        work: value.work().ok_or_else(invalid)?,
                    },
                    TaskProgress::Direct(value) => {
                        app::ExtensionProgress::Direct(value.work().ok_or_else(invalid)?)
                    }
                };
                (app::LogOutcome::Started, Some(report))
            } else {
                let outcome = match object.remove("outcome").as_ref().and_then(Value::as_str) {
                    Some("succeeded") => app::LogOutcome::Succeeded,
                    Some("failed") => app::LogOutcome::Failed,
                    Some("cancelled") => app::LogOutcome::Cancelled,
                    _ => return Err(invalid()),
                };
                (outcome, None)
            };
            if !object.is_empty() {
                return Err(invalid());
            }
            let cancel = apps
                .store
                .extension_task_update(p.instance.clone(), id.clone(), outcome, progress, now)
                .await
                .map_err(callback_failure)?;
            if method == "task.complete" {
                let mut state = locked(&p.activity);
                state.tasks.remove(&id);
                state.cancelling.remove(&id);
                state.last = Instant::now();
            }
            Ok(json!({"cancelRequested":cancel}))
        }
        "core.request" => {
            let name = object
                .remove("method")
                .and_then(|v| v.as_str().map(str::to_owned))
                .ok_or_else(invalid)?;
            let mut params = object
                .remove("params")
                .filter(Value::is_object)
                .ok_or_else(invalid)?;
            let mcp = managed && context.owner == *app::AccessContext::local_mcp().principal();
            let access = if mcp {
                app::AccessContext::local_mcp()
            } else {
                app::AccessContext::local_owner()
            }
            .with_actor(context.actor.clone());
            let step = object.remove("stepId");
            if !object.is_empty() || !alcomd_protocol::has_safe_wire_numbers(&params) {
                return Err(invalid());
            }
            if let Some(step) = step {
                let step_id = step
                    .as_str()
                    .filter(|id| {
                        !id.is_empty()
                            && id.len() <= 64
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    })
                    .ok_or_else(invalid)?
                    .to_owned();
                let call_id = locked(&p.calls)
                    .iter()
                    .find(|(_, ctx)| ctx.execution_id == context.execution_id)
                    .map(|(id, _)| id.clone())
                    .ok_or_else(stale)?;
                if params.get("idempotencyKey").is_some() {
                    return Err(invalid());
                }
                let key = apps
                    .store
                    .entry_step(alcomd_store::EntryStep {
                        call_id,
                        instance_id: p.instance.instance_id.clone(),
                        step_id,
                        principal: access.principal().clone(),
                        method: name.clone(),
                        request_fingerprint: app::tool_request_fingerprint(&name, &params)
                            .map_err(|_| invalid())?,
                    })
                    .await
                    .map_err(callback_failure)?;
                params["idempotencyKey"] = Value::String(key);
            } else if managed && params.get("idempotencyKey").is_some() {
                return Err(invalid());
            }
            let request = alcomd_protocol::RequestEnvelope {
                id: uid(),
                method: name.clone(),
                params: params.clone(),
            };
            let state = super::ConnectionState {
                role: mcp.then_some(alcomd_protocol::ConnectionRole::Mcp),
                connection_id: p.instance.instance_id.clone(),
                client_instance_id: Some(p.instance.instance_id.clone()),
                actor: "Extension".into(),
                handshake_complete: true,
                capabilities: super::supported_capabilities()
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            };
            let payload =
                serde_json::to_vec(&json!({"id":request.id,"method":name,"params":params}))
                    .map_err(|_| invalid())?;
            let linked = managed.then_some(&context);
            let dispatch =
                super::dispatch_authenticated(request, &state, &apps, &access, &payload, linked);
            let response = if mcp {
                app::with_workflow_authentication(app::ToolAuthentication::LocalMcp, dispatch).await
            } else {
                dispatch.await
            }
            .response;
            if let Some(error) = response.get("error") {
                Err(error.clone())
            } else {
                Ok(response["result"].clone())
            }
        }
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_oversize_empty_truncated_and_invalid_frames() {
        for body in [
            vec![0, 0, 0, 0],
            vec![1, 0, 0, 0, 255],
            vec![2, 0, 0, 0, 48],
            vec![1, 0, 16, 0],
        ] {
            assert!(read_frame(&mut body.as_slice()).is_none())
        }
        assert_eq!(
            read_frame(&mut [2, 0, 0, 0, b'{', b'}'].as_slice()),
            Some(json!({}))
        );
    }

    // This test binary doubles as a process that does not cooperate with
    // shutdown. Only the child receives the environment marker and pipe.
    #[test]
    fn blocked_backend() {
        if std::env::var_os("ALCOMD_TEST_WAIT_FOR_BACKEND_EOF").is_some() {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        }
    }

    fn rig() -> (
        PlatformExtensionRuntime,
        Arc<Process>,
        std::sync::mpsc::Receiver<Vec<u8>>,
    ) {
        let runtime = PlatformExtensionRuntime::new();
        let child = Command::new(std::env::current_exe().expect("current test binary"))
            .args(["--exact", "m6_runtime::tests::blocked_backend"])
            .env("ALCOMD_TEST_WAIT_FOR_BACKEND_EOF", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("test child");
        let (p, rx) = Process::with_child(
            app::ExtensionStartContext {
                instance: Instance {
                    extension_id: "dev.test.queue".into(),
                    instance_id: uid(),
                    lifecycle_generation: app::Revision::INITIAL,
                    daemon_epoch: runtime.daemon_epoch(),
                    package_digest: [1; 32],
                },
                executable: String::new(),
                data_directory: String::new(),
                mode: app::ExtensionRunMode::OnDemand,
            },
            child,
        );
        locked(&runtime.live.processes).insert(p.instance.extension_id.clone(), p.clone());
        (runtime, p, rx)
    }

    #[cfg(windows)]
    #[test]
    fn releasing_core_job_stops_an_unresponsive_backend() {
        let (_runtime, process, _rx) = rig();
        let mut child = locked(&process.child);
        let job = alcomd_platform::bind_extension_process(&child).expect("bind child");
        assert!(child.try_wait().expect("query child exit").is_none());
        drop(job);
        let start = Instant::now();
        while child.try_wait().expect("query child exit").is_none() {
            assert!(start.elapsed() < CONTROL_TIMEOUT);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[tokio::test]
    async fn activation_waits_for_commit_and_abandoned_startup_releases_slot() {
        let (runtime, p, _rx) = rig();
        let mut waiting = std::pin::pin!(p.await_activation());
        assert!(
            tokio::time::timeout(Duration::from_millis(1), &mut waiting)
                .await
                .is_err()
        );
        drop(Starting(&runtime, &p));
        assert!(!waiting.await);
        assert!(runtime.all().is_empty());
        let (runtime, live, _rx) = rig();
        live.ready.send_replace(Some(true));
        drop(Starting(&runtime, &live));
        assert!(live.await_activation().await);
        assert!(!runtime.all().is_empty());
    }

    #[tokio::test]
    async fn resume_retires_a_follower_that_exited_between_maintenance_polls() {
        let (runtime, process, _rx) = rig();
        locked(&process.activity).mode = app::ExtensionRunMode::FollowCore;
        let pid = locked(&process.child).id();
        assert_eq!(runtime.maintenance().await, vec![pid]);
        locked(&process.child).stdin.take();
        locked(&process.child).wait().expect("shutdown after EOF");
        runtime.resume().await;
        assert!(
            runtime
                .running(&process.instance.extension_id)
                .await
                .is_none()
        );
        assert!(!runtime.live.maintenance.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn saturation_cancellation_and_maintenance_never_kill_the_pending_child() {
        let (runtime, p, rx) = rig();
        p.ready.send_replace(Some(true));
        let mut workers = tokio::task::JoinSet::new();
        for _ in 0..72 {
            let p = p.clone();
            workers.spawn(async move { p.exchange("entry.invoke", json!({}), None, false).await });
        }
        tokio::time::timeout(Duration::from_secs(4), async {
            while locked(&p.activity).outstanding != 72 || locked(&p.pending).len() != 8 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("8 active + 64 queued");
        assert_eq!(
            p.exchange("entry.invoke", json!({}), None, false)
                .await
                .expect_err("full")
                .code(),
            Code::Busy
        );
        let ids: HashSet<_> = rx
            .try_iter()
            .map(|b| serde_json::from_slice::<Value>(&b).expect("request")["id"].to_string())
            .collect();
        assert_eq!(ids.len(), 8);
        let pid = locked(&p.child).id();
        assert_eq!(runtime.maintenance().await, vec![pid]);
        assert!(rx.try_recv().is_err(), "still draining");
        runtime.resume().await;
        assert!(locked(&p.activity).reason.is_none(), "unsent stop revoked");
        assert_eq!(runtime.maintenance().await, vec![pid]);
        workers.shutdown().await;
        let cancelled: HashSet<_> = rx
            .try_iter()
            .map(|b| {
                serde_json::from_slice::<Value>(&b).expect("cancel")["params"]["requestId"]
                    .to_string()
            })
            .collect();
        assert_eq!(ids, cancelled);
        assert!(locked(&p.pending).is_empty());
        assert_eq!(locked(&p.activity).outstanding, 0);
        assert_eq!(runtime.maintenance().await, vec![pid]);
        assert_eq!(
            serde_json::from_slice::<Value>(&rx.try_recv().expect("shutdown")).expect("frame")["method"],
            "shutdown"
        );
        assert_eq!(runtime.maintenance().await, vec![pid]);
        assert!(rx.try_recv().is_err(), "shutdown not repeated");
        runtime.resume().await;
        assert_eq!(locked(&p.activity).reason, Some(Reason::Maintenance));
        assert!(!p.exited());
        locked(&p.child).stdin.take();
        locked(&p.child).wait().expect("cooperative exit");
        let ended = runtime.poll().await;
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].1, Reason::Maintenance);
        assert!(runtime.running(&p.instance.extension_id).await.is_none());
    }

    #[tokio::test]
    async fn cancelled_maintenance_bounds_a_hung_shutdown_without_counting_a_crash() {
        let (runtime, p, rx) = rig();
        p.ready.send_replace(Some(true));
        locked(&p.activity).mode = app::ExtensionRunMode::FollowCore;
        let pid = locked(&p.child).id();
        assert_eq!(runtime.maintenance().await, vec![pid]);
        rx.try_recv().expect("shutdown");
        runtime.resume().await;
        assert!(locked(&p.activity).stop_deadline.is_some());
        assert!(runtime.poll().await.is_empty());
        locked(&p.activity).stop_deadline = Some(Instant::now());
        let ended = runtime.poll().await;
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].1, Reason::Maintenance);
        assert!(p.exited());
        assert!(rx.try_recv().is_err());
        assert!(runtime.running(&p.instance.extension_id).await.is_none());
    }

    #[tokio::test]
    async fn idle_deadline_survives_installer_maintenance_and_does_not_resend_shutdown() {
        let (runtime, p, rx) = rig();
        p.ready.send_replace(Some(true));
        locked(&p.activity).last = Instant::now() - IDLE;
        assert!(runtime.poll().await.is_empty());
        let frame: Value =
            serde_json::from_slice(&rx.try_recv().expect("shutdown")).expect("frame");
        assert_eq!(frame["method"], "shutdown");
        let pid = locked(&p.child).id();
        assert_eq!(runtime.maintenance().await, vec![pid]);
        locked(&p.activity).stop_deadline = Some(Instant::now());
        assert_eq!(runtime.maintenance().await, vec![pid]);
        runtime.resume().await;
        let ended = runtime.poll().await;
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].1, Reason::Idle);
        assert!(p.exited());
        assert!(rx.try_recv().is_err());
        assert!(runtime.running(&p.instance.extension_id).await.is_none());
    }

    #[test]
    fn active_tasks_prevent_idle_stop() {
        let (_runtime, p, _rx) = rig();
        let mut activity = locked(&p.activity);
        activity.last = Instant::now() - IDLE;
        activity.tasks.insert("job".into());
        drop(activity);
        assert!(!p.request_stop(Reason::Idle));
        locked(&p.activity).tasks.clear();
        assert!(p.request_stop(Reason::Idle));
    }
}
