//! Starts verified product runtimes and coordinates installed updates.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::PathBuf;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use anyhow::Context;

#[cfg(any(target_os = "linux", windows))]
mod command;
#[cfg(any(target_os = "linux", windows))]
pub(crate) use command::run_command;
#[cfg(windows)]
pub(crate) use command::run_command_with_exit_code;
#[cfg(target_os = "linux")]
mod linux_portable;
#[cfg(target_os = "linux")]
pub use linux_portable::{
    PortableCliAction, PortableCliStatus, apply_portable_update, portable_cli,
    resume_portable_update, start_portable, start_portable_cli_if_selected,
};
#[cfg(windows)]
mod windows_installation;
#[cfg(windows)]
pub use windows_installation::{
    ScopeDestinationAction, ScopeSourceAction, WindowsInstallScope, WindowsScopePlanArguments,
    apply_installed_update, apply_machine_update_worker, complete_windows_scope_account,
    coordinate_windows_scope_destination, coordinate_windows_scope_source, register_installed_core,
    remove_retired_windows_scope, request_windows_machine_scope_source, resume_installed_update,
    resume_machine_update_worker, stage_installed_update, start_installed_core,
    unregister_installed_core, verify_installed_machine_uninstall,
    verify_retired_windows_scope_uninstall, windows_scope_plan_fingerprint,
    with_windows_desktop_restart,
};

/// Verifies and starts the installed Core in the calling Unix account.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn start_installed_core() -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;

    #[cfg(target_os = "linux")]
    let runtime = verify_linux_installation()?;
    #[cfg(target_os = "macos")]
    let runtime = verify_macos_installation()?;
    Err(
        Command::new(runtime.join(alcomd_platform::CORE_EXECUTABLE_NAME))
            .args([
                "register-installation",
                "--verified-official-payload",
                "--serve",
            ])
            .current_dir(runtime)
            .exec(),
    )
    .context("installed Core could not start")
}

#[cfg(target_os = "linux")]
fn verify_linux_installation() -> anyhow::Result<PathBuf> {
    let data = alcomd_platform::DataConfig::default();
    let runtime = alcomd_platform::linux_installation_runtime(&std::env::current_exe()?, &data)?;
    let version = env!("CARGO_PKG_VERSION").parse()?;
    if runtime == alcomd_platform::linux_portable_runtime(&data)? {
        alcomd_updater::distribution::verify_portable_runtime(&runtime, &version)
    } else {
        alcomd_updater::distribution::verify_installed_release(
            &runtime,
            alcomd_updater::distribution::Target::Linux,
            &version,
        )
    }
    .context("Linux installed product payload did not verify")?;
    Ok(runtime)
}

#[cfg(target_os = "macos")]
fn verify_macos_installation() -> anyhow::Result<PathBuf> {
    let runtime = alcomd_platform::macos_installation_runtime(&std::env::current_exe()?)?;
    let version = env!("CARGO_PKG_VERSION").parse()?;
    let verified = alcomd_updater::distribution::verify_installed_release(
        &runtime,
        alcomd_updater::distribution::Target::MacOs,
        &version,
    )
    .context("macOS installed product payload did not verify")?;
    let gui_name = alcomd_platform::MACOS_GUI_EXECUTABLE_NAME;
    let gui = runtime
        .ancestors()
        .nth(3)
        .context("macOS bundle needs a Contents directory")?
        .join("MacOS")
        .join(gui_name);
    verified.verify_copy(gui_name, &gui)?;
    Ok(runtime)
}
