use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use alcomd_platform::{
    LINUX_DEB_PACKAGE_NAME, LINUX_GUI_EXECUTABLE_NAME, linux_deb_update_runtime,
};
use alcomd_updater::{
    decode_hex,
    distribution::format_digest,
    product_update::{
        InstalledProductUpdater, MAX_ASSET_BYTES, MAX_UPDATE_RESPONSE_BYTES, UpdateFormat,
        UpdateOffer, deb_version, prepare_desktop_update_storage, record_desktop_update_failure,
    },
};
use anyhow::{Context, ensure};

const PKEXEC: &str = "/usr/bin/pkexec";
const APT: &str = "/usr/bin/apt-get";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const FIELDS: &str = "--showformat=${Package}\t${Architecture}\t${Version}";

pub fn handoff(exe: &Path, version: &str, digest: &[u8; 32]) -> anyhow::Result<()> {
    alcomd_platform::require_unprivileged_linux_installation()?;
    ensure!(
        Path::new(PKEXEC).is_file() && Path::new(APT).is_file(),
        "missing system installer"
    );
    let _handoff = Command::new(exe)
        .current_dir("/")
        .args(["finish-deb", version, &format_digest(digest)])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

pub fn finish(version: &str, digest: &str) -> anyhow::Result<()> {
    alcomd_platform::require_unprivileged_linux_installation()?;
    let exe = std::env::current_exe()?;
    let runtime = linux_deb_update_runtime(&exe)?.context("not a system installation")?;
    let result = authorize(&exe, version, digest);
    let recorded = record_desktop_update_failure(result.is_err());
    // Only the original account may restart the desktop.
    let _gui = Command::new(runtime.join(LINUX_GUI_EXECUTABLE_NAME))
        .current_dir("/")
        .spawn()?;
    recorded?;
    result
}

fn offer(body: &[u8], version: &str) -> anyhow::Result<UpdateOffer> {
    InstalledProductUpdater::new(UpdateFormat::Deb, CURRENT)?.staged_offer(body, version)
}

fn authorize(exe: &Path, version: &str, digest: &str) -> anyhow::Result<()> {
    let _core = alcomd_updater::lock_core(true)?;
    let storage = prepare_desktop_update_storage()?;
    let hash = decode_hex::<32>(digest)?;
    let path = storage.join(format!("release-{}.json", format_digest(&hash)));
    let body = super::update_worker::read_catalog(&path, &hash)?;
    let update = offer(&body, version)?;
    let (file, _) = alcomd_platform::open_plain_file(&storage.join(update.asset().name()))?;
    let mut child = Command::new(PKEXEC)
        .current_dir("/")
        .arg("--disable-internal-agent")
        .arg(exe)
        .args(["install-deb", version])
        .stdin(Stdio::piped())
        .spawn()?;
    let transfer = (|| -> anyhow::Result<()> {
        let mut pipe = child.stdin.take().context("missing package pipe")?;
        pipe.write_all(&u32::try_from(body.len())?.to_le_bytes())?;
        pipe.write_all(&body)?;
        io::copy(&mut file.take(MAX_ASSET_BYTES + 1), &mut pipe)?;
        Ok(())
    })();
    ensure!(
        child.wait()?.success(),
        "system installation cancelled or failed"
    );
    transfer
}

fn system(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("LC_ALL", "C")
        .current_dir("/")
        .stdin(Stdio::null());
    cmd
}

fn check(cmd: &mut Command, expected: &str) -> anyhow::Result<()> {
    let out = cmd.output()?;
    ensure!(
        out.status.success() && out.stdout == expected.as_bytes(),
        "unexpected Debian package identity or status"
    );
    Ok(())
}

fn identity(version: &semver::Version) -> String {
    format!("{LINUX_DEB_PACKAGE_NAME}\tamd64\t{}", deb_version(version))
}

fn installed(version: &semver::Version) -> anyhow::Result<()> {
    check(
        system("/usr/bin/dpkg-query")
            .arg("--show")
            .arg(format!("{FIELDS}\t${{Status}}"))
            .arg(LINUX_DEB_PACKAGE_NAME),
        &format!("{}\tinstall ok installed", identity(version)),
    )
}

struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn catalog(input: &mut impl Read) -> anyhow::Result<Vec<u8>> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    ensure!(
        (1..=MAX_UPDATE_RESPONSE_BYTES).contains(&len),
        "invalid catalog length"
    );
    let mut body = vec![0; len];
    input.read_exact(&mut body)?;
    Ok(body)
}

// The privileged process accepts no caller-supplied paths. Revalidate the actual
// root-owned bytes before letting even the package metadata parser see them.
pub fn install(version: &str) -> anyhow::Result<()> {
    linux_deb_update_runtime(&std::env::current_exe()?)?.context("not a system installation")?;
    let cache = alcomd_platform::linux_deb_cache()?;
    let mut input = io::stdin().lock();
    let update = offer(&catalog(&mut input)?, version)?;
    let path = cache.join(format!(
        "{LINUX_DEB_PACKAGE_NAME}-{}.deb",
        uuid::Uuid::new_v4()
    ));
    let mut output = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    let staged = Staged(path);
    io::copy(&mut input.take(MAX_ASSET_BYTES + 1), &mut output)?;
    drop(output);
    update.asset().verify_file(&staged.0)?;
    check(
        system("/usr/bin/dpkg-deb")
            .args(["--show", FIELDS])
            .arg(&staged.0),
        &identity(update.version()),
    )?;
    installed(&CURRENT.parse()?)?;
    // Allow APT's unprivileged acquisition worker to read the verified public asset.
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&staged.0, fs::Permissions::from_mode(0o644))?;
    let status = system(APT)
        .args([
            "-y",
            "--no-remove",
            "--only-upgrade",
            "--no-install-recommends",
            "-o",
            "DPkg::Lock::Timeout=10",
            "install",
        ])
        .arg(&staged.0)
        .status()?;
    ensure!(status.success(), "APT failed");
    installed(update.version())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_catalog_leaves_package_on_pipe() {
        for bytes in [0u32, MAX_UPDATE_RESPONSE_BYTES as u32 + 1, 12] {
            assert!(catalog(&mut bytes.to_le_bytes().as_slice()).is_err());
        }
        let mut input = &b"\x02\0\0\0{}payload"[..];
        assert_eq!(catalog(&mut input).expect("valid header"), b"{}");
        assert_eq!(input, b"payload");
    }
}
