#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(target_os = "linux")]
use alcomd_platform::DataConfig;
use alcomd_updater::product_update::{
    AvailableUpdate, InstalledProductUpdater, StagedUpdate, UpdateFormat,
    prepare_desktop_update_storage,
};
#[cfg(target_os = "linux")]
use alcomd_updater::{
    Channel,
    product_update::{desktop_update_failed, desktop_update_storage_location},
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewWindow, async_runtime};

#[derive(Default)]
pub(crate) struct DesktopUpdates(Mutex<Session>);

#[derive(Default)]
struct Session {
    activity: Activity,
    generation: u64,
    task: Option<async_runtime::JoinHandle<()>>,
    #[cfg(windows)]
    installer: Option<std::process::Child>,
}

#[derive(Default)]
enum Activity {
    #[default]
    Idle,
    Checking,
    Current,
    Available(AvailableUpdate),
    Downloading,
    Ready(StagedUpdate),
    Failed,
    #[cfg(target_os = "linux")]
    Restarting,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UpdateAction {
    Status,
    Check,
    Download,
    Cancel,
    Install,
    OpenStore,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub(crate) enum UpdateStatus {
    Unsupported,
    Idle,
    Checking,
    Current,
    Available {
        version: String,
        bytes: u64,
    },
    Downloading,
    Ready {
        version: String,
        installer: bool,
    },
    Failed,
    #[cfg(target_os = "linux")]
    InstallFailed,
    #[cfg(target_os = "linux")]
    Restarting,
    #[cfg(windows)]
    InstallerOpen,
    #[cfg(windows)]
    MicrosoftStore,
}

impl Activity {
    fn status(&self) -> UpdateStatus {
        match self {
            Self::Idle => UpdateStatus::Idle,
            Self::Checking => UpdateStatus::Checking,
            Self::Current => UpdateStatus::Current,
            Self::Available(offer) => UpdateStatus::Available {
                version: offer.verified().version().to_string(),
                bytes: offer.verified().asset().bytes(),
            },
            Self::Downloading => UpdateStatus::Downloading,
            Self::Ready(staged) => UpdateStatus::Ready {
                version: staged.verified.version().to_string(),
                installer: staged.verified.acceptance().stream.format == UpdateFormat::Inno,
            },
            Self::Failed => UpdateStatus::Failed,
            #[cfg(target_os = "linux")]
            Self::Restarting => UpdateStatus::Restarting,
        }
    }
}

struct Installation {
    #[cfg(target_os = "linux")]
    updater: PathBuf,
    format: UpdateFormat,
    #[cfg(windows)]
    inno: alcomd_platform::WindowsInnoInstallation,
}

const UPDATE_UNAVAILABLE: &str = "product_update_unavailable";
const UPDATE_BUSY: &str = "product_update_busy";

#[tauri::command]
pub(crate) fn gui_product_update(
    app: AppHandle,
    window: WebviewWindow,
    updates: State<'_, DesktopUpdates>,
    action: UpdateAction,
) -> Result<UpdateStatus, &'static str> {
    if window.label() != "main" {
        return Err(UPDATE_UNAVAILABLE);
    }
    #[cfg(windows)]
    if alcomd_platform::windows_in_store_package().map_err(|_| UPDATE_UNAVAILABLE)? {
        if matches!(action, UpdateAction::OpenStore) {
            open::that("ms-windows-store://downloadsandupdates").map_err(|_| UPDATE_UNAVAILABLE)?;
        }
        return Ok(UpdateStatus::MicrosoftStore);
    }
    let Some(installation) = installed().map_err(|_| UPDATE_UNAVAILABLE)? else {
        return Ok(UpdateStatus::Unsupported);
    };
    let mut session = updates.0.lock().map_err(|_| UPDATE_UNAVAILABLE)?;
    #[cfg(target_os = "linux")]
    if matches!(session.activity, Activity::Restarting) {
        return Ok(UpdateStatus::Restarting);
    }
    #[cfg(windows)]
    if let Some(installer) = session.installer.as_mut() {
        if installer
            .try_wait()
            .map_err(|_| UPDATE_UNAVAILABLE)?
            .is_none()
        {
            return Ok(UpdateStatus::InstallerOpen);
        }
        session.installer = None;
    }

    match action {
        UpdateAction::Status => {}
        UpdateAction::OpenStore => return Err(UPDATE_UNAVAILABLE),
        UpdateAction::Cancel => {
            if let Some(task) = session.task.take() {
                session.generation = session.generation.wrapping_add(1);
                task.abort();
                session.activity = Activity::Idle;
            }
        }
        UpdateAction::Check => {
            let (updater, storage) = prepare(&installation)?;
            session.start(&app, Activity::Checking, async move {
                match updater.check(&storage).await {
                    Ok(Some(offer)) => Activity::Available(offer),
                    Ok(None) => Activity::Current,
                    Err(_) => Activity::Failed,
                }
            })?;
        }
        UpdateAction::Download => {
            let (updater, storage) = prepare(&installation)?;
            if !matches!(session.activity, Activity::Available(_)) {
                return Err(UPDATE_UNAVAILABLE);
            }
            let Activity::Available(offer) =
                std::mem::replace(&mut session.activity, Activity::Downloading)
            else {
                unreachable!("checked update activity");
            };
            session.start(&app, Activity::Downloading, async move {
                match updater.download(offer, &storage, &storage).await {
                    Ok(staged) => Activity::Ready(staged),
                    Err(_) => Activity::Failed,
                }
            })?;
        }
        UpdateAction::Install => {
            let Activity::Ready(staged) = &session.activity else {
                return Err(UPDATE_UNAVAILABLE);
            };
            #[cfg(windows)]
            {
                let (updater, storage) = prepare(&installation)?;
                session.installer = Some(
                    updater
                        .launch_windows_installer(
                            staged,
                            &storage,
                            &installation.inno.registered_root,
                            installation.inno.all_users,
                        )
                        .map_err(|error| {
                            eprintln!("Could not start the ALCOMD installer: {error:#}");
                            UPDATE_UNAVAILABLE
                        })?,
                );
                return Ok(UpdateStatus::InstallerOpen);
            }
            #[cfg(target_os = "linux")]
            {
                let storage = desktop_update_storage_location().map_err(|_| UPDATE_UNAVAILABLE)?;
                let channel = match staged.verified.acceptance().stream.channel {
                    Channel::Stable => "stable",
                    Channel::Beta => "beta",
                };
                start_updater(
                    &installation,
                    &[
                        "--alcomd-apply-update".into(),
                        "--desktop".into(),
                        "--channel".into(),
                        channel.into(),
                        "--envelope".into(),
                        staged.envelope_path.as_os_str().into(),
                        "--asset".into(),
                        staged.path.as_os_str().into(),
                        "--replay-directory".into(),
                        storage.into_os_string(),
                    ],
                )
                .map_err(|_| UPDATE_UNAVAILABLE)?;
                session.activity = Activity::Restarting;
                app.exit(0);
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                let _ = staged;
                return Err(UPDATE_UNAVAILABLE);
            }
        }
    }
    #[cfg(target_os = "linux")]
    if matches!(session.activity, Activity::Idle) && desktop_update_failed().unwrap_or(false) {
        return Ok(UpdateStatus::InstallFailed);
    }
    Ok(session.activity.status())
}

impl Session {
    fn start(
        &mut self,
        app: &AppHandle,
        initial: Activity,
        operation: impl Future<Output = Activity> + Send + 'static,
    ) -> Result<(), &'static str> {
        if self.task.is_some() {
            return Err(UPDATE_BUSY);
        }
        self.activity = initial;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let app = app.clone();
        self.task = Some(async_runtime::spawn(async move {
            let completed = operation.await;
            let updates = app.state::<DesktopUpdates>();
            if let Ok(mut session) = updates.0.lock()
                && session.generation == generation
            {
                session.activity = completed;
                session.task = None;
            }
        }));
        Ok(())
    }
}

fn prepare(
    installation: &Installation,
) -> Result<(InstalledProductUpdater, PathBuf), &'static str> {
    let updater = InstalledProductUpdater::new(installation.format, env!("CARGO_PKG_VERSION"))
        .map_err(|_| UPDATE_UNAVAILABLE)?;
    let storage = prepare_desktop_update_storage().map_err(|_| UPDATE_UNAVAILABLE)?;
    Ok((updater, storage))
}

#[cfg(windows)]
fn installed() -> io::Result<Option<Installation>> {
    alcomd_platform::windows_native_inno_installation(&std::env::current_exe()?).map(
        |installation| {
            installation.map(|inno| Installation {
                inno,
                format: UpdateFormat::Inno,
            })
        },
    )
}

#[cfg(target_os = "linux")]
fn installed() -> io::Result<Option<Installation>> {
    alcomd_platform::linux_portable_update_updater(
        &std::env::current_exe()?,
        &DataConfig::default(),
    )
    .map(|updater| {
        updater.map(|updater| Installation {
            updater,
            format: UpdateFormat::Appimage,
        })
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn installed() -> io::Result<Option<Installation>> {
    Ok(None)
}

#[cfg(target_os = "linux")]
fn start_updater(installation: &Installation, arguments: &[OsString]) -> io::Result<()> {
    let working_directory = installation
        .updater
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let arguments = arguments.iter().map(OsString::as_os_str);
    std::process::Command::new(&installation.updater)
        .args(arguments)
        .current_dir(working_directory)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
}
