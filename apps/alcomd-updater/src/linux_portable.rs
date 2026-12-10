use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use alcomd_platform::{
    CORE_EXECUTABLE_NAME, DataConfig, LINUX_CLI_EXECUTABLE_NAME, LINUX_GUI_EXECUTABLE_NAME,
    LINUX_UPDATER_EXECUTABLE_NAME, PORTABLE_ORIGIN_FILE, PortableImage, PortableOrigin,
    linux_appimage_integration_directory, linux_deb_core_executable,
    linux_mounted_appimage_runtime, registered_linux_appimage, sync_directory,
    validate_installation_record_parent,
};
use anyhow::{Context, ensure};
use uuid::Uuid;

use crate::{
    distribution::{Target, VerifiedRuntime, format_digest, verify_installed_release},
    hash_exact,
};

#[path = "linux_portable_update.rs"]
mod update;
pub use update::apply_portable_update;
#[path = "linux_portable_cli.rs"]
mod cli;
pub use cli::{PortableCliAction, PortableCliStatus, portable_cli, start_portable_cli_if_selected};

const IMAGE_LIMIT: u64 = 512 * 1024 * 1024;

pub fn start_portable(arguments: &[OsString]) -> anyhow::Result<()> {
    let (runtime, image, verified) = mounted_release()?;
    let mut arguments = arguments.iter();
    let first = arguments.next().map(OsString::as_os_str);
    let data = DataConfig::default();
    let internal = first.is_some_and(|argument| {
        matches!(
            argument.to_str(),
            Some("--start-core" | "--run-cli" | "--alcomd-apply-update")
        )
    });
    if internal {
        let selected = registered_linux_appimage(&data)?
            .context("no AppImage is registered; open the image again")?;
        ensure!(
            selected == image.path(),
            "open this AppImage to select it before using its integration"
        );
    } else {
        let digest = format_digest(&hash_exact(image.file().try_clone()?, image.size())?);
        register_image(
            &data,
            &image,
            &digest,
            &format_digest(&verified.manifest_sha256),
        )?;
    }
    let mut program = match first.and_then(OsStr::to_str) {
        Some("--start-core") => {
            ensure!(
                arguments.next().is_none(),
                "invalid AppImage Core activation"
            );
            Command::new(runtime.join(CORE_EXECUTABLE_NAME))
        }
        Some("--run-cli") => {
            let mut cli = Command::new(runtime.join(LINUX_CLI_EXECUTABLE_NAME));
            cli.args(arguments);
            cli
        }
        Some("--alcomd-apply-update") => {
            let mut worker = Command::new(runtime.join(LINUX_UPDATER_EXECUTABLE_NAME));
            worker.arg("apply-portable-update").args(arguments);
            worker
        }
        _ => {
            let mut gui = Command::new(runtime.join(LINUX_GUI_EXECUTABLE_NAME));
            gui.args(first.into_iter().chain(arguments.map(OsString::as_os_str)));
            gui
        }
    };
    if first != Some(OsStr::new("--run-cli")) {
        program.current_dir(&runtime);
    }
    // AppRun execs this process. Do not spawn detached mount consumers here:
    // the type-2 runtime keeps the mount/extraction alive until this command exits.
    Err(program.exec()).context("could not start the AppImage entry")
}

pub(super) fn mounted_release() -> anyhow::Result<(PathBuf, PortableImage, VerifiedRuntime)> {
    let executable = std::env::current_exe()?;
    let runtime = linux_mounted_appimage_runtime(&executable)?
        .context("Updater is not running from the AppImage")?;
    let image = std::env::var_os("APPIMAGE").context("missing AppImage path")?;
    let image = PortableImage::open(&fs::canonicalize(image)?)?;
    ensure!(
        image.size() <= IMAGE_LIMIT,
        "AppImage exceeds its size limit"
    );
    ensure!(
        linux_deb_core_executable()?.is_none(),
        "remove the installed DEB with your package manager before switching to AppImage"
    );
    let verified =
        verify_installed_release(&runtime, Target::Linux, &env!("CARGO_PKG_VERSION").parse()?)?;
    Ok((runtime, image, verified))
}

pub(super) fn runtime_in_image(mount: &Path, version: &str) -> PathBuf {
    mount
        .join("usr/lib")
        .join(CORE_EXECUTABLE_NAME)
        .join("runtime")
        .join(version)
}

fn register_image(
    data: &DataConfig,
    image: &PortableImage,
    image_digest: &str,
    payload_digest: &str,
) -> anyhow::Result<()> {
    let directory = linux_appimage_integration_directory(data)?;
    let target = directory.join(PORTABLE_ORIGIN_FILE);
    fs::create_dir_all(directory.parent().context("AppImage integration parent")?)?;
    match private_directory(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    validate_installation_record_parent(&target)?;
    let _lock = alcomd_platform::lock_linux_portable_cli(&directory)?;
    match PortableOrigin::read(&directory) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .context("refusing to replace an unrecognized AppImage integration record");
        }
    }
    let origin = PortableOrigin::bind(image, image_digest, payload_digest)?;
    let staged = RuntimeStage::new(&directory)?;
    let path = staged.0.join(PORTABLE_ORIGIN_FILE);
    let mut record = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    record.write_all(&origin.json_bytes()?)?;
    record.sync_all()?;
    origin.revalidate()?;
    fs::rename(path, target)?;
    sync_directory(&directory)?;
    Ok(())
}

pub(super) struct RuntimeStage(pub(super) PathBuf);

impl RuntimeStage {
    pub(super) fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!(".alcomd-appimage-{}", Uuid::new_v4()));
        private_directory(&path)?;
        Ok(Self(path))
    }
}

impl Drop for RuntimeStage {
    fn drop(&mut self) {
        // This directory was exclusively created for a bounded, signed release asset.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn private_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}
