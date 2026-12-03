#[cfg(any(windows, target_os = "linux"))]
use std::path::PathBuf;

#[cfg(any(windows, target_os = "linux"))]
use alcomd_updater::Channel;
#[cfg(any(windows, target_os = "linux"))]
use clap::Args;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(version, about = "ALCOMD product runtime coordinator")]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[cfg(windows)]
    /// Initialize the current user's Core and publish its installed runtime registration.
    RegisterInstalledCore(InstallCoreArguments),
    #[cfg(windows)]
    /// Remove the current user's registration when it belongs to this installed runtime.
    UnregisterInstalledCore(InstallCoreArguments),
    #[cfg(windows)]
    #[command(hide = true)]
    WindowsInstallRoot {
        #[arg(long, value_enum)]
        action: WindowsInstallRootAction,
        #[arg(long)]
        root: PathBuf,
        #[arg(long)]
        machine: bool,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    CheckInstallConflicts {
        #[arg(long)]
        channel: alcomd_platform::WindowsInstallChannel,
        #[arg(long)]
        machine: bool,
        #[arg(long)]
        interactive: bool,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    VerifyInstalledUninstall {
        #[arg(long)]
        source_sha: String,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    CoordinateWindowsScopeSource {
        #[arg(long, value_enum)]
        action: alcomd_bootstrap::ScopeSourceAction,
        #[arg(long, value_enum)]
        destination: alcomd_bootstrap::WindowsInstallScope,
        #[arg(long)]
        requester_sid: String,
        #[arg(long)]
        source_version: String,
        #[arg(long)]
        destination_version: String,
        #[arg(long)]
        staged_runtime: PathBuf,
        #[arg(long)]
        approved_plan: Option<String>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    WindowsScopePlanFingerprint(alcomd_bootstrap::WindowsScopePlanArguments),
    #[cfg(windows)]
    #[command(hide = true)]
    CoordinateWindowsScopeDestination {
        #[arg(long, value_enum)]
        action: alcomd_bootstrap::ScopeDestinationAction,
        #[command(flatten)]
        plan: alcomd_bootstrap::WindowsScopePlanArguments,
        #[arg(long)]
        source_root: Option<PathBuf>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    WindowsScopeAccountSid {
        #[arg(long)]
        expected: Option<String>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    RequestWindowsMachineScopeSource {
        #[arg(long, value_enum)]
        action: alcomd_bootstrap::ScopeSourceAction,
        #[arg(long)]
        source_version: String,
        #[arg(long)]
        destination_version: String,
        #[arg(long)]
        staged_runtime: PathBuf,
        #[arg(long)]
        approved_plan: String,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    CompleteWindowsScopeAccount {
        #[arg(long)]
        requester_sid: String,
        #[arg(long)]
        source_sha: String,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    RemoveRetiredWindowsScope {
        #[arg(long, value_enum)]
        source: alcomd_bootstrap::WindowsInstallScope,
        #[arg(long)]
        requester_sid: String,
        #[arg(long)]
        uninstaller: PathBuf,
        #[arg(long)]
        approved_plan: String,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    VerifyRetiredWindowsScopeUninstall {
        #[arg(long)]
        source_sha: String,
        #[arg(long)]
        approved_plan: String,
        #[arg(long)]
        machine: bool,
    },
    #[cfg(windows)]
    /// Prepare a verified update for a current-user Windows installation.
    StageInstalledUpdate(UpdateArguments),
    #[cfg(windows)]
    /// Install a verified update in the original Windows installation scope.
    ApplyInstalledUpdate {
        #[command(flatten)]
        update: UpdateArguments,
        #[arg(long, hide = true)]
        desktop: bool,
    },
    #[cfg(windows)]
    /// Recover an interrupted installed Windows update.
    ResumeInstalledUpdate {
        #[arg(long, hide = true)]
        desktop: bool,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    ApplyMachineUpdateWorker {
        #[arg(long)]
        transfer: String,
        #[arg(long)]
        requester_pid: u32,
        #[arg(long, value_enum)]
        channel: Channel,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    ResumeMachineUpdateWorker,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[command(hide = true)]
    StartInstalledCore,
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    StartPortable {
        #[arg(last = true)]
        arguments: Vec<std::ffi::OsString>,
    },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    PortableCli {
        #[arg(value_enum)]
        action: alcomd_bootstrap::PortableCliAction,
    },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    ApplyPortableUpdate {
        #[command(flatten)]
        update: UpdateArguments,
        #[arg(long)]
        desktop: bool,
    },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    ResumePortableUpdate {
        #[arg(long)]
        desktop: bool,
    },
}

#[cfg(windows)]
#[derive(Clone, Debug, clap::ValueEnum)]
enum WindowsInstallRootAction {
    Check,
    Reserve,
    Release,
}

#[cfg(windows)]
#[derive(Debug, Args)]
struct InstallCoreArguments {
    #[arg(long)]
    source_sha: String,
    #[arg(long, hide = true)]
    data_dir: Option<PathBuf>,
}

#[cfg(any(windows, target_os = "linux"))]
#[derive(Debug, Args)]
struct UpdateArguments {
    #[arg(long)]
    envelope: PathBuf,
    #[arg(long)]
    asset: PathBuf,
    #[arg(long)]
    replay_directory: PathBuf,
    #[arg(long, value_enum)]
    channel: Channel,
}

#[cfg(any(windows, target_os = "linux"))]
impl UpdateArguments {
    fn absolute_paths(&self) -> std::io::Result<[PathBuf; 3]> {
        Ok([
            std::path::absolute(&self.envelope)?,
            std::path::absolute(&self.asset)?,
            std::path::absolute(&self.replay_directory)?,
        ])
    }
}

fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    let managed = alcomd_platform::windows_managed_installation(&std::env::current_exe()?)?;
    #[cfg(target_os = "linux")]
    alcomd_bootstrap::start_portable_cli_if_selected()?;
    let command = Arguments::parse().command;
    #[cfg(windows)]
    anyhow::ensure!(
        managed.is_none() || matches!(command, Command::StartInstalledCore),
        "managed Windows installations support only the installed Core launcher"
    );
    match command {
        #[cfg(windows)]
        Command::RegisterInstalledCore(arguments) => alcomd_bootstrap::register_installed_core(
            arguments.source_sha,
            arguments.data_dir.as_deref(),
        ),
        #[cfg(windows)]
        Command::UnregisterInstalledCore(arguments) => alcomd_bootstrap::unregister_installed_core(
            arguments.source_sha,
            arguments.data_dir.as_deref(),
        ),
        #[cfg(windows)]
        Command::WindowsInstallRoot {
            action,
            root,
            machine,
        } => {
            use alcomd_platform::{
                release_windows_installation_root, reserve_windows_installation_root,
                validate_windows_installation_root,
            };
            match action {
                WindowsInstallRootAction::Check => {
                    validate_windows_installation_root(machine, &root)?
                }
                WindowsInstallRootAction::Reserve => {
                    reserve_windows_installation_root(machine, &root)?
                }
                WindowsInstallRootAction::Release => {
                    release_windows_installation_root(machine, &root)?
                }
            }
            Ok(())
        }
        #[cfg(windows)]
        Command::CheckInstallConflicts {
            channel,
            machine,
            interactive,
        } => {
            let result = alcomd_platform::windows_require_clear_installation(
                channel,
                Some(machine),
                interactive,
            );
            if let Err(error) = result {
                eprintln!("{error}");
                let exit = if error.kind() == std::io::ErrorKind::AlreadyExists {
                    3
                } else {
                    2
                };
                std::process::exit(exit);
            }
            Ok(())
        }
        #[cfg(windows)]
        Command::VerifyInstalledUninstall { source_sha } => {
            alcomd_bootstrap::verify_installed_machine_uninstall(source_sha)
        }
        #[cfg(windows)]
        Command::CoordinateWindowsScopeSource {
            action,
            destination,
            requester_sid,
            source_version,
            destination_version,
            staged_runtime,
            approved_plan,
        } => {
            let result = alcomd_bootstrap::coordinate_windows_scope_source(
                action,
                destination,
                &requester_sid,
                &source_version,
                &destination_version,
                &std::path::absolute(staged_runtime)?,
                approved_plan.as_deref(),
            )?;
            println!("{result}");
            Ok(())
        }
        #[cfg(windows)]
        Command::WindowsScopePlanFingerprint(plan) => {
            let digest = alcomd_bootstrap::windows_scope_plan_fingerprint(plan)?;
            println!("{digest}");
            Ok(())
        }
        #[cfg(windows)]
        Command::CoordinateWindowsScopeDestination {
            action,
            plan,
            source_root,
        } => alcomd_bootstrap::coordinate_windows_scope_destination(
            action,
            plan,
            source_root.as_deref(),
        ),
        #[cfg(windows)]
        Command::WindowsScopeAccountSid { expected } => {
            let sid = alcomd_platform::windows_current_account_sid()?;
            anyhow::ensure!(
                !alcomd_platform::windows_process_is_elevated()?
                    && expected.as_ref().is_none_or(|expected| expected == &sid),
                "Windows scope conversion requires the original non-elevated account"
            );
            println!("{sid}");
            Ok(())
        }
        #[cfg(windows)]
        Command::RequestWindowsMachineScopeSource {
            action,
            source_version,
            destination_version,
            staged_runtime,
            approved_plan,
        } => alcomd_bootstrap::request_windows_machine_scope_source(
            action,
            &source_version,
            &destination_version,
            &std::path::absolute(staged_runtime)?,
            &approved_plan,
        ),
        #[cfg(windows)]
        Command::CompleteWindowsScopeAccount {
            requester_sid,
            source_sha,
        } => alcomd_bootstrap::complete_windows_scope_account(&requester_sid, source_sha),
        #[cfg(windows)]
        Command::RemoveRetiredWindowsScope {
            source,
            requester_sid,
            uninstaller,
            approved_plan,
        } => alcomd_bootstrap::remove_retired_windows_scope(
            source,
            &requester_sid,
            &std::path::absolute(uninstaller)?,
            &approved_plan,
        ),
        #[cfg(windows)]
        Command::VerifyRetiredWindowsScopeUninstall {
            source_sha,
            approved_plan,
            machine,
        } => alcomd_bootstrap::verify_retired_windows_scope_uninstall(
            source_sha,
            &approved_plan,
            machine,
        ),
        #[cfg(windows)]
        Command::ApplyMachineUpdateWorker {
            transfer,
            requester_pid,
            channel,
        } => {
            let outcome =
                alcomd_bootstrap::apply_machine_update_worker(&transfer, requester_pid, channel);
            if let Err(error) = &outcome
                && error.chain().any(|cause| {
                    cause
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::StorageFull)
                })
            {
                eprintln!("Error: {error:#}");
                std::process::exit(
                    alcomd_platform::WindowsElevatedProcess::MACHINE_UPDATE_DISK_FULL_EXIT_CODE,
                );
            }
            outcome
        }
        #[cfg(windows)]
        Command::ResumeMachineUpdateWorker => alcomd_bootstrap::resume_machine_update_worker(),
        #[cfg(windows)]
        Command::StageInstalledUpdate(arguments) => {
            let [envelope, asset, replay_directory] = arguments.absolute_paths()?;
            let staged = alcomd_bootstrap::stage_installed_update(
                &envelope,
                &asset,
                &replay_directory,
                arguments.channel,
            )?;
            println!("Verified update staged at {}", staged.display());
            Ok(())
        }
        #[cfg(windows)]
        Command::ApplyInstalledUpdate { update, desktop } => {
            let [envelope, asset, replay_directory] = update.absolute_paths()?;
            let apply = || {
                alcomd_bootstrap::apply_installed_update(
                    &envelope,
                    &asset,
                    &replay_directory,
                    update.channel,
                )
            };
            if desktop {
                alcomd_bootstrap::with_windows_desktop_restart(apply)?;
            } else {
                apply()?;
            }
            println!("Windows product update applied");
            Ok(())
        }
        #[cfg(windows)]
        Command::ResumeInstalledUpdate { desktop } => {
            if desktop {
                alcomd_bootstrap::with_windows_desktop_restart(
                    alcomd_bootstrap::resume_installed_update,
                )?;
            } else {
                alcomd_bootstrap::resume_installed_update()?;
            }
            println!("Windows product update resumed");
            Ok(())
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        Command::StartInstalledCore => alcomd_bootstrap::start_installed_core(),
        #[cfg(target_os = "linux")]
        Command::StartPortable { arguments } => alcomd_bootstrap::start_portable(&arguments),
        #[cfg(target_os = "linux")]
        Command::PortableCli { action } => {
            println!(
                "{}",
                serde_json::to_string(&alcomd_bootstrap::portable_cli(action)?)?
            );
            Ok(())
        }
        #[cfg(target_os = "linux")]
        Command::ApplyPortableUpdate { update, desktop } => {
            let [envelope, asset, replay_directory] = update.absolute_paths()?;
            alcomd_bootstrap::apply_portable_update(
                &envelope,
                &asset,
                &replay_directory,
                update.channel,
                desktop,
            )
        }
        #[cfg(target_os = "linux")]
        Command::ResumePortableUpdate { desktop } => {
            alcomd_bootstrap::resume_portable_update(desktop)
        }
    }
}
