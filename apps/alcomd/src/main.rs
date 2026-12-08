use alcomd_platform::CoreStartupFailure;
use anyhow::Context;
use clap::{Parser, Subcommand};
use std::io;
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
    let result = run(Arguments::parse()).await;
    if let Err(error) = &result
        && let Some(failure) = startup_failure(error)
    {
        eprintln!("Error: {error:#}");
        std::process::exit(failure.exit_code());
    }
    result
}

async fn run(arguments: Arguments) -> anyhow::Result<()> {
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
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let executable = std::env::current_exe()?;
    #[cfg(windows)]
    if alcomd_platform::windows_managed_installation(&executable)?.is_some() {
        anyhow::ensure!(
            arguments.data_dir.is_none()
                && arguments.runtime_dir.is_none()
                && !matches!(arguments.command, Some(Command::CheckInstallationData)),
            "managed installations must use the current account's installation data"
        );
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let installed = arguments.command.is_none()
        && arguments.data_dir.is_none()
        && arguments.runtime_dir.is_none()
        && alcomd_updater::verify_core_installation(&executable)?;
    #[cfg(windows)]
    let installation_lease = alcomd_platform::hold_windows_installation(&executable)
        .context("installed product is unavailable or undergoing maintenance")?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if installed {
        #[cfg(windows)]
        let uninstall_watch = if installation_lease.is_some() {
            alcomd_platform::windows_inno_uninstall_watch(&executable)
                .context("could not monitor installed product maintenance")?
        } else {
            None
        };
        return Ok(alcomd::register_installation(
            alcomd_platform::DataConfig::default(),
            Some(shutdown_signal()),
            true,
            #[cfg(windows)]
            uninstall_watch,
        )
        .await?);
    }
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
                    #[cfg(windows)]
                    None,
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

fn startup_failure(error: &anyhow::Error) -> Option<CoreStartupFailure> {
    error.chain().find_map(|cause| {
        // io::Error's source can skip the concrete error it wraps.
        let cause = cause
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .map_or(cause, |inner| inner);
        if let Some(store) = cause.downcast_ref::<alcomd_store::StoreOpenError>() {
            return Some(match store {
                alcomd_store::StoreOpenError::UnsupportedDataSchema { .. } => {
                    CoreStartupFailure::DataSchemaUnsupported
                }
                alcomd_store::StoreOpenError::Unavailable => CoreStartupFailure::StoreUnavailable,
            });
        }
        if cause.is::<alcomd_application::ConfigStoreError>() {
            return Some(CoreStartupFailure::StoreUnavailable);
        }
        cause.downcast_ref::<CoreStartupFailure>().copied()
    })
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

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn startup_diagnoses_schema_zero_without_writing_the_state() -> anyhow::Result<()> {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("state.db"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }

        let directory = std::env::temp_dir().canonicalize()?.join(format!(
            "alcomd-startup-schema-{}",
            alcomd_application::OperationId::new()
        ));
        std::fs::create_dir(&directory)?;
        let fixture = Fixture(directory);
        let database = fixture.0.join("state.db");
        let mut contents = [0; 100];
        contents[..16].copy_from_slice(b"SQLite format 3\0");
        std::fs::write(&database, contents)?;
        let error = alcomd::check_installation_data(&alcomd_platform::DataConfig::isolated(
            fixture.0.clone(),
        ))
        .expect_err("schema zero is rejected");
        let error =
            anyhow::Error::from(alcomd_platform::BindError::from(error)).context("daemon stopped");
        assert_eq!(
            startup_failure(&error),
            Some(CoreStartupFailure::DataSchemaUnsupported)
        );
        assert_eq!(std::fs::read(database)?, contents);
        assert_eq!(std::fs::read_dir(&fixture.0)?.count(), 1);
        Ok(())
    }
}
