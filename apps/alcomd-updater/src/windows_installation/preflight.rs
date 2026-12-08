use std::io::{self, Read};

use crate::distribution::{MANIFEST_NAME, Target, format_digest, verify_installed_release};
use alcomd_platform::{
    WindowsInstallChannel, WindowsInstallConflict, WindowsInstallUiLanguage, open_plain_file,
    resolve_plain_storage_directory, windows_check_install_conflicts,
    windows_current_user_installation_root, windows_inno_installation,
    windows_machine_installation_root, windows_show_install_conflict_and_wait,
};
use sha2::{Digest, Sha256};

/// Preflights an ordinary Inno package before it reserves its target.
pub fn preflight_inno_installation(
    machine: bool,
    incoming_digest: &str,
    interactive: Option<WindowsInstallUiLanguage>,
) -> io::Result<()> {
    if incoming_digest.len() != 64
        || !incoming_digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid Inno payload digest",
        ));
    }
    let collect = || {
        let mut conflicts =
            windows_check_install_conflicts(WindowsInstallChannel::Inno, Some(machine))?;
        let incoming = numeric_release(env!("CARGO_PKG_VERSION"));
        if let Some(version) = conflicts
            .iter()
            .filter_map(|entry| entry.version.as_deref())
            .find(|version| numeric_release(version) > incoming)
        {
            return Err(downgrade_blocked(version));
        }
        conflicts.extend(same_scope_conflict(machine, incoming_digest)?);
        Ok::<_, io::Error>(conflicts)
    };
    let conflicts = collect().inspect_err(|error| {
        if error.kind() != io::ErrorKind::Unsupported
            && let Some(language) = interactive
        {
            let _ = windows_show_install_conflict_and_wait(&[], language);
        }
    })?;
    if conflicts.is_empty() {
        return Ok(());
    }
    if let Some(language) = interactive
        && windows_show_install_conflict_and_wait(&conflicts, language)?
        && collect()?.is_empty()
    {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "ALCOMD_INSTALL_CONFLICT: remove the incompatible installation first",
    ))
}

fn same_scope_conflict(
    machine: bool,
    incoming_digest: &str,
) -> io::Result<Option<WindowsInstallConflict>> {
    let Some(installed) = windows_inno_installation(machine)? else {
        return Ok(None);
    };
    let version = installed
        .version
        .as_deref()
        .and_then(|value| value.parse().ok())
        .ok_or_else(unverified_installation)?;
    let verify =
        |runtime: &std::path::Path| verify_installed_release(runtime, Target::Windows, &version);
    let incoming = env!("CARGO_PKG_VERSION")
        .parse()
        .map_err(|_| unverified_installation())?;
    match version.cmp_precedence(&incoming) {
        std::cmp::Ordering::Greater => {
            return Err(downgrade_blocked(&version.to_string()));
        }
        std::cmp::Ordering::Less => return Ok(None),
        std::cmp::Ordering::Equal => {}
    }
    let root = if machine {
        windows_machine_installation_root()?
    } else {
        windows_current_user_installation_root()?
    };
    let (runtime, _) =
        resolve_plain_storage_directory(&root.join("runtime").join(version.to_string()))?;
    let (manifest, _) = open_plain_file(&runtime.join(MANIFEST_NAME))?;
    let mut bytes = Vec::new();
    // The installer already pins the exact candidate manifest. Preserve repair
    // even if executable files from that manifest are missing.
    const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
    manifest
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(unverified_installation());
    }
    let observed = Sha256::digest(&bytes);
    if format_digest(&observed) == incoming_digest {
        return Ok(None);
    }
    let verified = verify(&runtime).map_err(|_| unverified_installation())?;
    if verified.manifest_sha256 != <[u8; 32]>::from(observed) {
        return Err(unverified_installation());
    }
    Ok(Some(installed))
}

fn numeric_release(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split(['-', '+']).next()?.split('.');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn downgrade_blocked(installed: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "ALCOMD_DOWNGRADE_BLOCKED: {installed} to {}",
            env!("CARGO_PKG_VERSION")
        ),
    )
}

fn unverified_installation() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "ALCOMD_INSTALL_INVENTORY_UNAVAILABLE: installed Inno payload could not be verified",
    )
}
