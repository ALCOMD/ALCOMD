use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, ensure};

pub(crate) const OUTPUT_LIMIT: u64 = 64 * 1024;
const PHASE_TIMEOUT: Duration = Duration::from_secs(300);

pub(crate) fn run_command(
    executable: &Path,
    cwd: &Path,
    args: &[&OsStr],
) -> anyhow::Result<Vec<u8>> {
    run_command_with_exit_code(executable, cwd, args, 0)
}

pub(crate) fn run_command_with_exit_code(
    executable: &Path,
    cwd: &Path,
    args: &[&OsStr],
    expected_exit_code: i32,
) -> anyhow::Result<Vec<u8>> {
    let mut process = Command::new(executable)
        .current_dir(cwd)
        .args(args)
        .env_remove("ALCOMD_MCP_CLIENT_CREDENTIAL")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot start product subprocess")?;
    let output = process
        .stdout
        .take()
        .context("product subprocess has no output pipe")?;
    let (sender, receiver) = mpsc::sync_channel(1);
    let _reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = output
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = sender.send(result);
    });
    let started = Instant::now();
    let status = loop {
        match process.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PHASE_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(25))
            }
            result => {
                let _ = process.kill();
                let _ = process.wait();
                result.context("product subprocess failed")?;
                anyhow::bail!("product subprocess timed out");
            }
        }
    };
    ensure!(
        status.code() == Some(expected_exit_code),
        "product subprocess did not complete successfully"
    );
    let output = receiver
        .recv_timeout(Duration::from_secs(1))
        .context("product subprocess output did not close")??;
    ensure!(
        u64::try_from(output.len())? <= OUTPUT_LIMIT,
        "product subprocess produced too much output"
    );
    Ok(output)
}
