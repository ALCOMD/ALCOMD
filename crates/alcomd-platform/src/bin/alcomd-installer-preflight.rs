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
    use alcomd_platform::{WindowsInstallChannel, windows_require_clear_installation};

    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [action, option, channel, flags @ ..] = arguments.as_slice() else {
        return Err(invalid_arguments());
    };
    if action != "check-install-conflicts" || option != "--channel" {
        return Err(invalid_arguments());
    }
    let channel: WindowsInstallChannel = channel.to_str().ok_or_else(invalid_arguments)?.parse()?;
    let mut machine = false;
    let mut interactive = false;
    for flag in flags {
        match flag.to_str() {
            Some("--machine") if !machine => machine = true,
            Some("--interactive") if !interactive => interactive = true,
            _ => return Err(invalid_arguments()),
        }
    }
    windows_require_clear_installation(channel, Some(machine), interactive)
}

#[cfg(windows)]
fn invalid_arguments() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "expected check-install-conflicts --channel CHANNEL [--machine] [--interactive]",
    )
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("The installer preflight is available on Windows.");
    std::process::ExitCode::FAILURE
}
