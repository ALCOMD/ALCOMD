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
#[cfg(target_os = "linux")]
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
    #[command(hide = true)]
    WindowsInstallRoot {
        #[arg(long, value_enum)]
        action: WindowsInstallRootAction,
        #[arg(long)]
        root: PathBuf,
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
}

#[cfg(windows)]
#[derive(Clone, Debug, clap::ValueEnum)]
enum WindowsInstallRootAction {
    InspectContents,
    CheckPrograms,
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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
            #[cfg(windows)]
            alcomd_platform::ensure_windows_installation_available()?;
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
            #[cfg(windows)]
            alcomd_platform::ensure_windows_installation_available()?;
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
            let download =
                download_update(&origin, &request, &download_directory, &replay_directory);
            #[cfg(windows)]
            let staged = network.block_on(async {
                tokio::select! {
                    biased;
                    () = alcomd_platform::wait_for_windows_inno_shutdown() => {
                        anyhow::bail!("ALCOMD installation maintenance is in progress")
                    },
                    result = download => result,
                }
            })?;
            #[cfg(not(windows))]
            let staged = network.block_on(download)?;
            // Wait for any already-admitted atomic publish to finish before releasing the image.
            drop(network);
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
        Command::WindowsInstallRoot { action, root } => {
            match action {
                WindowsInstallRootAction::InspectContents => {
                    if alcomd_platform::windows_installation_directory_has_files(&root)? {
                        std::process::exit(6);
                    }
                }
                WindowsInstallRootAction::CheckPrograms => {
                    let running = alcomd_updater::windows_install_programs(&root)?;
                    if !running.is_empty() {
                        for process in running {
                            if let Some(executable) = process.executable.file_name() {
                                println!("{} (PID {})", executable.display(), process.process_id);
                            }
                        }
                        std::process::exit(6);
                    }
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
        } => {
            let result = if interactive {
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
    }
}
