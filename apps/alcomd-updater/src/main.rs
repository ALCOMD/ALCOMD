#[cfg(target_os = "linux")]
mod deb_update;
mod update_worker;
use std::path::PathBuf;

use alcomd_updater::{
    Channel,
    distribution::Target,
    product_update::{
        DownloadPreference, MAX_UPDATE_RESPONSE_BYTES, UpdateFormat, UpdateRequest, UpdateStream,
        select_update,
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
    #[command(hide = true)]
    ServeInstallation,
    #[cfg(windows)]
    #[command(hide = true)]
    VerifyMsiShortcut { link: PathBuf, gui: PathBuf },
    #[cfg(windows)]
    #[command(hide = true)]
    ClearUninstalledData {
        #[arg(long)]
        desktop: bool,
    },
    /// Verify a v4 release package against a local catalog without contacting a server.
    VerifyProductUpdate {
        #[arg(long)]
        catalog: PathBuf,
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
    FinishDeb { version: String, digest: String },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    InstallDeb { version: String },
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
    PrepareMsiUpdate,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Args)]
struct UpdateArguments {
    #[arg(long)]
    catalog: PathBuf,
    #[arg(long)]
    asset: PathBuf,
    #[arg(long, value_enum)]
    channel: Channel,
}

#[cfg(target_os = "linux")]
impl UpdateArguments {
    fn absolute_paths(&self) -> std::io::Result<[PathBuf; 2]> {
        Ok([
            std::path::absolute(&self.catalog)?,
            std::path::absolute(&self.asset)?,
        ])
    }
}

#[cfg(windows)]
fn prepare_msi_update(root: &std::path::Path) -> anyhow::Result<()> {
    use std::time::{Duration, Instant};
    let shutdown = alcomd_platform::WindowsMsiShutdown::request(root)?;
    let mut start = Instant::now();
    loop {
        let running = alcomd_updater::windows_install_programs(root)?;
        if running.is_empty() && shutdown.try_exclusive()? {
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(10) {
            let mut message = String::from(
                "Waiting for the installed application to close. Save any work and close its clients, including those in other user sessions.",
            );
            for process in running.iter().take(12) {
                if let Some(name) = process.executable.file_name() {
                    message.push_str(&format!(
                        "\n{} (PID {})",
                        name.to_string_lossy(),
                        process.process_id
                    ));
                }
            }
            message.push_str("\n\nKeep waiting for the update?");
            anyhow::ensure!(
                alcomd_platform::confirm_windows_installation(&message),
                "update cancelled"
            );
            start = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(windows)]
fn managed_command_allowed(
    command: &Command,
    channel: alcomd_platform::WindowsInstallChannel,
) -> bool {
    matches!(command, Command::VerifyProductUpdate { .. })
        || (channel == alcomd_platform::WindowsInstallChannel::Msi
            && matches!(command, Command::ServeInstallation))
}

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    alcomd_updater::start_portable_cli_if_selected()?;
    let Arguments { command } = Arguments::parse();
    #[cfg(windows)]
    if let Some((channel, _)) =
        alcomd_platform::windows_managed_installation(&std::env::current_exe()?)?
    {
        anyhow::ensure!(
            managed_command_allowed(&command, channel),
            "the installed Windows package manager owns installation maintenance"
        );
    }
    match command {
        Command::ServeInstallation => update_worker::serve(),
        #[cfg(windows)]
        Command::VerifyMsiShortcut { link, gui } => {
            Ok(alcomd_platform::windows_verify_msi_shortcut(&link, &gui)?)
        }
        #[cfg(windows)]
        Command::ClearUninstalledData { desktop } => {
            if desktop {
                alcomd_platform::clear_desktop_user_data()?;
            } else {
                alcomd_platform::local_cleanup::clear_current_user()?;
            }
            Ok(())
        }
        Command::VerifyProductUpdate {
            catalog,
            asset,
            channel,
            target,
            format,
            installed_version,
        } => {
            #[cfg(windows)]
            alcomd_platform::ensure_windows_installation_available()?;
            let bytes = read_limited(
                &std::path::absolute(catalog)?,
                MAX_UPDATE_RESPONSE_BYTES as u64,
            )?;
            let offer = select_update(
                &bytes,
                &UpdateRequest {
                    stream: UpdateStream {
                        channel,
                        target,
                        format,
                    },
                    installed_version: &installed_version,
                    preference: DownloadPreference::OfficialOnly,
                },
            )?
            .ok_or_else(|| anyhow::anyhow!("no applicable update in the release catalog"))?;
            offer.asset().verify_file(&std::path::absolute(asset)?)?;
            println!("Verified product update {}", offer.version());
            Ok(())
        }
        #[cfg(windows)]
        Command::WindowsInstallRoot { action, root } => {
            match action {
                WindowsInstallRootAction::PrepareMsiUpdate => prepare_msi_update(&root)?,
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
        Command::FinishDeb { version, digest } => deb_update::finish(&version, &digest),
        #[cfg(target_os = "linux")]
        Command::InstallDeb { version } => deb_update::install(&version),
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
            let [catalog, asset] = update.absolute_paths()?;
            alcomd_updater::apply_portable_update(&catalog, &asset, update.channel, desktop)
        }
    }
}

#[cfg(all(test, windows))]
#[test]
fn msi_allows_only_the_core_handoff_and_verification_for_managed_packages() {
    use alcomd_platform::WindowsInstallChannel::{Msi, Msix};
    let handoff = Arguments::try_parse_from(["updater", "serve-installation"])
        .expect("worker")
        .command;
    assert!(managed_command_allowed(&handoff, Msi));
    assert!(!managed_command_allowed(&handoff, Msix));
    for channel in [Msi, Msix] {
        assert!(!managed_command_allowed(
            &Command::ClearUninstalledData { desktop: false },
            channel
        ));
        assert!(!managed_command_allowed(
            &Command::WindowsInstallRoot {
                action: WindowsInstallRootAction::CheckPrograms,
                root: PathBuf::new(),
            },
            channel
        ));
        assert!(managed_command_allowed(
            &Command::VerifyProductUpdate {
                catalog: PathBuf::new(),
                asset: PathBuf::new(),
                channel: Channel::Stable,
                target: Target::Windows,
                format: UpdateFormat::Msi,
                installed_version: semver::Version::new(4, 0, 0),
            },
            channel
        ));
    }
}
