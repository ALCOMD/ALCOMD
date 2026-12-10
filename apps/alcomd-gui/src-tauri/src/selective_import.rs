use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use alcomd_updater::distribution::{Target, verify_installed_release};
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Source {
    Alcomd3,
    VrcGet,
    Vcc,
}

impl Source {
    fn argument(self) -> &'static str {
        match self {
            Self::Alcomd3 => "alcomd3",
            Self::VrcGet => "vrc-get",
            Self::Vcc => "vcc",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Category {
    Projects,
    Resources,
    Templates,
}

impl Category {
    fn argument(self) -> &'static str {
        match self {
            Self::Projects => "projects",
            Self::Resources => "resources",
            Self::Templates => "templates",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    source_root: PathBuf,
    source: Source,
    category: Category,
    plan_digest: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::Request;

    #[test]
    fn private_import_request_rejects_arbitrary_program_arguments() {
        let request = serde_json::json!({
            "sourceRoot": "C:\\source",
            "source": "vcc",
            "category": "projects",
            "argv": ["export"]
        });
        assert!(serde_json::from_value::<Request>(request).is_err());
        let unsupported = serde_json::json!({
            "sourceRoot": "C:\\source",
            "source": "vcc",
            "category": "settings"
        });
        assert!(serde_json::from_value::<Request>(unsupported).is_err());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResultValue {
    result: serde_json::Value,
}

const UNAVAILABLE: &str = "selective_import_unavailable";
const INVALID_PACKAGE: &str = "selective_import_invalid_package";
const IMPORT_FAILED: &str = "selective_import_failed";
const OUTPUT_LIMIT: usize = 65_536;
const TIME_LIMIT: Duration = Duration::from_secs(300);

#[tauri::command]
pub(crate) async fn gui_selective_import(
    window: WebviewWindow,
    request: Request,
) -> Result<ResultValue, &'static str> {
    if window.label() != "main" {
        return Err(UNAVAILABLE);
    }
    tauri::async_runtime::spawn_blocking(move || run(request))
        .await
        .map_err(|_| UNAVAILABLE)?
}

fn run(request: Request) -> Result<ResultValue, &'static str> {
    if !request.source_root.is_absolute() {
        return Err(UNAVAILABLE);
    }
    if request.plan_digest.as_ref().is_some_and(|digest| {
        digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) {
        return Err(UNAVAILABLE);
    }

    #[cfg(any(windows, target_os = "linux"))]
    let core = {
        let executable = std::env::current_exe().map_err(|_| INVALID_PACKAGE)?;
        #[cfg(windows)]
        let core = alcomd_platform::windows_installation_core(&executable);
        #[cfg(target_os = "linux")]
        let core = alcomd_platform::linux_installation_core(&executable);
        core.map_err(|_| INVALID_PACKAGE)?.ok_or(INVALID_PACKAGE)?
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let core = alcomd_platform::registered_core_executable(&alcomd_platform::DataConfig::default())
        .map_err(|_| INVALID_PACKAGE)?
        .ok_or(INVALID_PACKAGE)?;
    let runtime = core.parent().ok_or(INVALID_PACKAGE)?;
    let version = env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| INVALID_PACKAGE)?;
    #[cfg(windows)]
    let target = Target::Windows;
    #[cfg(target_os = "linux")]
    let target = Target::Linux;
    #[cfg(target_os = "macos")]
    let target = Target::MacOs;
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    return Err(UNAVAILABLE);

    let verified =
        verify_installed_release(runtime, target, &version).map_err(|_| INVALID_PACKAGE)?;
    let relative = verified.binary("importer").ok_or(INVALID_PACKAGE)?;
    let reader = runtime.join(&relative);
    let before = alcomd_platform::file_identity_key(&reader).map_err(|_| INVALID_PACKAGE)?;
    verified
        .verify_copy(relative.to_str().ok_or(INVALID_PACKAGE)?, &reader)
        .map_err(|_| INVALID_PACKAGE)?;

    let mut command = Command::new(&reader);
    command
        .arg("select")
        .arg("--source")
        .arg(request.source.argument())
        .arg("--source-root")
        .arg(&request.source_root)
        .arg("--category")
        .arg(request.category.argument())
        .current_dir(runtime)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    if let Some(digest) = &request.plan_digest {
        command.arg("--apply-plan").arg(digest);
    }
    if alcomd_platform::file_identity_key(&reader).map_err(|_| INVALID_PACKAGE)? != before {
        return Err(INVALID_PACKAGE);
    }
    let private = tempfile::Builder::new()
        .prefix("alcomd-import-output-")
        .tempdir()
        .map_err(|_| UNAVAILABLE)?;
    let output = run_bounded(command, &private.path().join("output"))?;
    let result = serde_json::from_slice(&output).map_err(|_| IMPORT_FAILED)?;
    Ok(ResultValue { result })
}

fn run_bounded(mut command: Command, output_path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut output = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(output_path)
        .map_err(|_| IMPORT_FAILED)?;
    let child_output = output.try_clone().map_err(|_| IMPORT_FAILED)?;
    let mut child = command
        .stdout(Stdio::from(child_output))
        .spawn()
        .map_err(|_| IMPORT_FAILED)?;
    let started = Instant::now();
    loop {
        if output.metadata().map_err(|_| IMPORT_FAILED)?.len() > OUTPUT_LIMIT as u64 {
            let _ = child.kill();
            let _ = child.wait();
            return Err(IMPORT_FAILED);
        }
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(IMPORT_FAILED);
            }
        };
        if let Some(status) = status {
            if !status.success() {
                return Err(IMPORT_FAILED);
            }
            output.seek(SeekFrom::Start(0)).map_err(|_| IMPORT_FAILED)?;
            let mut data = Vec::new();
            output
                .take((OUTPUT_LIMIT + 1) as u64)
                .read_to_end(&mut data)
                .map_err(|_| IMPORT_FAILED)?;
            return if data.len() <= OUTPUT_LIMIT {
                Ok(data)
            } else {
                Err(IMPORT_FAILED)
            };
        }
        if started.elapsed() >= TIME_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("selective_import_timeout");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
