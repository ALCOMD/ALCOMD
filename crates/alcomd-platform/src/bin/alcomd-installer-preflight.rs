#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                std::process::ExitCode::from(3)
            } else {
                std::process::ExitCode::from(2)
            }
        }
    }
}

#[cfg(windows)]
fn run() -> std::io::Result<()> {
    use alcomd_platform::windows_require_msi_maintenance;

    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if let [action, sid] = arguments.as_slice()
        && action == "clear-local-data"
    {
        let current = alcomd_platform::windows_current_account_sid()?;
        if sid != current.as_str()
            || matches!(current.as_str(), "S-1-5-18" | "S-1-5-19" | "S-1-5-20")
        {
            return Err(invalid_arguments());
        }
        return alcomd_platform::local_cleanup::clear_current_user();
    }
    let [
        action,
        version_option,
        version,
        code_option,
        product_code,
        root_option,
        root,
        flags @ ..,
    ] = arguments.as_slice()
    else {
        return Err(invalid_arguments());
    };
    if action != "check-msi-installation"
        || version_option != "--version"
        || code_option != "--product-code"
        || root_option != "--root"
    {
        return Err(invalid_arguments());
    }
    let mut machine = false;
    let mut interactive = false;
    for flag in flags {
        match flag.to_str() {
            Some("--machine") if !machine => machine = true,
            Some("--interactive") if !interactive => interactive = true,
            _ => return Err(invalid_arguments()),
        }
    }
    // The formatted MSI directory ends in a backslash. Setup appends "." so
    // that the backslash does not escape the closing argument quote.
    let root = root
        .to_str()
        .and_then(|root| root.strip_suffix(r"\."))
        .ok_or_else(invalid_arguments)?;
    windows_require_msi_maintenance(
        machine,
        version.to_str().ok_or_else(invalid_arguments)?,
        product_code.to_str().ok_or_else(invalid_arguments)?,
        std::path::Path::new(root),
        interactive,
    )
}

#[cfg(windows)]
fn invalid_arguments() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "expected check-msi-installation --version VERSION --product-code GUID --root DIR [--machine] [--interactive]",
    )
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("The installer preflight is available on Windows.");
    std::process::ExitCode::FAILURE
}
