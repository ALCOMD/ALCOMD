use std::path::PathBuf;

use alcomd_updater::{
    Channel, decode_hex,
    distribution::Target,
    product_update::{
        AcceptedUpdate, MAX_UPDATE_RESPONSE_BYTES, UpdateFormat, UpdateRequest, UpdateStream,
        download_update, product_update_origin, verify_and_record_update, verify_update,
    },
    read_limited,
};
#[cfg(any(windows, target_os = "linux"))]
use clap::Args;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(version, about = "ALCOMD product updates and installation maintenance")]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Verify a signed v4 update response and its local asset without contacting a server.
    VerifyProductUpdate {
        #[arg(long)]
        envelope: PathBuf,
        #[arg(long)]
        asset: PathBuf,
        #[arg(long, value_enum)]
        channel: Channel,
        #[arg(long, value_enum)]
        target: Target,
        #[arg(long, value_enum)]
        format: UpdateFormat,
        #[arg(long)]
        installed_version: semver::Version,
        #[arg(long, required = true)]
        allow_host: Vec<String>,
        #[arg(long, requires = "previous_manifest_sha256")]
        previous_serial: Option<u64>,
        #[arg(long, requires = "previous_serial")]
        previous_manifest_sha256: Option<String>,
        #[arg(long, conflicts_with_all = ["previous_serial", "previous_manifest_sha256"])]
        replay_directory: Option<PathBuf>,
    },
    /// Download a verified v4 update into a trusted existing directory.
    DownloadProductUpdate {
        #[arg(long, value_enum)]
        channel: Channel,
        #[arg(long, value_enum)]
        target: Target,
        #[arg(long, value_enum)]
        format: UpdateFormat,
        #[arg(long)]
        installed_version: semver::Version,
        #[arg(long)]
        download_directory: PathBuf,
        #[arg(long)]
        replay_directory: PathBuf,
    },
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
        #[arg(long, requires = "interactive")]
        language: Option<alcomd_platform::WindowsInstallUiLanguage>,
        #[arg(long)]
        inno_manifest: Option<String>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    CheckMsiInstallation {
        #[arg(long)]
        version: String,
        #[arg(long)]
        product_code: String,
        #[arg(long)]
        root: PathBuf,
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
        action: alcomd_updater::ScopeSourceAction,
        #[arg(long, value_enum)]
        destination: alcomd_updater::WindowsInstallScope,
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
    WindowsScopePlanFingerprint(alcomd_updater::WindowsScopePlanArguments),
    #[cfg(windows)]
    #[command(hide = true)]
    CoordinateWindowsScopeDestination {
        #[arg(long, value_enum)]
        action: alcomd_updater::ScopeDestinationAction,
        #[command(flatten)]
        plan: alcomd_updater::WindowsScopePlanArguments,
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
        action: alcomd_updater::ScopeSourceAction,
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
        source: alcomd_updater::WindowsInstallScope,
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
    PrepareOfflineWindowsUpdate(OfflineWindowsUpdateArguments),
    #[cfg(windows)]
    #[command(hide = true)]
    FinishOfflineWindowsUpdate(OfflineWindowsUpdateArguments),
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
        action: alcomd_updater::PortableCliAction,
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
#[derive(Debug, Args)]
struct OfflineWindowsUpdateArguments {
    #[arg(long)]
    root: PathBuf,
    #[arg(long)]
    staged_runtime: PathBuf,
    #[arg(long)]
    machine: bool,
}

#[cfg(windows)]
#[derive(Clone, Debug, clap::ValueEnum)]
enum WindowsInstallRootAction {
    Check,
    InspectContents,
    CheckPrograms,
    ClosePrograms,
    CloseProgramsExceptCore,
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

#[cfg(windows)]
fn report_inno_uninstall_result(result: anyhow::Result<()>) -> anyhow::Result<()> {
    if let Err(error) = &result
        && error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::ResourceBusy)
    {
        eprintln!("{error}");
        std::process::exit(6);
    }
    result
}

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    alcomd_updater::start_portable_cli_if_selected()?;
    let Arguments { command } = Arguments::parse();
    #[cfg(windows)]
    anyhow::ensure!(
        matches!(
            command,
            Command::VerifyProductUpdate { .. } | Command::DownloadProductUpdate { .. }
        ) || alcomd_platform::windows_managed_installation(&std::env::current_exe()?)?.is_none(),
        "the installed Windows package manager owns installation maintenance"
    );
    match command {
        Command::VerifyProductUpdate {
            envelope,
            asset,
            channel,
            target,
            format,
            installed_version,
            allow_host,
            previous_serial,
            previous_manifest_sha256,
            replay_directory,
        } => {
            let stream = UpdateStream {
                channel,
                target,
                format,
            };
            let previous =
                if let Some((serial, digest)) = previous_serial.zip(previous_manifest_sha256) {
                    Some(AcceptedUpdate {
                        stream,
                        serial,
                        manifest_sha256: decode_hex(&digest)?,
                    })
                } else {
                    None
                };
            let hosts: Vec<&str> = allow_host.iter().map(String::as_str).collect();
            let envelope = read_limited(
                &std::path::absolute(envelope)?,
                MAX_UPDATE_RESPONSE_BYTES as u64,
            )?;
            let request = UpdateRequest {
                stream,
                installed_version: &installed_version,
                allowed_asset_hosts: &hosts,
                now: chrono::Utc::now(),
                previous,
            };
            let asset = std::path::absolute(asset)?;
            let verified = if let Some(directory) = replay_directory {
                verify_and_record_update(
                    &std::path::absolute(directory)?,
                    &envelope,
                    &request,
                    &asset,
                )?
            } else {
                let verified = verify_update(&envelope, &request)?;
                verified.asset().verify_file(&asset)?;
                verified
            };
            println!(
                "Verified product update {} (serial {})",
                verified.version(),
                verified.acceptance().serial
            );
            Ok(())
        }
        Command::DownloadProductUpdate {
            channel,
            target,
            format,
            installed_version,
            download_directory,
            replay_directory,
        } => {
            let origin = product_update_origin()?;
            let origin_host = origin.host_str().ok_or_else(|| {
                anyhow::anyhow!("embedded product update origin does not have a host")
            })?;
            let request = UpdateRequest {
                stream: UpdateStream {
                    channel,
                    target,
                    format,
                },
                installed_version: &installed_version,
                allowed_asset_hosts: &[origin_host],
                now: chrono::Utc::now(),
                previous: None,
            };
            let download_directory = std::path::absolute(download_directory)?;
            let replay_directory = std::path::absolute(replay_directory)?;
            let network = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let staged = network.block_on(download_update(
                &origin,
                &request,
                &download_directory,
                &replay_directory,
            ))?;
            if let Some(staged) = staged {
                println!(
                    "Staged product update {} (serial {})",
                    staged.verified.version(),
                    staged.verified.acceptance().serial
                );
                println!("Asset {}", staged.path.display());
                println!("Signed response {}", staged.envelope_path.display());
            } else {
                println!("No product update available");
            }
            Ok(())
        }
        #[cfg(windows)]
        Command::RegisterInstalledCore(arguments) => alcomd_updater::register_installed_core(
            arguments.source_sha,
            arguments.data_dir.as_deref(),
        ),
        #[cfg(windows)]
        Command::UnregisterInstalledCore(arguments) => {
            report_inno_uninstall_result(alcomd_updater::unregister_installed_core(
                arguments.source_sha,
                arguments.data_dir.as_deref(),
            ))
        }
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
                WindowsInstallRootAction::InspectContents => {
                    if alcomd_platform::windows_installation_directory_has_files(&root)? {
                        std::process::exit(6);
                    }
                }
                WindowsInstallRootAction::CheckPrograms
                | WindowsInstallRootAction::ClosePrograms
                | WindowsInstallRootAction::CloseProgramsExceptCore => {
                    if alcomd_updater::windows_install_programs(
                        &root,
                        !matches!(action, WindowsInstallRootAction::CheckPrograms),
                        !matches!(action, WindowsInstallRootAction::CloseProgramsExceptCore),
                    )? {
                        std::process::exit(6);
                    }
                }
                WindowsInstallRootAction::Reserve => {
                    if let Err(error) = reserve_windows_installation_root(machine, &root) {
                        if error.kind() == std::io::ErrorKind::PermissionDenied {
                            eprintln!(
                                "cannot reserve installation directory {}: {error}",
                                root.display()
                            );
                            std::process::exit(5);
                        }
                        return Err(error.into());
                    }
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
            language,
            inno_manifest,
        } => {
            let result = if let Some(manifest) = inno_manifest {
                anyhow::ensure!(
                    channel == alcomd_platform::WindowsInstallChannel::Inno,
                    "Inno manifest requires the Inno channel"
                );
                alcomd_updater::preflight_inno_installation(
                    machine,
                    &manifest,
                    interactive.then(|| language.unwrap_or_default()),
                )
            } else if interactive {
                alcomd_platform::windows_require_clear_installation_for_ui(
                    channel,
                    Some(machine),
                    language.unwrap_or_default(),
                )
            } else {
                alcomd_platform::windows_require_clear_installation(channel, Some(machine), false)
            };
            if let Err(error) = result {
                eprintln!("{error}");
                let exit = match error.kind() {
                    std::io::ErrorKind::AlreadyExists => 3,
                    std::io::ErrorKind::Unsupported => 4,
                    _ => 2,
                };
                std::process::exit(exit);
            }
            Ok(())
        }
        #[cfg(windows)]
        Command::CheckMsiInstallation {
            version,
            product_code,
            root,
            machine,
            interactive,
        } => Ok(alcomd_platform::windows_require_msi_maintenance(
            machine,
            &version,
            &product_code,
            &root,
            interactive,
        )?),
        #[cfg(windows)]
        Command::VerifyInstalledUninstall { source_sha } => report_inno_uninstall_result(
            alcomd_updater::verify_installed_machine_uninstall(source_sha),
        ),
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
            let result = alcomd_updater::coordinate_windows_scope_source(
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
            let digest = alcomd_updater::windows_scope_plan_fingerprint(plan)?;
            println!("{digest}");
            Ok(())
        }
        #[cfg(windows)]
        Command::CoordinateWindowsScopeDestination {
            action,
            plan,
            source_root,
        } => alcomd_updater::coordinate_windows_scope_destination(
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
        } => alcomd_updater::request_windows_machine_scope_source(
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
        } => alcomd_updater::complete_windows_scope_account(&requester_sid, source_sha),
        #[cfg(windows)]
        Command::RemoveRetiredWindowsScope {
            source,
            requester_sid,
            uninstaller,
            approved_plan,
        } => alcomd_updater::remove_retired_windows_scope(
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
        } => report_inno_uninstall_result(alcomd_updater::verify_retired_windows_scope_uninstall(
            source_sha,
            &approved_plan,
            machine,
        )),
        #[cfg(windows)]
        Command::ApplyMachineUpdateWorker {
            transfer,
            requester_pid,
            channel,
        } => {
            let outcome =
                alcomd_updater::apply_machine_update_worker(&transfer, requester_pid, channel);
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
        Command::ResumeMachineUpdateWorker => alcomd_updater::resume_machine_update_worker(),
        #[cfg(windows)]
        Command::StageInstalledUpdate(arguments) => {
            let [envelope, asset, replay_directory] = arguments.absolute_paths()?;
            let staged = alcomd_updater::stage_installed_update(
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
                alcomd_updater::apply_installed_update(
                    &envelope,
                    &asset,
                    &replay_directory,
                    update.channel,
                )
            };
            if desktop {
                alcomd_updater::with_windows_desktop_restart(apply)?;
            } else {
                apply()?;
            }
            println!("Windows product update applied");
            Ok(())
        }
        #[cfg(windows)]
        Command::ResumeInstalledUpdate { desktop } => {
            if desktop {
                alcomd_updater::with_windows_desktop_restart(
                    alcomd_updater::resume_installed_update,
                )?;
            } else {
                alcomd_updater::resume_installed_update()?;
            }
            println!("Windows product update resumed");
            Ok(())
        }
        #[cfg(windows)]
        Command::PrepareOfflineWindowsUpdate(arguments) => {
            alcomd_updater::prepare_offline_windows_update(
                &arguments.root,
                &arguments.staged_runtime,
                arguments.machine,
            )
        }
        #[cfg(windows)]
        Command::FinishOfflineWindowsUpdate(arguments) => {
            alcomd_updater::finish_offline_windows_update(
                &arguments.root,
                &arguments.staged_runtime,
                arguments.machine,
            )
        }
        #[cfg(target_os = "linux")]
        Command::StartPortable { arguments } => alcomd_updater::start_portable(&arguments),
        #[cfg(target_os = "linux")]
        Command::PortableCli { action } => {
            println!(
                "{}",
                serde_json::to_string(&alcomd_updater::portable_cli(action)?)?
            );
            Ok(())
        }
        #[cfg(target_os = "linux")]
        Command::ApplyPortableUpdate { update, desktop } => {
            let [envelope, asset, replay_directory] = update.absolute_paths()?;
            alcomd_updater::apply_portable_update(
                &envelope,
                &asset,
                &replay_directory,
                update.channel,
                desktop,
            )
        }
        #[cfg(target_os = "linux")]
        Command::ResumePortableUpdate { desktop } => {
            alcomd_updater::resume_portable_update(desktop)
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn inno_offline_maintenance_uses_the_selected_scope_and_staging_directory() {
        let root = r"C:\Program Files\ALCOMD";
        let staged = r"C:\Temp\runtime\4.1.0";
        for operation in [
            "prepare-offline-windows-update",
            "finish-offline-windows-update",
        ] {
            let args = Arguments::try_parse_from([
                "alcomd-updater",
                operation,
                "--root",
                root,
                "--staged-runtime",
                staged,
                "--machine",
            ])
            .expect("installer maintenance arguments");
            let input = match args.command {
                Command::PrepareOfflineWindowsUpdate(input)
                | Command::FinishOfflineWindowsUpdate(input) => input,
                _ => panic!("unexpected installer maintenance command"),
            };
            assert_eq!(input.root, PathBuf::from(root));
            assert_eq!(input.staged_runtime, PathBuf::from(staged));
            assert!(input.machine);
        }
    }
}
