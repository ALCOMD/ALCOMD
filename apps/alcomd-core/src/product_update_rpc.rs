//! One account-wide update session, independent of any particular client connection.
use super::product_download::{self, AvailableUpdate};
use super::{
    AccessContext, Applications, DispatchAction, application_error, error_action, invalid,
    success_action,
};
use alcomd_application::{
    ConfigUpdateSource,
    product_update::{Action, Phase},
};
use alcomd_protocol::{self as rpc, ProductUpdateStatus as Status, RpcError};
use alcomd_updater::{
    product_update::{
        DownloadPreference, InstalledProductUpdater, UpdateFormat, prepare_desktop_update_storage,
        product_update_origin,
    },
    session::{LIMIT, Reply, Request},
};
use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::{Mutex, oneshot},
    task::JoinHandle,
    time::{Instant, timeout},
};

pub(super) fn handles(method: &str) -> bool {
    matches!(
        method,
        rpc::METHOD_PRODUCT_UPDATE_STATUS
            | rpc::METHOD_PRODUCT_UPDATE_CHECK
            | rpc::METHOD_PRODUCT_UPDATE_DOWNLOAD
            | rpc::METHOD_PRODUCT_UPDATE_INSTALL
            | rpc::METHOD_PRODUCT_UPDATE_CANCEL
    )
}

fn action(method: &str, params: serde_json::Value) -> Option<Action> {
    let empty = params.as_object().is_some_and(|o| o.is_empty());
    match method {
        rpc::METHOD_PRODUCT_UPDATE_STATUS if empty => Some(Action::Status),
        rpc::METHOD_PRODUCT_UPDATE_CHECK if empty => Some(Action::Check),
        rpc::METHOD_PRODUCT_UPDATE_CANCEL if empty => Some(Action::Cancel),
        rpc::METHOD_PRODUCT_UPDATE_DOWNLOAD => {
            let p: rpc::ProductUpdateDownloadParams = serde_json::from_value(params).ok()?;
            valid_version(&p.version).then_some(Action::Download(p.version))
        }
        rpc::METHOD_PRODUCT_UPDATE_INSTALL => {
            let p: rpc::ProductUpdateInstallParams = serde_json::from_value(params).ok()?;
            (valid_version(&p.version) && p.confirm).then_some(Action::Install {
                version: p.version,
                confirm: p.confirm,
            })
        }
        _ => None,
    }
}

fn valid_version(v: &str) -> bool {
    (1..=256).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
}

pub(super) async fn dispatch(
    request: rpc::RequestEnvelope,
    apps: &Applications,
    access: &AccessContext,
) -> DispatchAction {
    let id = request.id;
    let Some(action) = action(&request.method, request.params) else {
        return invalid(id);
    };
    if let Err(e) = action.authorize(access) {
        return application_error(id, e);
    }
    let result = apps.product_updates.run(action, apps, access).await;
    match result {
        Ok(status) => success_action(id, status, None),
        Err(error) => error_action(Some(id), error, false),
    }
}

struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
}
impl Worker {
    fn spawn(path: &Path) -> io::Result<Self> {
        let mut cmd = Command::new(path);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = cmd
            .arg("serve-installation")
            .current_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let output = BufReader::new(child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?);
        Ok(Self { child, output })
    }
    async fn exchange(&mut self, request: Request) -> io::Result<Reply> {
        let mut data = serde_json::to_vec(&request)?;
        data.push(b'\n');
        if data.len() > LIMIT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.child
            .stdin
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(&data)
            .await?;
        let mut response = Vec::new();
        (&mut self.output)
            .take(LIMIT as u64)
            .read_until(b'\n', &mut response)
            .await?;
        if response.last() != Some(&b'\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(serde_json::from_slice(&response)?)
    }
}

enum Outcome {
    Checked(Option<Box<AvailableUpdate>>),
    Downloaded(String, [u8; 32], UpdateFormat),
    Pending(Box<product_download::PendingUpdate>),
    Installation(Box<Worker>, Reply),
}

struct Job {
    phase: Status,
    cancel: oneshot::Sender<()>,
    handle: JoinHandle<io::Result<Outcome>>,
}
struct Session {
    status: Status,
    worker: Option<Worker>,
    task: Option<Job>,
    expires: Instant,
    offer: Option<Box<AvailableUpdate>>,
    staged: Option<(String, [u8; 32], UpdateFormat)>,
}
impl Session {
    fn new(status: Status) -> Self {
        Self {
            status,
            offer: None,
            staged: None,
            worker: None,
            task: None,
            expires: Instant::now(),
        }
    }
    fn phase(&self) -> Phase<'_> {
        match &self.status {
            Status::Available { version, .. } => Phase::Available(version),
            Status::Ready { version, .. } => Phase::Ready(version),
            Status::Checking => Phase::Checking,
            Status::Downloading => Phase::Downloading,
            Status::Idle | Status::Failed | Status::Current | Status::InstallFailed => Phase::Idle,
            _ => Phase::HandedOff,
        }
    }
    fn start(
        &mut self,
        status: Status,
        seconds: u64,
        work: impl Future<Output = anyhow::Result<Outcome>> + Send + 'static,
    ) {
        let (cancel, stopped) = oneshot::channel();
        let phase = std::mem::replace(&mut self.status, status);
        self.task = Some(Job {
            phase,
            cancel,
            handle: tokio::spawn(async move {
                let result = tokio::select! {
                    biased;
                    _ = stopped => return Err(io::ErrorKind::Interrupted.into()),
                    result = timeout(Duration::from_secs(seconds), work) =>
                        result.map_err(|_| io::ErrorKind::TimedOut)?.map_err(io::Error::other)?,
                };
                if let Outcome::Pending(pending) = result {
                    let staged = pending.publish().await.map_err(io::Error::other)?;
                    Ok(Outcome::Downloaded(
                        staged.offer.version().to_string(),
                        staged.catalog_sha256,
                        staged.offer.format(),
                    ))
                } else {
                    Ok(result)
                }
            }),
        });
    }

    fn install_command(&mut self, mut worker: Worker, command: Request) {
        let (status, limit) = match command {
            Request::Install { .. } => (Status::Installing, 180),
            Request::PollInstaller => (Status::InstallerOpen, 5),
        };
        self.start(status, limit, async move {
            let reply = worker.exchange(command).await?;
            Ok(Outcome::Installation(Box::new(worker), reply))
        });
    }

    async fn refresh(&mut self) {
        if self.task.as_ref().is_some_and(|j| j.handle.is_finished()) {
            let Some(job) = self.task.take() else { return };
            self.expires = Instant::now() + Duration::from_secs(60);
            self.status = Status::Failed;
            if let Ok(Ok(result)) = job.handle.await {
                self.status = match (job.phase, result) {
                    (_, Outcome::Checked(None)) => Status::Current,
                    (_, Outcome::Checked(Some(offer))) => {
                        let version = offer.offer().version().to_string();
                        self.offer = Some(offer);
                        Status::Available {
                            version,
                            bytes: None,
                        }
                    }
                    (
                        Status::Available { version, .. },
                        Outcome::Downloaded(actual, digest, format),
                    ) if actual == version => {
                        self.staged = Some((actual, digest, format));
                        Status::Ready {
                            version,
                            installer: matches!(format, UpdateFormat::Inno | UpdateFormat::Msi),
                        }
                    }
                    (Status::InstallerOpen, Outcome::Installation(_, Reply::Ready(version)))
                        if self.staged.as_ref().is_some_and(|(v, _, _)| v == &version) =>
                    {
                        Status::Ready {
                            version,
                            installer: true,
                        }
                    }
                    (
                        Status::Ready { .. } | Status::InstallerOpen,
                        Outcome::Installation(worker, Reply::InstallerOpen),
                    ) => {
                        self.worker = Some(*worker);
                        Status::InstallerOpen
                    }
                    (Status::Ready { .. }, Outcome::Installation(_, Reply::Restarting)) => {
                        Status::Restarting
                    }
                    _ => Status::Failed,
                };
            }
            if matches!(
                self.status,
                Status::Available { .. } | Status::Ready { .. } | Status::InstallerOpen
            ) {
                self.expires = Instant::now() + Duration::from_secs(900);
            } else {
                self.staged = None;
                self.offer = None;
            }
        }
        if (self.staged.is_some() || self.offer.is_some())
            && self.expires <= Instant::now()
            && self.task.is_none()
            && !matches!(self.status, Status::InstallerOpen)
        {
            *self = Self::new(Status::Idle);
        }
    }
}

pub(super) struct Updates {
    data: alcomd_platform::DataConfig,
    session: Mutex<Session>,
}

impl Updates {
    pub fn new(data: &alcomd_platform::DataConfig) -> Self {
        Self {
            data: data.clone(),
            session: Mutex::new(Session::new(Status::Idle)),
        }
    }
    /// Keep the daemon alive across short-lived CLI invocations. Maintenance
    /// still takes precedence and Linux update handoff must release the daemon lock.
    pub async fn idle_policy(&self) -> Option<bool> {
        let mut s = self.session.lock().await;
        s.refresh().await;
        if s.status == Status::Restarting {
            return Some(false);
        }
        if s.task.is_some()
            || (!matches!(s.status, Status::InstallerOpen) && s.expires > Instant::now())
        {
            return Some(true);
        }
        None
    }
    fn installation(&self) -> io::Result<Result<(UpdateFormat, PathBuf), Status>> {
        if self.data.data_directory().is_some() {
            return Ok(Err(Status::Unsupported));
        }
        #[cfg(windows)]
        {
            if alcomd_platform::windows_in_store_package()? {
                return Ok(Err(Status::MicrosoftStore));
            }
            let exe = std::env::current_exe()?;
            if let Some(entry) = alcomd_platform::windows_desktop_installation(&exe)?
                && let Some(format) = UpdateFormat::for_windows(entry.channel)
            {
                let worker = exe.with_file_name(alcomd_platform::WINDOWS_UPDATER_EXECUTABLE_NAME);
                return Ok(Ok((format, worker)));
            }
        }
        #[cfg(target_os = "linux")]
        {
            let exe = std::env::current_exe()?;
            if let Some(runtime) = alcomd_platform::linux_mounted_appimage_runtime(&exe)?
                && alcomd_platform::linux_portable_update_updater(&exe, &self.data)?.is_some()
            {
                return Ok(Ok((
                    UpdateFormat::Appimage,
                    runtime.join(alcomd_platform::LINUX_UPDATER_EXECUTABLE_NAME),
                )));
            }
            if let Some(runtime) = alcomd_platform::linux_deb_update_runtime(&exe)? {
                return Ok(Ok((
                    UpdateFormat::Deb,
                    runtime.join(alcomd_platform::LINUX_UPDATER_EXECUTABLE_NAME),
                )));
            }
        }
        #[cfg(target_os = "macos")]
        {
            let exe = std::env::current_exe()?;
            if alcomd_platform::macos_installation_core(&exe)?.as_deref() == Some(exe.as_path()) {
                return Ok(Err(Status::MacosBundle));
            }
        }
        Ok(Err(Status::Unsupported))
    }

    async fn run(
        &self,
        action: Action,
        apps: &Applications,
        access: &AccessContext,
    ) -> Result<Status, RpcError> {
        let fail = || RpcError::internal(alcomd_application::OperationId::new().to_string());
        let (format, path) = match self.installation().map_err(|_| fail())? {
            Ok(installation) => installation,
            Err(status) => return Ok(status),
        };
        let mut s = self.session.lock().await;
        s.refresh().await;
        if !action.allowed(s.phase()) {
            return Err(RpcError::revision_conflict());
        }
        match action {
            Action::Status => {
                #[cfg(target_os = "linux")]
                if s.status == Status::Idle
                    && alcomd_updater::product_update::desktop_update_failed()
                        .map_err(|_| fail())?
                {
                    return Ok(Status::InstallFailed);
                }
                if s.status == Status::InstallerOpen && s.task.is_none() {
                    let worker = s.worker.take().ok_or_else(fail)?;
                    s.install_command(worker, Request::PollInstaller);
                }
            }
            Action::Check => {
                s.offer = None;
                s.staged = None;
                s.start(Status::Checking, 90, async move {
                    prepare_desktop_update_storage()?;
                    let updater = InstalledProductUpdater::new(format, env!("CARGO_PKG_VERSION"))?;
                    let offer = product_download::check_update(
                        &product_update_origin()?,
                        &updater.request(DownloadPreference::OfficialOnly),
                    )
                    .await?;
                    Ok(Outcome::Checked(offer.map(Box::new)))
                });
            }
            Action::Download(_) => {
                let config = apps
                    .official_gui
                    .get_settings(access)
                    .await
                    .map_err(|_| RpcError::store_unavailable())?;
                let source = match config.settings.update_source {
                    ConfigUpdateSource::OfficialOnly => DownloadPreference::OfficialOnly,
                    ConfigUpdateSource::PreferOfficial => DownloadPreference::PreferOfficial,
                    ConfigUpdateSource::PreferMirror => DownloadPreference::PreferMirror,
                };
                let offer = s.offer.take().ok_or_else(fail)?;
                s.start(Status::Downloading, 1500, async move {
                    let updater = InstalledProductUpdater::new(format, env!("CARGO_PKG_VERSION"))?;
                    let pending = product_download::download_selected_update(
                        &updater.request(source),
                        &prepare_desktop_update_storage()?,
                        *offer,
                    )
                    .await?;
                    Ok(Outcome::Pending(Box::new(pending)))
                });
            }
            Action::Install { version, .. } => {
                let (expected, catalog_sha256, staged_format) =
                    s.staged.as_ref().ok_or_else(fail)?;
                if expected != &version || *staged_format != format {
                    return Err(RpcError::revision_conflict());
                }
                let command = Request::Install {
                    format,
                    version,
                    catalog_sha256: *catalog_sha256,
                };
                let worker = Worker::spawn(&path).map_err(|_| fail())?;
                s.install_command(worker, command);
            }
            Action::Cancel => {
                if let Some(job) = s.task.take() {
                    let _ = job.cancel.send(());
                    let _ = job.handle.await;
                }
                *s = Session::new(Status::Idle);
            }
        }
        Ok(match (&s.status, format) {
            (Status::Idle, UpdateFormat::Msi) => Status::WindowsInstaller,
            (Status::Idle, UpdateFormat::Deb) => Status::DebianPackage,
            _ => s.status.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    // Exercise real child pipes with no installed product, network or installer.
    #[test]
    fn update_pipe_fixture() {
        let Ok(expected_format) = std::env::var("ALCOMD_TEST_UPDATE_PIPE") else {
            return;
        };
        use std::io::{BufRead, Write};
        println!("PIPE_READY");
        std::io::stdout().flush().expect("fixture ready");
        for line in std::io::stdin().lock().lines() {
            let request: Request = serde_json::from_str(&line.expect("line")).expect("request");
            let reply = match request {
                Request::Install {
                    format,
                    version,
                    catalog_sha256,
                } => {
                    assert_eq!(
                        serde_json::to_value(format).expect("format"),
                        expected_format
                    );
                    assert_eq!(version, "4.1.0");
                    assert_eq!(catalog_sha256, [8; 32]);
                    if format == UpdateFormat::Deb {
                        Reply::Restarting
                    } else {
                        Reply::InstallerOpen
                    }
                }
                Request::PollInstaller => Reply::Ready("4.1.0".into()),
            };
            println!("{}", serde_json::to_string(&reply).expect("reply"));
            std::io::stdout().flush().expect("flush");
        }
    }

    async fn fixture(expected_format: &str) -> Worker {
        let mut child = Command::new(std::env::current_exe().expect("test runner"))
            .args([
                "--exact",
                "product_update_rpc::tests::update_pipe_fixture",
                "--nocapture",
            ])
            .env("ALCOMD_TEST_UPDATE_PIPE", expected_format)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("child");
        let mut output = BufReader::new(child.stdout.take().expect("output"));
        loop {
            let mut line = String::new();
            assert_ne!(
                output.read_line(&mut line).await.expect("fixture header"),
                0
            );
            if line.trim_end().ends_with("PIPE_READY") {
                break;
            }
        }
        Worker { child, output }
    }

    async fn settle(updates: &Updates) -> Option<bool> {
        timeout(Duration::from_secs(10), async {
            loop {
                let policy = updates.idle_policy().await;
                if updates.session.lock().await.task.is_none() {
                    return policy;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("update deadline")
    }

    #[tokio::test]
    async fn disconnected_check_download_and_installer_retry() {
        exercise_installer(UpdateFormat::Inno, "inno", "windows_x86_64_setup.exe").await;
    }

    #[tokio::test]
    async fn msi_check_download_and_installer_retry_preserve_the_format() {
        exercise_installer(UpdateFormat::Msi, "msi", "windows_x86_64.msi").await;
    }

    #[tokio::test]
    async fn deb_check_download_and_restart_release_core() {
        exercise_installer(UpdateFormat::Deb, "deb", "linux_amd64.deb").await;
    }

    async fn exercise_installer(
        expected: UpdateFormat,
        identity: &'static str,
        filename: &'static str,
    ) {
        let updates = Updates::new(&alcomd_platform::DataConfig::default());
        let check = async move {
            let catalog = json!({
                "releases": {"stable": {
                    "version":"4.1.0",
                    "publishedAt":"2026-12-11T00:00:00Z",
                    "assets":[{
                        "platform": if expected == UpdateFormat::Deb { "linux" } else { "windows" }, "arch":"x86_64", "format":identity,
                        "officialUrl":format!("https://github.com/ALCOMD/ALCOMD/releases/download/v4.1.0/ALCOMD_4.1.0_{filename}"),
                        "signature":"00".repeat(64)
                    }]
                }}
            });
            let updater = InstalledProductUpdater::new(expected, "4.0.0")?;
            let offer = product_download::available_update(
                serde_json::to_vec(&catalog)?,
                &updater.request(DownloadPreference::OfficialOnly),
            )?;
            Ok(Outcome::Checked(offer.map(Box::new)))
        };
        updates
            .session
            .lock()
            .await
            .start(Status::Checking, 90, check);
        assert_eq!(settle(&updates).await, Some(true));
        let mut s = updates.session.lock().await;
        assert!(Action::Download("4.1.0".into()).allowed(s.phase()));
        let offer = s.offer.take().expect("offer");
        s.start(Status::Downloading, 1500, async move {
            Ok(Outcome::Downloaded(
                offer.offer().version().to_string(),
                [8; 32],
                offer.offer().format(),
            ))
        });
        drop(s);
        assert_eq!(settle(&updates).await, Some(true));
        let mut s = updates.session.lock().await;
        let version = String::from("4.1.0");
        assert!(matches!(s.phase(), Phase::Ready(actual) if actual == version));
        let (confirmed, catalog_sha256, format) = s.staged.clone().expect("download");
        assert_eq!(format, expected);
        assert_eq!(
            s.status,
            Status::Ready {
                version: version.clone(),
                installer: expected != UpdateFormat::Deb
            }
        );
        assert_eq!(confirmed, version);
        s.install_command(
            fixture(identity).await,
            Request::Install {
                format,
                version: confirmed,
                catalog_sha256,
            },
        );
        drop(s);
        if expected == UpdateFormat::Deb {
            assert_eq!(settle(&updates).await, Some(false));
            assert_eq!(updates.session.lock().await.status, Status::Restarting);
            return;
        }
        assert_eq!(settle(&updates).await, None);
        let mut s = updates.session.lock().await;
        assert_eq!(s.status, Status::InstallerOpen);
        let worker = s.worker.take().expect("installer");
        s.install_command(worker, Request::PollInstaller);
        drop(s);
        assert_eq!(settle(&updates).await, Some(true));
        let mut s = updates.session.lock().await;
        assert!(matches!(s.phase(), Phase::Ready(actual) if actual == version));
        assert!(s.worker.is_none());
        let (version, catalog_sha256, format) = s.staged.clone().expect("retained package");
        assert_eq!(format, expected);
        s.install_command(
            fixture(identity).await,
            Request::Install {
                format,
                version,
                catalog_sha256,
            },
        );
        drop(s);
        assert_eq!(settle(&updates).await, None);
        let mut s = updates.session.lock().await;
        assert_eq!(s.status, Status::InstallerOpen);
        let worker = s.worker.take().expect("second installer");
        s.install_command(worker, Request::PollInstaller);
        drop(s);
        assert_eq!(settle(&updates).await, Some(true));
        let mut s = updates.session.lock().await;
        assert!(matches!(s.phase(), Phase::Ready("4.1.0")));
        s.expires = Instant::now();
        s.refresh().await;
        assert!(s.worker.is_none());
        assert!(s.staged.is_none());
        assert_eq!(s.status, Status::Idle);
    }

    #[tokio::test]
    async fn cancel_interrupts_blocked_download() {
        let mut s = Session::new(Status::Available {
            version: "4.1.0".into(),
            bytes: None,
        });
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("listen");
        let address = listener.local_addr().expect("local address");
        s.start(Status::Downloading, 1500, async move {
            let mut stream = tokio::net::TcpStream::connect(address).await?;
            stream.read_u8().await?;
            anyhow::bail!("peer unexpectedly replied")
        });
        let (mut peer, _) = timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("connect deadline")
            .expect("connect");
        let job = s.task.take().expect("job");
        job.cancel.send(()).expect("signal");
        assert!(
            matches!(timeout(Duration::from_secs(6),job.handle).await,Ok(Ok(Err(e))) if e.kind()==io::ErrorKind::Interrupted)
        );
        assert_eq!(
            timeout(Duration::from_secs(3), peer.read(&mut [0]))
                .await
                .expect("disconnect deadline")
                .expect("read"),
            0
        );
    }

    #[test]
    fn reject_unconfirmed_and_untrusted_installation_inputs() {
        let install = rpc::METHOD_PRODUCT_UPDATE_INSTALL;
        assert!(action(install, json!({"version":"4.1.0","confirm":true})).is_some());
        for p in [
            json!({}),
            json!({"version":"4.1.0","confirm":false}),
            json!({"version":"4.1.0","confirm":true,"path":"fake"}),
            json!({"version":"../bad","confirm":true}),
        ] {
            assert!(action(install, p).is_none());
        }
        assert!(action(rpc::METHOD_PRODUCT_UPDATE_CHECK, json!({"url":"elsewhere"})).is_none());
    }
}
