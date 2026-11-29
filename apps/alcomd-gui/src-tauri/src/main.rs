#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> std::io::Result<()> {
    #[cfg(windows)]
    if std::env::args_os().skip(1).eq([std::ffi::OsStr::new(
        alcomd_platform::WINDOWS_STORE_CORE_ARGUMENT,
    )]) {
        let executable = std::env::current_exe()?;
        let runtime =
            alcomd_platform::windows_current_store_runtime(&executable)?.ok_or_else(|| {
                std::io::Error::other("Store Core activation requires the product package")
            })?;
        return alcomd_platform::start_packaged_core_process(
            &runtime.join(alcomd_platform::WINDOWS_BOOTSTRAP_EXECUTABLE_NAME),
            [std::ffi::OsStr::new("start-installed-core")],
            Some(&runtime),
            "ALCOMD_MCP_CLIENT_CREDENTIAL",
        );
    }
    alcomd_gui_lib::run();
    Ok(())
}
