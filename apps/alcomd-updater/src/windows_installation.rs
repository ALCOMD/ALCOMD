use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::distribution::{
    Candidate, Target, VerifiedRuntime, verify_installed_release, verify_release,
};
use alcomd_platform::{
    CORE_EXECUTABLE_NAME, DaemonInstance, DataConfig, IpcConfig, check_windows_core_registration,
    open_windows_machine_installation_record, remove_windows_core_registration,
    resolve_plain_storage_directory, windows_installation_core, windows_installation_runtime,
    windows_machine_installation_root, windows_managed_installation, windows_process_is_elevated,
};
use anyhow::{Context, ensure};

mod preflight;
mod scope;
mod update;
pub use preflight::preflight_inno_installation;
pub use scope::{
    ScopeDestinationAction, ScopeSourceAction, WindowsInstallScope, WindowsScopePlanArguments,
    complete_windows_scope_account, coordinate_windows_scope_destination,
    coordinate_windows_scope_source, remove_retired_windows_scope,
    request_windows_machine_scope_source, verify_retired_windows_scope_uninstall,
    windows_scope_plan_fingerprint,
};
pub use update::{
    apply_installed_update, apply_machine_update_worker, finish_offline_windows_update,
    prepare_offline_windows_update, resume_installed_update, resume_machine_update_worker,
    stage_installed_update, with_windows_desktop_restart,
};

/// Verifies the installed signed payload and lets the current user's Core initialize its state.
pub fn register_installed_core(
    source_commit: String,
    data_dir: Option<&Path>,
) -> anyhow::Result<()> {
    let (runtime, verified) = verified_runtime(source_commit)?;
    let config = data_config(data_dir);
    if data_dir.is_none() {
        scope::rebind_scope_registration(&runtime, &verified)?;
    }
    if check_windows_core_registration(&config, &runtime)? {
        return Ok(());
    }

    let mut args = Vec::with_capacity(4);
    if let Some(data_dir) = data_dir {
        args.extend([OsStr::new("--data-dir"), data_dir.as_os_str()]);
    }
    args.extend([
        OsStr::new("register-installation"),
        OsStr::new("--verified-official-payload"),
    ]);
    super::run_command(&runtime.join(CORE_EXECUTABLE_NAME), &runtime, &args)
        .context("Core installation initialization failed")?;
    ensure!(
        check_windows_core_registration(&config, &runtime)?,
        "Core exited before publishing the expected installation registration"
    );
    Ok(())
}

/// Uses the same Core lock as startup and leaves the current user's state in place.
pub fn unregister_installed_core(
    source_commit: String,
    data_dir: Option<&Path>,
) -> anyhow::Result<()> {
    let (runtime, verified) = verified_runtime(source_commit)?;
    {
        let _instance = DaemonInstance::acquire(&IpcConfig::default())
            .context("stop Core before unregistering it")?;
        verify_uninstall_program_files(&runtime, &verified, false)?;
        remove_windows_core_registration(&data_config(data_dir), &runtime)?;
    }
    let mut args = Vec::with_capacity(3);
    if let Some(data_dir) = data_dir {
        args.extend([OsStr::new("--data-dir"), data_dir.as_os_str()]);
    }
    args.push(OsStr::new("unregister-official-clients"));
    if super::run_command(&runtime.join(CORE_EXECUTABLE_NAME), &runtime, &args).is_err() {
        eprintln!("Core could not update the per-user client catalogue during uninstall.");
    }
    Ok(())
}

/// Confirms that elevated Inno can remove the machine-owned program without touching a profile.
pub fn verify_installed_machine_uninstall(source_commit: String) -> anyhow::Result<()> {
    ensure!(
        windows_process_is_elevated()?,
        "machine uninstall requires elevation"
    );
    let (runtime, verified) = verified_runtime(source_commit)?;
    let root = windows_machine_installation_root()?;
    ensure!(
        runtime.parent().and_then(Path::parent) == Some(root.as_path()),
        "machine uninstall requires the protected installation root"
    );
    verify_uninstall_program_files(&runtime, &verified, true)
}

/// Verifies the signature and installation state before Core registers or serves.
pub fn verify_core_installation(executable: &Path) -> anyhow::Result<bool> {
    let managed = windows_managed_installation(executable)?;
    let runtime = if managed.is_some() {
        windows_installation_runtime(executable)?
    } else if let Some(core) = windows_installation_core(executable)? {
        windows_installation_runtime(&core)?
    } else {
        return Ok(false);
    };
    let verified = verify_installed_release(
        &runtime,
        Target::Windows,
        &env!("CARGO_PKG_VERSION").parse()?,
    )
    .context("Windows installed product payload did not verify")?;
    if let Some((channel, machine)) = managed {
        alcomd_platform::windows_require_clear_installation(channel, machine, false)?;
    } else {
        scope::rebind_scope_registration(&runtime, &verified)?;
    }
    check_windows_core_registration(&DataConfig::default(), &runtime)
        .context("installed Core registration did not verify")?;
    Ok(true)
}

fn verified_runtime(source_commit: String) -> anyhow::Result<(PathBuf, VerifiedRuntime)> {
    let runtime = windows_installation_runtime(&std::env::current_exe()?)?;
    let verified = verify_release(
        &runtime,
        &Candidate {
            target: Target::Windows,
            version: env!("CARGO_PKG_VERSION").parse()?,
            source_commit,
        },
    )
    .context("Windows installed product payload did not verify")?;
    Ok((runtime, verified))
}

fn verify_uninstall_program_files(
    runtime: &Path,
    verified: &VerifiedRuntime,
    machine: bool,
) -> anyhow::Result<()> {
    let versions = runtime.parent().context("Windows product runtime parent")?;
    let root = versions.parent().context("Windows installation root")?;
    update::verify_stable_cli(root, verified)
        .context("Windows stable entry point changed; the installation was kept")?;
    if machine {
        update::check_machine_runtime(runtime, verified)?;
        for name in [
            alcomd_platform::WINDOWS_CLI_EXECUTABLE_NAME,
            crate::distribution::WINDOWS_CRT_FILE,
        ] {
            open_windows_machine_installation_record(&root.join("bin").join(name))?;
        }
    }
    let mut executables = vec![
        root.join("bin")
            .join(alcomd_platform::WINDOWS_CLI_EXECUTABLE_NAME),
    ];
    // Stock Inno appends new entries to the original uninstall log. Before it can
    // follow that log, verify all surviving versioned payloads in the same root.
    for entry in fs::read_dir(versions)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Ok(version) = name.parse() else {
            continue;
        };
        let path = entry.path();
        if path != runtime {
            let (path, _) = resolve_plain_storage_directory(&path)?;
            let verified = verify_installed_release(&path, Target::Windows, &version)
                .context("a retained Windows runtime changed; the installation was kept")?;
            if machine {
                update::check_machine_runtime(&path, &verified)?;
            }
            executables.extend(
                verified
                    .files()
                    .filter(|file| file.ends_with(".exe"))
                    .map(|file| path.join(file)),
            );
        } else {
            // This updater exits before Inno starts deleting installed files.
            executables.extend(
                verified
                    .files()
                    .filter(|file| {
                        file.ends_with(".exe")
                            && *file != alcomd_platform::WINDOWS_UPDATER_EXECUTABLE_NAME
                    })
                    .map(|file| path.join(file)),
            );
        }
    }
    for executable in &mut executables {
        if let std::borrow::Cow::Owned(path) = alcomd_platform::external_filesystem_path(executable)
        {
            *executable = path;
        }
    }
    match alcomd_platform::windows_installed_executables_in_use(&executables) {
        Ok(true) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                "an installed ALCOMD executable is in use",
            )
            .into());
        }
        Ok(false) => {}
        Err(error) => eprintln!("Windows could not query running ALCOMD programs: {error}"),
    }
    Ok(())
}

fn data_config(path: Option<&Path>) -> DataConfig {
    path.map(|path| DataConfig::isolated(path.to_path_buf()))
        .unwrap_or_default()
}

/// Finds or closes the installed processes that can affect an Inno write.
pub fn windows_install_programs(
    root: &Path,
    close: bool,
    include_core: bool,
) -> anyhow::Result<bool> {
    use alcomd_platform::{WINDOWS_CLI_EXECUTABLE_NAME, WINDOWS_GUI_EXECUTABLE_NAME};
    use std::io::ErrorKind::NotFound;
    use std::os::windows::fs::MetadataExt;

    let (root, _) = match resolve_plain_storage_directory(root) {
        Ok(root) => root,
        Err(error) if error.kind() == NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let mut candidates = Vec::new();
    let cli = root.join("bin");
    if let Some(bin) = existing_plain_install_directory(&cli)? {
        candidates.push(bin.join(WINDOWS_CLI_EXECUTABLE_NAME));
    }
    if let Some(runtime) = existing_plain_install_directory(&root.join("runtime"))? {
        let mcp = format!("{}.exe", alcomd_platform::PRODUCT_MCP_CLIENT_NAME);
        for entry in fs::read_dir(runtime)? {
            let entry = entry?;
            if !entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.parse::<semver::Version>().is_ok())
            {
                continue;
            }
            let Some(version) = existing_plain_install_directory(&entry.path())? else {
                continue;
            };
            candidates.extend(
                [
                    WINDOWS_CLI_EXECUTABLE_NAME,
                    WINDOWS_GUI_EXECUTABLE_NAME,
                    &mcp,
                ]
                .map(|name| version.join(name)),
            );
            if include_core {
                candidates.push(version.join(CORE_EXECUTABLE_NAME));
            }
        }
    }
    let mut paths = Vec::new();
    for path in candidates {
        match fs::symlink_metadata(&path) {
            // FILE_ATTRIBUTE_REPARSE_POINT. The worker never follows an executable link.
            Ok(meta) if meta.is_file() && meta.file_attributes() & 0x400 == 0 => {
                paths.push(alcomd_platform::external_filesystem_path(&path).into_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    if paths.is_empty() {
        return Ok(false);
    }
    if close {
        alcomd_platform::windows_manage_installed_executables(&paths, true)?;
    }
    Ok(alcomd_platform::windows_manage_installed_executables(
        &paths, false,
    )?)
}

fn existing_plain_install_directory(path: &Path) -> std::io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(path) {
        Ok(_) => resolve_plain_storage_directory(path).map(|(path, _)| Some(path)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
