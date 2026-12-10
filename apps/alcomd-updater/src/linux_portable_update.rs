use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use alcomd_platform::{
    BindError, CORE_EXECUTABLE_NAME, DaemonInstance, DataConfig, IpcConfig, PortableImage,
    open_plain_file, registered_linux_appimage, sync_directory,
};
use anyhow::{Context, ensure};

use super::{RuntimeStage, mounted_release, register_image, runtime_in_image};
use crate::{
    Channel,
    distribution::{Target, format_digest, verify_extracted_release},
    product_update::{
        MAX_UPDATE_RESPONSE_BYTES, accept_portable_product_update, record_desktop_update_failure,
    },
    read_limited,
};

/// Replaces only the original AppImage. All temporary extracted code is for verification,
/// never an installed runtime. If a restart is interrupted, opening the image repairs its entry.
pub fn apply_portable_update(
    envelope: &Path,
    asset: &Path,
    replay_directory: &Path,
    channel: Channel,
    desktop: bool,
) -> anyhow::Result<()> {
    let (_, previous, _) = mounted_release()?;
    let data = DataConfig::default();
    let result = replace(
        &data,
        &previous,
        envelope,
        asset,
        replay_directory,
        channel,
        desktop,
    );
    if desktop {
        let _ = record_desktop_update_failure(result.is_err());
        if let Err(error) = &result {
            // Let the existing image restore the update UI; never execute a staged asset here.
            eprintln!("AppImage update: {error:#}");
        }
        Command::new(previous.path())
            .spawn()
            .context("could not open the selected AppImage")?;
    }
    result
}

fn replace(
    data: &DataConfig,
    previous: &PortableImage,
    envelope: &Path,
    asset: &Path,
    replay_directory: &Path,
    channel: Channel,
    desktop: bool,
) -> anyhow::Result<()> {
    ensure!(
        registered_linux_appimage(data)?.as_deref() == Some(previous.path()),
        "open this AppImage again before updating"
    );
    let body = read_limited(envelope, MAX_UPDATE_RESPONSE_BYTES as u64)?;
    let version = env!("CARGO_PKG_VERSION").parse()?;
    let (update, _) =
        accept_portable_product_update(&body, asset, replay_directory, channel, &version)?;
    let parent = previous
        .path()
        .parent()
        .context("AppImage parent is missing")?;
    let stage = RuntimeStage::new(parent)?;
    let candidate_path = stage.0.join("candidate.AppImage");
    let (source, _) = open_plain_file(asset)?;
    let mut destination = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&candidate_path)?;
    ensure!(
        io::copy(
            &mut source.take(update.asset().bytes() + 1),
            &mut destination
        )? == update.asset().bytes(),
        "staged AppImage length differs from the signed release"
    );
    destination.set_permissions(fs::Permissions::from_mode(
        previous.file().metadata()?.permissions().mode() & 0o777,
    ))?;
    destination.sync_all()?;
    drop(destination);
    update.asset().verify_file(&candidate_path)?;
    let candidate = PortableImage::open(&candidate_path)?;
    let mut header = [0; 20];
    candidate.file().read_exact_at(&mut header, 0)?;
    ensure!(
        &header[..6] == b"\x7fELF\x02\x01"
            && &header[8..11] == b"AI\x02"
            && header[18..20] == [62, 0],
        "file is not a Linux x86-64 AppImage"
    );
    crate::run_command(
        &candidate_path,
        &stage.0,
        &[OsStr::new("--appimage-extract")],
    )
    .context("could not extract the signed AppImage")?;
    let runtime = runtime_in_image(
        &stage.0.join("squashfs-root"),
        &update.version().to_string(),
    );
    let verified = verify_extracted_release(&runtime, Target::Linux, update.version())?;
    ensure!(
        verified.manifest_sha256 == update.payload_manifest_sha256(),
        "extracted AppImage does not match its signed declaration"
    );
    let _core = lock_core(desktop)?;
    crate::run_command(
        &runtime.join(CORE_EXECUTABLE_NAME),
        &runtime,
        &[OsStr::new("check-installation-data")],
    )
    .context("the verified AppImage Core cannot read this account's data")?;
    ensure!(
        registered_linux_appimage(data)?.as_deref() == Some(previous.path()),
        "the selected AppImage moved while preparing the update"
    );
    previous.replace_with(&candidate)?;
    sync_directory(parent)?;
    let active = PortableImage::open(previous.path())?;
    register_image(
        data,
        &active,
        &format_digest(&update.asset().sha256()),
        &format_digest(&verified.manifest_sha256),
    )?;
    Ok(())
}

fn lock_core(wait: bool) -> anyhow::Result<DaemonInstance> {
    let start = Instant::now();
    loop {
        match DaemonInstance::acquire(&IpcConfig::default()) {
            Ok(instance) => return Ok(instance),
            Err(BindError::AlreadyRunning) if wait && start.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => {
                return Err(error)
                    .context("ALCOMD Core is still busy; let active tasks finish and retry");
            }
        }
    }
}
