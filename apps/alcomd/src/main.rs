use anyhow::Context;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// ALCOMD per-user core daemon.
#[derive(Debug, Parser)]
#[command(name = "alcomd", version, about)]
struct Arguments {
    /// Override the private Unix runtime directory for isolated testing.
    #[arg(long, hide = true)]
    runtime_dir: Option<PathBuf>,
    /// Override the state data directory for isolated testing.
    #[arg(long, hide = true)]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[cfg(any(windows, target_os = "linux"))]
    #[command(hide = true)]
    CheckInstallationData,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[command(hide = true)]
    RegisterInstallation {
        #[arg(long)]
        serve: bool,
        #[arg(long)]
        verified_official_payload: bool,
    },
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[command(hide = true)]
    UnregisterOfficialClients,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if matches!(arguments.command, Some(Command::UnregisterOfficialClients)) {
        anyhow::ensure!(
            arguments.runtime_dir.is_none(),
            "invalid installation endpoint"
        );
        let data = arguments
            .data_dir
            .map(alcomd_platform::DataConfig::isolated)
            .unwrap_or_default();
        // The verified uninstaller already holds the runtime's maintenance lease.
        // This command only needs the same-account daemon lock to update the catalog.
        return Ok(alcomd::unregister_official_clients(&data).await?);
    }
    #[cfg(windows)]
    let _installation = {
        let executable = std::env::current_exe()?;
        if alcomd_platform::windows_managed_installation(&executable)?.is_some() {
            anyhow::ensure!(
                arguments.data_dir.is_none()
                    && arguments.runtime_dir.is_none()
                    && matches!(
                        arguments.command,
                        Some(Command::RegisterInstallation { .. })
                    ),
                "managed installations must start Core through their installed Bootstrap"
            );
        }
        alcomd_platform::hold_windows_installation(&executable)
            .context("installed product is unavailable or undergoing maintenance")?
    };
    if let Some(command) = arguments.command {
        match command {
            #[cfg(any(windows, target_os = "linux"))]
            Command::CheckInstallationData => {
                alcomd::check_installation_data(&alcomd_platform::DataConfig::default())?;
                return Ok(());
            }
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            Command::RegisterInstallation {
                serve,
                verified_official_payload,
            } => {
                anyhow::ensure!(
                    arguments.runtime_dir.is_none(),
                    "invalid installation endpoint"
                );
                let data = arguments
                    .data_dir
                    .map(alcomd_platform::DataConfig::isolated)
                    .unwrap_or_default();
                alcomd::register_installation(
                    data,
                    serve.then(shutdown_signal),
                    verified_official_payload,
                )
                .await?;
                return Ok(());
            }
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            Command::UnregisterOfficialClients => unreachable!("handled before maintenance lease"),
        }
    }
    let config = arguments
        .runtime_dir
        .map(alcomd_platform::IpcConfig::isolated)
        .unwrap_or_default();
    let data = arguments
        .data_dir
        .map(alcomd_platform::DataConfig::isolated)
        .unwrap_or_default();
    alcomd::serve_with_data_until(config, data, shutdown_signal())
        .await
        .context("daemon stopped")?;
    Ok(())
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to wait for Ctrl+C");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_daemon_never_exposes_state_initialization_commands() {
        // This also runs when Cargo unifies the initializer feature into the package build.
        for command in ["import", "check", "initialize", "verify"] {
            assert!(Arguments::try_parse_from(["alcomd", command]).is_err());
        }
    }
}
