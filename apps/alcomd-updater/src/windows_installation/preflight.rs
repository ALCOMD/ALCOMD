use std::io;

use crate::distribution::{MANIFEST_NAME, format_digest};
use crate::{MANIFEST_LIMIT, read_limited};
use alcomd_platform::{
    WindowsInstallChannel, WindowsInstallConflict, WindowsInstallUiLanguage,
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
    let Some(version) = installed
        .version
        .as_deref()
        .and_then(|value| value.parse::<semver::Version>().ok())
    else {
        return Ok(Some(installed));
    };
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
        windows_machine_installation_root()
    } else {
        windows_current_user_installation_root()
    };
    // The incoming digest is pinned by the installer. It only selects repair.
    // If the package differs or the manifest is missing, the independently
    // verified uninstall entry (or Settings) already belongs to `installed`.
    let same_package = root
        .ok()
        .and_then(|root| {
            resolve_plain_storage_directory(&root.join("runtime").join(version.to_string())).ok()
        })
        .and_then(|(runtime, _)| read_limited(&runtime.join(MANIFEST_NAME), MANIFEST_LIMIT).ok())
        .is_some_and(|manifest| format_digest(&Sha256::digest(manifest)) == incoming_digest);
    Ok((!same_package).then_some(installed))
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
