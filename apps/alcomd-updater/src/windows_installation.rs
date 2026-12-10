use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use alcomd_platform::{
    WindowsInstalledProcess, windows_installation_core, windows_installation_runtime,
    windows_managed_installation,
};
use anyhow::Context;

use crate::distribution::{Target, verify_installed_release};

/// Verifies the signed program bytes at the installation selected by Windows.
pub fn verify_core_installation(executable: &Path) -> anyhow::Result<bool> {
    let managed = windows_managed_installation(executable)?;
    let runtime = if managed.is_some() {
        windows_installation_runtime(executable)?
    } else if let Some(core) = windows_installation_core(executable)? {
        windows_installation_runtime(&core)?
    } else {
        return Ok(false);
    };
    verify_installed_release(
        &runtime,
        Target::Windows,
        &env!("CARGO_PKG_VERSION").parse()?,
    )
    .context("Windows installed product payload did not verify")?;
    if let Some((channel, machine)) = managed {
        alcomd_platform::windows_require_clear_installation(channel, machine, false)?;
    }
    Ok(true)
}

/// Reads the instance's product processes without launching anything from its directory.
pub fn windows_install_programs(root: &Path) -> anyhow::Result<Vec<WindowsInstalledProcess>> {
    let root = match fs::canonicalize(root) {
        Ok(root) => root,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let product: crate::Product = toml::from_str(crate::PRODUCT)?;
    let runtime = root.join("runtime");
    let names = crate::RUNTIME_BINARY_ROLES
        .iter()
        .map(|role| {
            let base = product
                .binaries
                .get(*role)
                .context("missing product binary")?;
            Ok(runtime.join(format!("{base}.exe")))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let cli = root
        .join("bin")
        .join(alcomd_platform::WINDOWS_CLI_EXECUTABLE_NAME);
    let mut paths = Vec::new();
    for path in names.into_iter().chain([cli]) {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.file_attributes() & 0x400 == 0 => {
                paths.push(alcomd_platform::external_filesystem_path(&path).into_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    Ok(alcomd_platform::windows_installed_executables(&paths)?)
}
