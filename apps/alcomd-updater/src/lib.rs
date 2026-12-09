//! Verifies complete current-product runtimes and updates.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, ensure};
use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod distribution;
pub mod product_update;

#[cfg(any(target_os = "linux", windows))]
mod command;
#[cfg(any(target_os = "linux", windows))]
pub(crate) use command::run_command;
#[cfg(windows)]
pub(crate) use command::run_command_with_exit_code;
#[cfg(target_os = "linux")]
mod linux_portable;
#[cfg(target_os = "linux")]
pub use linux_portable::{
    PortableCliAction, PortableCliStatus, apply_portable_update, portable_cli,
    resume_portable_update, start_portable, start_portable_cli_if_selected,
};
#[cfg(windows)]
mod windows_installation;
#[cfg(windows)]
pub use windows_installation::{
    ScopeDestinationAction, ScopeSourceAction, WindowsInstallScope, WindowsScopePlanArguments,
    apply_installed_update, apply_machine_update_worker, complete_windows_scope_account,
    coordinate_windows_scope_destination, coordinate_windows_scope_source,
    finish_offline_windows_update, preflight_inno_installation, prepare_offline_windows_update,
    register_installed_core, remove_retired_windows_scope, request_windows_machine_scope_source,
    resume_installed_update, resume_machine_update_worker, stage_installed_update,
    unregister_installed_core, verify_core_installation, verify_installed_machine_uninstall,
    verify_retired_windows_scope_uninstall, windows_install_programs,
    windows_scope_plan_fingerprint, with_windows_desktop_restart,
};

/// Verifies the signature of Core's package before registration or serving.
#[cfg(target_os = "linux")]
pub fn verify_core_installation(executable: &Path) -> anyhow::Result<bool> {
    let Some(core) = alcomd_platform::linux_installation_core(executable)? else {
        return Ok(false);
    };
    let data = alcomd_platform::DataConfig::default();
    let runtime = alcomd_platform::linux_installation_runtime(&core, &data)?;
    let version = env!("CARGO_PKG_VERSION").parse()?;
    if runtime == alcomd_platform::linux_portable_runtime(&data)? {
        distribution::verify_portable_runtime(&runtime, &version)
    } else {
        distribution::verify_installed_release(&runtime, distribution::Target::Linux, &version)
    }
    .context("Linux installed product payload did not verify")?;
    Ok(true)
}

/// Verifies the signature of Core's package before registration or serving.
#[cfg(target_os = "macos")]
pub fn verify_core_installation(executable: &Path) -> anyhow::Result<bool> {
    let Some(core) = alcomd_platform::macos_installation_core(executable)? else {
        return Ok(false);
    };
    let runtime = alcomd_platform::macos_installation_runtime(&core)?;
    let version = env!("CARGO_PKG_VERSION").parse()?;
    let verified =
        distribution::verify_installed_release(&runtime, distribution::Target::MacOs, &version)
            .context("macOS installed product payload did not verify")?;
    let gui_name = alcomd_platform::MACOS_GUI_EXECUTABLE_NAME;
    let gui = runtime
        .ancestors()
        .nth(3)
        .context("macOS bundle needs a Contents directory")?
        .join("MacOS")
        .join(gui_name);
    verified.verify_copy(gui_name, &gui)?;
    Ok(true)
}

const PRODUCT: &str = include_str!("../../../alcomd.product.toml");
const MANIFEST_LIMIT: u64 = 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_ENTRY: u64 = 2 * 1024 * 1024 * 1024;
const MAX_CONTENT: u64 = 4 * MAX_ENTRY;
const MAX_PATH_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
}

#[derive(Debug, Deserialize)]
struct Product {
    identity: ProductIdentity,
    binaries: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct ProductIdentity {
    bundle_identifier: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SignedFile {
    path: String,
    size: u64,
    sha256: String,
}

const RUNTIME_BINARY_ROLES: &[&str] = &[
    "daemon",
    "gui",
    "cli",
    "mcp",
    "extension_host",
    "updater",
    "importer",
];

/// Requires the product release public key embedded by the distribution builder.
fn release_trust() -> anyhow::Result<VerifyingKey> {
    let key = option_env!("ALCOMD_RELEASE_PUBLIC_KEY_HEX")
        .context("release verification trust is unavailable in this build")?;
    Ok(VerifyingKey::from_bytes(&decode_hex(key)?)?)
}

fn verify_files(
    root: &Path,
    files: Vec<SignedFile>,
    mut observed: BTreeSet<String>,
    metadata: [&str; 2],
    inspect: impl Fn(&str, &mut fs::File) -> anyhow::Result<()>,
) -> anyhow::Result<BTreeMap<String, [u8; 32]>> {
    ensure!(
        files.len() <= MAX_FILES && metadata.iter().all(|name| observed.remove(*name)),
        "staged payload has too many files or missing metadata"
    );
    let mut folded_names = metadata
        .map(str::to_ascii_lowercase)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut total = 0_u64;
    let mut digests = BTreeMap::new();
    for entry in files {
        ensure!(valid_relative(&entry.path), "invalid staged payload path");
        ensure!(
            folded_names.insert(entry.path.to_ascii_lowercase()),
            "duplicate staged payload path"
        );
        ensure!(observed.remove(&entry.path), "missing staged payload file");
        check_payload_size(&mut total, entry.size)?;
        let expected = decode_hex(&entry.sha256)?;
        let (mut file, _) = alcomd_platform::open_plain_file(&root.join(&entry.path))?;
        inspect(&entry.path, &mut file)?;
        ensure!(
            hash_exact(file, entry.size)? == expected,
            "staged payload file hash mismatch"
        );
        digests.insert(entry.path, expected);
    }
    ensure!(observed.is_empty(), "unlisted staged payload files");
    Ok(digests)
}

fn check_payload_size(total: &mut u64, size: u64) -> anyhow::Result<()> {
    *total = total
        .checked_add(size)
        .context("staged payload exceeds its size limit")?;
    ensure!(
        size <= MAX_ENTRY && *total <= MAX_CONTENT,
        "staged payload exceeds its size limit"
    );
    Ok(())
}

fn valid_relative(path: &str) -> bool {
    path.len() <= 255
        && path.split('/').count() <= MAX_PATH_DEPTH
        && path.split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && !part.ends_with([' ', '.'])
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b' '))
        })
}

fn collect_files(
    root: &Path,
    directory: &Path,
    depth: usize,
    output: &mut BTreeSet<String>,
    allowed_directories: Option<&[&str]>,
) -> anyhow::Result<()> {
    ensure!(
        depth < MAX_PATH_DEPTH,
        "staged payload exceeds its path depth limit"
    );
    alcomd_platform::resolve_plain_storage_directory(directory)?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)?
            .to_str()
            .context("staged payload path is not Unicode")?;
        #[cfg(windows)]
        let relative = relative.replace('\\', "/");
        #[cfg(not(windows))]
        let relative = relative.to_owned();
        ensure!(valid_relative(&relative), "invalid staged payload path");
        let attributes = entry.file_type()?;
        if attributes.is_dir() {
            ensure!(
                allowed_directories.is_none_or(|dirs| dirs.contains(&relative.as_str())),
                "unexpected staged payload directory"
            );
            collect_files(root, &path, depth + 1, output, allowed_directories)?;
        } else {
            // Reparse points and special files are rejected by the same no-follow check.
            alcomd_platform::open_plain_file(&path)?;
            ensure!(
                output.len() < MAX_FILES + 2 && output.insert(relative),
                "staged payload exceeds its file limit"
            );
        }
    }
    Ok(())
}

pub fn read_limited(path: &Path, limit: u64) -> anyhow::Result<Vec<u8>> {
    let (file, _) = alcomd_platform::open_plain_file(path)?;
    ensure!(
        file.metadata()?.len() <= limit,
        "file exceeds its size limit"
    );
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        u64::try_from(bytes.len())? <= limit,
        "file exceeds its size limit"
    );
    Ok(bytes)
}

pub fn hash_exact(file: fs::File, expected_size: u64) -> anyhow::Result<[u8; 32]> {
    ensure!(file.metadata()?.len() == expected_size, "file size changed");
    let mut digest = Sha256::new();
    let bytes_read = std::io::copy(
        &mut file.take(expected_size.checked_add(1).context("file too large")?),
        &mut HashWriter(&mut digest),
    )?;
    ensure!(bytes_read == expected_size, "file size changed");
    Ok(digest.finalize().into())
}

struct HashWriter<'a>(&'a mut Sha256);

impl Write for HashWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.update(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn decode_hex<const N: usize>(value: &str) -> anyhow::Result<[u8; N]> {
    ensure!(
        value.len() == N * 2 && value.is_ascii(),
        "invalid encoded digest or signature"
    );
    let mut decoded = [0_u8; N];
    for (index, byte) in decoded.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
            .context("invalid encoded digest or signature")?;
    }
    Ok(decoded)
}
