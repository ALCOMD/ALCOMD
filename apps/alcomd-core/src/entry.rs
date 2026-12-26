use alcomd_platform::CoreStartupFailure;
use alcomd_updater::{
    Channel,
    distribution::Target,
    product_update::{
        DownloadPreference, UpdateFormat, UpdateRequest, UpdateStream, product_update_origin,
    },
};
use anyhow::Context;
use clap::{Parser, Subcommand};
use std::io;
use std::path::PathBuf;

/// ALCOMD per-user core daemon.
#[derive(Debug, Parser)]
#[command(name = "alcomd-core", version, about)]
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
        #[arg(long, value_enum, default_value = "official-only")]
        preference: DownloadPreference,
    },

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

/// Runs the Core command selected by the process arguments on its own Tokio runtime.
#[tokio::main]
pub async fn run_daemon_command() -> anyhow::Result<()> {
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
        return Ok(crate::unregister_official_clients(&data).await?);
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let executable = std::env::current_exe().map_err(|_| CoreStartupFailure::Installation)?;
    #[cfg(windows)]
    if alcomd_platform::windows_managed_installation(&executable)
        .map_err(|_| CoreStartupFailure::Installation)?
        .is_some()
    {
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
        && alcomd_updater::verify_core_installation(&executable)
            .map_err(|_| CoreStartupFailure::Installation)?;
    #[cfg(windows)]
    let installation_lease = alcomd_platform::hold_windows_installation(&executable)
        .map_err(|_| CoreStartupFailure::Maintenance)?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if installed {
        #[cfg(windows)]
        let maintenance_watch = if installation_lease.is_some() {
            alcomd_platform::windows_maintenance_watch(&executable)
                .map_err(|_| CoreStartupFailure::Maintenance)?
        } else {
            None
        };
        return Ok(crate::register_installation(
            alcomd_platform::DataConfig::default(),
            Some(shutdown_signal()),
            true,
            #[cfg(windows)]
            maintenance_watch,
        )
        .await?);
    }
    if let Some(command) = arguments.command {
        match command {
            Command::DownloadProductUpdate {
                channel,
                target,
                format,
                installed_version,
                download_directory,
                preference,
            } => {
                #[cfg(windows)]
                alcomd_platform::ensure_windows_installation_available()?;
                let origin = product_update_origin()?;
                let request = UpdateRequest {
                    stream: UpdateStream {
                        channel,
                        target,
                        format,
                    },
                    installed_version: &installed_version,
                    preference,
                };
                let download_directory = std::path::absolute(download_directory)?;
                let download =
                    crate::product_download::prepare_update(&origin, &request, &download_directory);
                #[cfg(windows)]
                let staged = {
                    tokio::select! {
                        biased;
                        () = alcomd_platform::wait_for_windows_maintenance() => {
                            anyhow::bail!("ALCOMD installation maintenance is in progress")
                        },
                        result = download => result,
                    }
                }?;
                #[cfg(not(windows))]
                let staged = download.await?;

                if let Some(pending) = staged {
                    let staged = pending.publish().await?;
                    println!("Staged product update {}", staged.offer.version());
                    println!("Asset {}", staged.path.display());
                    println!("Release catalog {}", staged.catalog_path.display());
                } else {
                    println!("No product update available");
                }
                return Ok(());
            }

            #[cfg(any(windows, target_os = "linux"))]
            Command::CheckInstallationData => {
                crate::check_installation_data(&alcomd_platform::DataConfig::default())?;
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
                crate::register_installation(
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
    crate::serve_with_data_until(config, data, shutdown_signal())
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
                alcomd_store::StoreOpenError::UnsupportedDataSchema { .. }
                | alcomd_store::StoreOpenError::SchemaMismatch => {
                    CoreStartupFailure::DataSchemaUnsupported
                }
                alcomd_store::StoreOpenError::Unavailable => CoreStartupFailure::StoreUnavailable,
            });
        }
        if cause.is::<alcomd_application::ConfigStoreError>() {
            return Some(CoreStartupFailure::Settings);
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
            assert!(Arguments::try_parse_from(["alcomd-core", command]).is_err());
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn reinstall_accepts_retained_assets_without_trusting_or_deleting_them() -> anyhow::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!(
            "alcomd-reinstall-{}",
            alcomd_application::OperationId::new()
        ));
        std::fs::create_dir(&root)?;
        let data = alcomd_platform::DataConfig::isolated(root.clone());
        for name in [
            "extensions",
            "templates",
            "package-cache",
            "unity-migration-recovery",
            "backups",
            "user-package-staging",
        ] {
            let dir = root.join(name);
            std::fs::create_dir(&dir)?;
            std::fs::write(dir.join("retained"), b"untouched")?;
        }
        let marker = alcomd_platform::core_installation_registration(&data)?;
        std::fs::write(&marker, b"not a trusted executable")?;
        crate::check_installation_data(&data)?;
        assert_eq!(std::fs::read(&marker)?, b"not a trusted executable");
        assert_eq!(
            std::fs::read(root.join("extensions/retained"))?,
            b"untouched"
        );
        assert!(!root.join("state.db").exists());
        let unknown = root.join("unrecognized.txt");
        std::fs::write(&unknown, b"private")?;
        let check = |expected| {
            let error = crate::check_installation_data(&data).expect_err("must reject");
            let error = anyhow::Error::from(alcomd_platform::BindError::from(error));
            assert_eq!(startup_failure(&error), Some(expected));
            assert!(!root.join("state.db").exists());
        };
        check(CoreStartupFailure::DataLayout);
        assert_eq!(std::fs::read(&unknown)?, b"private");
        std::fs::remove_file(unknown)?;
        let catalog = root.join(crate::client_catalog::FILE_NAME);
        std::fs::create_dir(&catalog)?;
        check(CoreStartupFailure::DataPath);
        std::fs::remove_dir(&catalog)?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&marker, &catalog)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&marker, &catalog)?;
        check(CoreStartupFailure::DataPath);
        std::fs::remove_file(&catalog)?;
        assert_eq!(std::fs::read(&marker)?, b"not a trusted executable");
        std::fs::remove_file(&marker)?;
        std::fs::create_dir(&marker)?;
        check(CoreStartupFailure::DataPath);
        std::fs::remove_dir(marker)?;
        std::fs::create_dir(root.join("config"))?;
        std::fs::write(root.join("config/settings.toml"), b"invalid = [")?;
        check(CoreStartupFailure::Settings);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn startup_codes_survive_wrapping_and_leave_competing_launches_retryable() {
        assert_eq!(
            startup_failure(&alcomd_platform::BindError::AlreadyRunning.into()),
            None
        );
        for code in 40..=56 {
            let failure = CoreStartupFailure::from_exit_code(code).expect("reserved code");
            assert_eq!(failure.exit_code(), code);
            let wrapped = alcomd_platform::BindError::Io(io::Error::other(failure));
            assert_eq!(
                startup_failure(&anyhow::Error::from(wrapped).context("daemon stopped")),
                Some(failure)
            );
        }
    }

    #[test]
    fn startup_classifies_structural_mismatch_separately_from_read_failures() {
        for (error, expected) in [
            (
                alcomd_store::StoreOpenError::SchemaMismatch,
                CoreStartupFailure::DataSchemaUnsupported,
            ),
            (
                alcomd_store::StoreOpenError::Unavailable,
                CoreStartupFailure::StoreUnavailable,
            ),
        ] {
            let error =
                anyhow::Error::from(alcomd_platform::BindError::from(io::Error::other(error)))
                    .context("daemon stopped");
            assert_eq!(startup_failure(&error), Some(expected));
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
        let error = crate::check_installation_data(&alcomd_platform::DataConfig::isolated(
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
