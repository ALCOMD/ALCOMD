#[cfg(any(windows, target_os = "linux"))]
use alcomd_updater::session::{LIMIT, Reply, Request};
#[cfg(any(windows, target_os = "linux"))]
use anyhow::{Context, ensure};
#[cfg(any(windows, target_os = "linux"))]
use std::io::{BufRead, Read, Write};

#[cfg(any(windows, target_os = "linux"))]
fn read(input: &mut impl BufRead) -> anyhow::Result<Request> {
    let mut bytes = Vec::new();
    input.take(LIMIT as u64).read_until(b'\n', &mut bytes)?;
    ensure!(bytes.last() == Some(&b'\n'), "invalid update request");
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(any(windows, target_os = "linux"))]
fn send(reply: Reply) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec(&reply)?;
    bytes.push(b'\n');
    ensure!(bytes.len() <= LIMIT, "oversized update reply");
    let mut output = std::io::stdout().lock();
    output.write_all(&bytes)?;
    output.flush()?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn serve() -> anyhow::Result<()> {
    anyhow::bail!("platform-managed updates")
}

#[cfg(any(windows, target_os = "linux"))]
pub fn serve() -> anyhow::Result<()> {
    use alcomd_updater::product_update::{
        InstalledProductUpdater, UpdateFormat, prepare_desktop_update_storage,
    };
    let path = std::env::current_exe()?;
    #[cfg(windows)]
    alcomd_platform::ensure_windows_installation_available()?;
    #[cfg(windows)]
    let installation = alcomd_platform::windows_desktop_installation(&path)?
        .context("not a registered Windows desktop installation")?;
    #[cfg(windows)]
    let format = UpdateFormat::for_windows(installation.channel).context("not a desktop update")?;
    #[cfg(target_os = "linux")]
    let image = alcomd_platform::linux_portable_update_updater(
        &path,
        &alcomd_platform::DataConfig::default(),
    )?;
    #[cfg(target_os = "linux")]
    let format = if image.is_some() {
        UpdateFormat::Appimage
    } else {
        alcomd_platform::linux_deb_update_runtime(&path)?
            .context("unregistered Linux installation")?;
        UpdateFormat::Deb
    };
    let updater = InstalledProductUpdater::new(format, env!("CARGO_PKG_VERSION"))?;
    let mut input = std::io::stdin().lock();
    let Request::Install {
        format: requested_format,
        version,
        catalog_sha256,
    } = read(&mut input)?
    else {
        anyhow::bail!("expected installation");
    };
    ensure!(requested_format == format, "installation format changed");
    let storage = prepare_desktop_update_storage()?;
    let catalog = storage.join(format!(
        "release-{}.json",
        alcomd_updater::distribution::format_digest(&catalog_sha256)
    ));
    let body = read_catalog(&catalog, &catalog_sha256)?;
    let offer = updater.staged_offer(&body, &version)?;
    #[cfg(windows)]
    {
        let (mut installer, _asset_lock) =
            updater.launch_windows_installer(&offer, &storage, &installation)?;
        send(Reply::InstallerOpen)?;
        while !input.fill_buf()?.is_empty() {
            ensure!(
                matches!(read(&mut input)?, Request::PollInstaller),
                "invalid update transition"
            );
            if installer.try_wait()?.is_some() {
                return send(Reply::Ready(version));
            }
            send(Reply::InstallerOpen)?;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let asset = storage.join(offer.asset().name());
        offer.asset().verify_file(&asset)?;
        let Some(image) = image else {
            crate::deb_update::handoff(&path, &version, &catalog_sha256)?;
            return send(Reply::Restarting);
        };
        use alcomd_updater::Channel;
        use std::process::{Command, Stdio};
        let channel = match offer.channel() {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        };
        // The verified AppImage owns replacement after both this worker and Core exit.
        let _handoff = Command::new(&image)
            .current_dir(image.parent().context("invalid image directory")?)
            .args([
                "--alcomd-apply-update",
                "--desktop",
                "--channel",
                channel,
                "--catalog",
            ])
            .arg(&catalog)
            .arg("--asset")
            .arg(&asset)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        send(Reply::Restarting)?;
    }
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn read_catalog(path: &std::path::Path, expected: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
    checked_catalog(
        alcomd_platform::open_owned_installation_record(path)?,
        expected,
    )
}

#[cfg(any(windows, target_os = "linux"))]
fn checked_catalog(file: impl Read, expected: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
    use alcomd_updater::product_update::MAX_UPDATE_RESPONSE_BYTES;
    use sha2::{Digest, Sha256};
    let mut body = Vec::new();
    file.take((MAX_UPDATE_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut body)?;
    ensure!(
        body.len() <= MAX_UPDATE_RESPONSE_BYTES && Sha256::digest(&body).as_slice() == expected,
        "staged catalog changed"
    );
    Ok(body)
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    #[test]
    fn rejects_replaced_and_oversized_catalogs() -> anyhow::Result<()> {
        use sha2::{Digest, Sha256};
        let original = b"catalog";
        let digest = Sha256::digest(original).into();
        assert_eq!(checked_catalog(original.as_slice(), &digest)?, original);
        assert!(checked_catalog(b"changed".as_slice(), &digest).is_err());
        let large = vec![0; alcomd_updater::product_update::MAX_UPDATE_RESPONSE_BYTES + 1];
        assert!(checked_catalog(large.as_slice(), &Sha256::digest(&large).into()).is_err());
        Ok(())
    }
    #[test]
    fn private_frames_require_bounded_complete_commands() {
        let mut request = serde_json::to_vec(&Request::Install {
            format: alcomd_updater::product_update::UpdateFormat::Msi,
            version: "4.1.0".into(),
            catalog_sha256: [17; 32],
        })
        .expect("encode installation request");
        assert!(read(&mut request.as_slice()).is_err());
        request.push(b'\n');
        assert!(
            matches!(read(&mut request.as_slice()), Ok(Request::Install {format:alcomd_updater::product_update::UpdateFormat::Msi,version,catalog_sha256}) if version=="4.1.0" && catalog_sha256==[17;32])
        );
        let mut object: serde_json::Value =
            serde_json::from_slice(&request).expect("decode installation request");
        object["Install"]["path"] = "other.exe".into();
        assert!(read(&mut format!("{object}\n").as_bytes()).is_err());
        assert!(read(&mut &vec![b' '; LIMIT + 1][..]).is_err());
    }
}
