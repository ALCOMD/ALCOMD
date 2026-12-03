use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zip::{CompressionMethod, ZipArchive};

const MANIFEST_PATH: &str = "alcomd-extension.toml";
const SIGNATURE_PATH: &str = "META-INF/alcomd-signature-v1.json";
const COMPONENT_PATH: &str = "component/extension.wasm";
const MAX_ARCHIVE_BYTES: u64 = 67_108_864;
const MAX_ENTRIES: usize = 1_024;
const MAX_RESOURCE_ENTRIES: usize = 256;
const MAX_ENTRY_BYTES: u64 = 33_554_432;
const MAX_TOTAL_BYTES: u64 = 134_217_728;
const MAX_MANIFEST_BYTES: u64 = 65_536;
const MAX_SIGNATURE_BYTES: u64 = 8_192;
const MAX_PATH_DEPTH: usize = 16;
const MAX_PATH_BYTES: usize = 512;
const MAX_EXPANSION_RATIO: u64 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageErrorCode {
    Io,
    InvalidArchive,
    ArchiveLimitExceeded,
    UnsafePath,
    PathCollision,
    UnsupportedEntry,
    ManifestInvalid,
    SignatureInvalid,
}

#[derive(Debug)]
pub struct PackageError {
    code: PackageErrorCode,
    context: alcomd_application::TechnicalErrorContext,
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "extension package rejected: {:?}", self.code)?;
        if let Some(path) = self.context.path.as_deref() {
            write!(f, " at {path}")?;
        }
        Ok(())
    }
}
impl std::error::Error for PackageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context.source_error()
    }
}
impl PackageError {
    fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.context = self.context.with_source(source);
        self
    }
    fn with_path(mut self, path: impl Into<String>) -> Self {
        self.context = self.context.with_path(path);
        self
    }

    #[must_use]
    pub const fn code(&self) -> PackageErrorCode {
        self.code
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExtensionManifest {
    pub installation_terms: Option<alcomd_application::ExtensionInstallationTerms>,
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub publisher_name: String,
    pub publisher_key_fingerprint: String,
    pub license: String,
    pub entrypoints: ManifestEntrypoints,
    pub ui: Option<ManifestUi>,
    pub mcp: Option<ManifestMcp>,
    pub cli: Option<ManifestCli>,
    pub resources: Option<ManifestResources>,
    pub interfaces: ManifestRequirements,
    pub permissions: ManifestRequirements,
    #[serde(default)]
    pub local_ipc_targets: BTreeMap<String, alcomd_application::LocalIpcTarget>,
}

impl ExtensionManifest {
    pub fn host_resources(&self) -> bool {
        self.interfaces
            .required
            .iter()
            .chain(&self.interfaces.optional)
            .any(|interface| interface == "alcomd:extension/host-resources@1.0.0")
    }

    pub fn background_integration(&self) -> alcomd_application::ExtensionBackgroundIntegration {
        alcomd_application::ExtensionBackgroundIntegration {
            enabled: alcomd_application::BACKGROUND_INTEGRATION_INTERFACES
                .iter()
                .all(|&interface| {
                    self.interfaces
                        .required
                        .iter()
                        .any(|value| value == interface)
                }),
            local_ipc_targets: self.local_ipc_targets.clone(),
            host_resources: self.host_resources(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestEntrypoints {
    pub component: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestMcp {
    pub tools: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestCli {
    pub commands: String,
}

pub const RESOURCES_PATH: &str = "component/resources.json";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestResources {
    pub catalog: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExtensionResourceCatalog {
    pub repositories: Vec<ResourceRepository>,
    pub templates: Vec<ResourceTemplate>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResourceRepository {
    pub key: String,
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResourceTemplate {
    pub key: String,
    pub archive: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestUi {
    pub protocol: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManifestRequirements {
    pub required: Vec<String>,
    pub optional: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedExtensionPackage {
    pub manifest: ExtensionManifest,
    pub resources: ExtensionResourceCatalog,
    pub resource_archives: BTreeMap<String, Vec<u8>>,
    pub mcp_tools: Vec<alcomd_application::ToolDeclaration>,
    pub cli_commands: Vec<alcomd_application::ToolDeclaration>,
    pub component_bytes: Vec<u8>,
    pub package_digest: [u8; 32],
    pub manifest_digest: [u8; 32],
    pub component_digest: [u8; 32],
    pub publisher_fingerprint: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SignatureEnvelope {
    format_version: u32,
    algorithm: String,
    package_digest: String,
    public_key: String,
    publisher_fingerprint: String,
    signature: String,
}

#[derive(Clone, Debug)]
struct EntryPlan {
    index: usize,
    path: String,
    size: u64,
}

pub fn inspect_extension_package(path: &Path) -> Result<VerifiedExtensionPackage, PackageError> {
    inspect_archive(open_archive(path)?, path)
}

/// Verify distribution evidence and the extension signature over the same archive bytes.
pub fn inspect_extension_package_with_archive_digest(
    path: &Path,
    expected_archive_sha256: &str,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let mut bytes = Vec::new();
    open_archive(path)?
        .take(MAX_ARCHIVE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    if hex(&Sha256::digest(&bytes)) != expected_archive_sha256 {
        return Err(error(PackageErrorCode::SignatureInvalid));
    }
    inspect_archive(std::io::Cursor::new(bytes), path)
}

fn open_archive(path: &Path) -> Result<File, PackageError> {
    let metadata = std::fs::metadata(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_ARCHIVE_BYTES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    File::open(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })
}

fn inspect_archive(
    reader: impl Read + Seek,
    path: &Path,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let mut archive = ZipArchive::new(reader).map_err(|cause| {
        error(PackageErrorCode::InvalidArchive)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    let plans = preflight(&mut archive)?;
    let manifest_bytes = read_named(&mut archive, &plans, MANIFEST_PATH, MAX_MANIFEST_BYTES)?;
    let signature_bytes = read_named(&mut archive, &plans, SIGNATURE_PATH, MAX_SIGNATURE_BYTES)?;
    let manifest = parse_manifest(&manifest_bytes)?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();
    let component_bytes = read_named(&mut archive, &plans, COMPONENT_PATH, MAX_ENTRY_BYTES)?;
    let component_digest = Sha256::digest(&component_bytes).into();
    let mut captured = BTreeMap::from([
        (MANIFEST_PATH.to_owned(), manifest_bytes),
        (COMPONENT_PATH.to_owned(), component_bytes.clone()),
    ]);
    let resources = capture_resource_files(&manifest, &mut captured, |path, limit| {
        read_named(&mut archive, &plans, path, limit)
    })?;
    if manifest.host_resources() {
        for entry in plans
            .iter()
            .filter(|entry| valid_resource_archive_path(&entry.path))
        {
            capture_file(
                &mut captured,
                &entry.path,
                MAX_ENTRY_BYTES,
                |path, limit| read_named(&mut archive, &plans, path, limit),
            )?;
        }
    }
    let package_digest = canonical_digest(&mut archive, &plans, &captured)?;
    let envelope: SignatureEnvelope =
        serde_json::from_slice(&signature_bytes).map_err(|cause| {
            error(PackageErrorCode::SignatureInvalid)
                .with_source(cause)
                .with_path(path.display().to_string())
        })?;
    verify_signature(&manifest, package_digest, &envelope)?;
    let declarations = read_entry_declarations(&manifest, |path| {
        read_named(
            &mut archive,
            &plans,
            path,
            alcomd_application::MCP_TOOLS_BYTES as u64,
        )
    })?;
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archives: resource_archives(captured),
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        component_bytes,
        package_digest,
        manifest_digest,
        component_digest,
        publisher_fingerprint: envelope.publisher_fingerprint,
    })
}

pub fn extract_extension_package(
    source: &Path,
    destination: &Path,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let verified = inspect_extension_package(source)?;
    if destination.exists() {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    std::fs::create_dir(destination)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    let result = extract_into(source, destination);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(destination);
    }
    result.map(|()| verified)
}

pub fn inspect_extension_directory(root: &Path) -> Result<VerifiedExtensionPackage, PackageError> {
    let mut files = BTreeMap::new();
    collect_directory(root, root, 0, &mut files)?;
    if files.len() > MAX_ENTRIES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let manifest_bytes = read_bounded_file(
        files
            .get(MANIFEST_PATH)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?,
        MAX_MANIFEST_BYTES,
    )?;
    let signature_bytes = read_bounded_file(
        files
            .get(SIGNATURE_PATH)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?,
        MAX_SIGNATURE_BYTES,
    )?;
    let component_bytes = read_bounded_file(
        files
            .get(COMPONENT_PATH)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?,
        MAX_ENTRY_BYTES,
    )?;
    let manifest = parse_manifest(&manifest_bytes)?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();
    let mut captured = BTreeMap::from([
        (MANIFEST_PATH.to_owned(), manifest_bytes),
        (COMPONENT_PATH.to_owned(), component_bytes.clone()),
    ]);
    let resources = capture_resource_files(&manifest, &mut captured, |path, limit| {
        read_bounded_file(
            files
                .get(path)
                .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))?,
            limit,
        )
    })?;
    if manifest.host_resources() {
        for (path, source) in files
            .iter()
            .filter(|(path, _)| valid_resource_archive_path(path))
        {
            capture_file(&mut captured, path, MAX_ENTRY_BYTES, |_, limit| {
                read_bounded_file(source, limit)
            })?;
        }
    }
    let package_digest = directory_digest(&files, &captured)?;
    let envelope: SignatureEnvelope =
        serde_json::from_slice(&signature_bytes).map_err(|cause| {
            error(PackageErrorCode::SignatureInvalid)
                .with_source(cause)
                .with_path(root.display().to_string())
        })?;
    verify_signature(&manifest, package_digest, &envelope)?;
    let declarations = read_entry_declarations(&manifest, |path| {
        read_bounded_file(
            files
                .get(path)
                .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))?,
            alcomd_application::MCP_TOOLS_BYTES as u64,
        )
    })?;
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archives: resource_archives(captured),
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        component_bytes: component_bytes.clone(),
        package_digest,
        manifest_digest,
        component_digest: Sha256::digest(&component_bytes).into(),
        publisher_fingerprint: envelope.publisher_fingerprint,
    })
}

fn collect_directory(
    root: &Path,
    directory: &Path,
    depth: usize,
    files: &mut BTreeMap<String, PathBuf>,
) -> Result<(), PackageError> {
    if depth > MAX_PATH_DEPTH {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let entries = std::fs::read_dir(directory)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    for entry in entries {
        let entry = entry.map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        if metadata.file_type().is_symlink() {
            return Err(error(PackageErrorCode::UnsupportedEntry));
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|cause| error(PackageErrorCode::UnsafePath).with_source(cause))?
            .components()
            .map(|component| {
                component
                    .as_os_str()
                    .to_str()
                    .ok_or_else(|| error(PackageErrorCode::UnsafePath))
            })
            .collect::<Result<Vec<_>, _>>()?
            .join("/");
        let (normalized, collision) = normalize_path(&relative)?;
        if normalized != relative || files.keys().any(|path| collision_key(path) == collision) {
            return Err(error(PackageErrorCode::PathCollision));
        }
        validate_allowed_root(&normalized, metadata.is_dir())?;
        if metadata.is_dir() {
            collect_directory(root, &entry.path(), depth + 1, files)?;
        } else if metadata.is_file() {
            if metadata.len() > MAX_ENTRY_BYTES || files.len() >= MAX_ENTRIES {
                return Err(error(PackageErrorCode::ArchiveLimitExceeded));
            }
            files.insert(normalized, entry.path());
        } else {
            return Err(error(PackageErrorCode::UnsupportedEntry));
        }
    }
    Ok(())
}

fn collision_key(path: &str) -> String {
    path.chars().flat_map(char::to_lowercase).collect()
}

fn read_bounded_file(path: &Path, maximum: u64) -> Result<Vec<u8>, PackageError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > maximum {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let io_error = |cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    };
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io_error)?
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > maximum {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    Ok(bytes)
}

fn directory_digest(
    files: &BTreeMap<String, PathBuf>,
    captured: &BTreeMap<String, Vec<u8>>,
) -> Result<[u8; 32], PackageError> {
    let mut digest = Sha256::new();
    digest.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    for (path, source) in files {
        if path == SIGNATURE_PATH {
            continue;
        }
        let retained = captured.get(path);
        let size = if let Some(bytes) = retained {
            bytes.len() as u64
        } else {
            std::fs::metadata(source)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?
                .len()
        };
        total = total
            .checked_add(size)
            .filter(|value| *value <= MAX_TOTAL_BYTES)
            .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
        digest.update(
            u32::try_from(path.len())
                .map_err(|cause| error(PackageErrorCode::ArchiveLimitExceeded).with_source(cause))?
                .to_le_bytes(),
        );
        digest.update(path.as_bytes());
        digest.update(size.to_le_bytes());
        if let Some(bytes) = retained {
            digest.update(bytes);
            continue;
        }
        let mut file =
            File::open(source).map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        let mut read = 0_u64;
        loop {
            let count = file
                .read(&mut buffer)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
            if count == 0 {
                break;
            }
            read = read
                .checked_add(u64::try_from(count).unwrap_or(u64::MAX))
                .filter(|value| *value <= size)
                .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
            digest.update(&buffer[..count]);
        }
        if read != size {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
    }
    Ok(digest.finalize().into())
}

fn extract_into(source: &Path, destination: &Path) -> Result<(), PackageError> {
    let file =
        File::open(source).map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
    let plans = preflight(&mut archive)?;
    let mut buffer = [0_u8; 64 * 1024];
    for plan in plans {
        let target = safe_target(destination, &plan.path)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        }
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        let mut entry = archive
            .by_index(plan.index)
            .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
        let mut written = 0_u64;
        loop {
            let count = entry
                .read(&mut buffer)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
            if count == 0 {
                break;
            }
            written = written
                .checked_add(u64::try_from(count).unwrap_or(u64::MAX))
                .filter(|value| *value <= plan.size)
                .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
            output
                .write_all(&buffer[..count])
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        }
        if written != plan.size {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
        output
            .sync_all()
            .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    }
    alcomd_platform::sync_directory(destination)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))
}

fn safe_target(root: &Path, relative: &str) -> Result<PathBuf, PackageError> {
    let mut target = root.to_path_buf();
    for segment in relative.split('/') {
        target.push(segment);
    }
    if !target.starts_with(root) {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    Ok(target)
}

fn preflight<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Vec<EntryPlan>, PackageError> {
    if archive.is_empty() || archive.len() > MAX_ENTRIES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let mut plans = Vec::with_capacity(archive.len());
    let mut paths = BTreeMap::<String, bool>::new();
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
        if entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(error(PackageErrorCode::UnsupportedEntry));
        }
        // DOS mode projection ignores the encoded Unix type in ZIP 9. Preserve
        // rejection of declared links and special files as well as interpreted types.
        for mode in [Some(entry.external_attributes() >> 16), entry.unix_mode()]
            .into_iter()
            .flatten()
        {
            let kind = mode & 0o170000;
            if !matches!(kind, 0 | 0o040000 | 0o100000) {
                return Err(error(PackageErrorCode::UnsupportedEntry));
            }
        }
        let raw = std::str::from_utf8(entry.name_raw())
            .map_err(|cause| error(PackageErrorCode::UnsafePath).with_source(cause))?;
        let decoded_name = entry
            .name()
            .map_err(|cause| error(PackageErrorCode::UnsafePath).with_source(cause))?;
        if raw != decoded_name.as_ref() {
            return Err(error(PackageErrorCode::UnsafePath));
        }
        let (path, collision) = normalize_path(raw)?;
        let directory = entry.is_dir();
        validate_collision(&path, &collision, directory, &paths)?;
        if paths.insert(collision, directory).is_some() {
            return Err(error(PackageErrorCode::PathCollision));
        }
        validate_allowed_root(&path, directory)?;
        let size = entry.size();
        let compressed = entry.compressed_size();
        if size > MAX_ENTRY_BYTES
            || (size > 0
                && (compressed == 0 || size > compressed.saturating_mul(MAX_EXPANSION_RATIO)))
        {
            return Err(error(PackageErrorCode::ArchiveLimitExceeded));
        }
        total = total
            .checked_add(size)
            .filter(|value| *value <= MAX_TOTAL_BYTES)
            .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
        if !directory {
            plans.push(EntryPlan { index, path, size });
        }
    }
    for required in [MANIFEST_PATH, SIGNATURE_PATH, COMPONENT_PATH] {
        if plans.iter().filter(|entry| entry.path == required).count() != 1 {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
    }
    Ok(plans)
}

fn normalize_path(raw: &str) -> Result<(String, String), PackageError> {
    if raw.is_empty()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\\')
        || raw.bytes().any(|byte| byte == 0 || byte.is_ascii_control())
    {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    let trimmed = raw.strip_suffix('/').unwrap_or(raw);
    let segments = trimmed.split('/').collect::<Vec<_>>();
    if trimmed.is_empty()
        || segments.len() > MAX_PATH_DEPTH
        || segments.iter().any(|segment| {
            segment.is_empty()
                || matches!(*segment, "." | "..")
                || segment.contains(':')
                || segment.ends_with('.')
                || segment.ends_with(' ')
        })
    {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    let normalized = segments
        .iter()
        .map(|segment| segment.nfc().collect::<String>())
        .collect::<Vec<_>>()
        .join("/");
    if normalized.len() > MAX_PATH_BYTES || is_windows_device_name(&segments) {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    let collision = normalized
        .chars()
        .flat_map(char::to_lowercase)
        .collect::<String>();
    Ok((normalized, collision))
}

fn is_windows_device_name(segments: &[&str]) -> bool {
    segments.iter().any(|segment| {
        let stem = segment
            .split('.')
            .next()
            .unwrap_or(segment)
            .to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|suffix| {
                    suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9')
                })
    })
}

fn validate_allowed_root(path: &str, directory: bool) -> Result<(), PackageError> {
    if (directory && matches!(path, "META-INF" | "component"))
        || path == MANIFEST_PATH
        || path == SIGNATURE_PATH
        || path.starts_with("META-INF/")
        || path.starts_with("component/")
    {
        Ok(())
    } else {
        Err(error(PackageErrorCode::UnsafePath))
    }
}

fn validate_collision(
    path: &str,
    collision: &str,
    directory: bool,
    paths: &BTreeMap<String, bool>,
) -> Result<(), PackageError> {
    if paths.contains_key(collision) {
        return Err(error(PackageErrorCode::PathCollision));
    }
    let mut prefix = String::new();
    let segments = collision.split('/').collect::<Vec<_>>();
    for segment in segments.iter().take(segments.len().saturating_sub(1)) {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(segment);
        if paths.get(&prefix) == Some(&false) {
            return Err(error(PackageErrorCode::PathCollision));
        }
    }
    if !directory {
        let child_prefix = format!("{collision}/");
        if paths
            .keys()
            .any(|existing| existing.starts_with(&child_prefix))
        {
            return Err(error(PackageErrorCode::PathCollision));
        }
    }
    let _ = path;
    Ok(())
}

fn read_named<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    plans: &[EntryPlan],
    name: &str,
    maximum: u64,
) -> Result<Vec<u8>, PackageError> {
    let plan = plans
        .iter()
        .find(|entry| entry.path == name)
        .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?;
    if plan.size > maximum {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let entry = archive
        .by_index(plan.index)
        .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
    let mut bytes = Vec::with_capacity(
        usize::try_from(plan.size)
            .map_err(|cause| error(PackageErrorCode::ArchiveLimitExceeded).with_source(cause))?,
    );
    entry
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    if u64::try_from(bytes.len()).ok() != Some(plan.size) {
        return Err(error(PackageErrorCode::InvalidArchive));
    }
    Ok(bytes)
}

fn canonical_digest<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    plans: &[EntryPlan],
    captured: &BTreeMap<String, Vec<u8>>,
) -> Result<[u8; 32], PackageError> {
    let mut sorted = plans
        .iter()
        .filter(|entry| entry.path != SIGNATURE_PATH)
        .collect::<Vec<_>>();
    sorted.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    let mut digest = Sha256::new();
    digest.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
    let mut buffer = [0_u8; 64 * 1024];
    for plan in sorted {
        digest.update(
            u32::try_from(plan.path.len())
                .map_err(|cause| error(PackageErrorCode::ArchiveLimitExceeded).with_source(cause))?
                .to_le_bytes(),
        );
        digest.update(plan.path.as_bytes());
        digest.update(plan.size.to_le_bytes());
        if let Some(bytes) = captured.get(&plan.path) {
            if bytes.len() as u64 != plan.size {
                return Err(error(PackageErrorCode::InvalidArchive));
            }
            digest.update(bytes);
            continue;
        }
        let mut entry = archive
            .by_index(plan.index)
            .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
        let mut read = 0_u64;
        loop {
            let count = entry
                .read(&mut buffer)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
            if count == 0 {
                break;
            }
            read = read
                .checked_add(u64::try_from(count).unwrap_or(u64::MAX))
                .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
            if read > plan.size {
                return Err(error(PackageErrorCode::InvalidArchive));
            }
            digest.update(&buffer[..count]);
        }
        if read != plan.size {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
    }
    Ok(digest.finalize().into())
}

fn parse_manifest(bytes: &[u8]) -> Result<ExtensionManifest, PackageError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))?;
    if text.starts_with('\u{feff}') || text.bytes().any(|byte| byte == 0) {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    let manifest: ExtensionManifest = toml::from_str(text)
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))?;
    use alcomd_application::{
        BACKGROUND_INTEGRATION_INTERFACES, LOCAL_IPC_PERMISSION, UNITY_SESSION_PERMISSION,
    };
    let integration_count = manifest
        .interfaces
        .required
        .iter()
        .filter(|id| BACKGROUND_INTEGRATION_INTERFACES.contains(&id.as_str()))
        .count();
    let declares_targets = manifest
        .permissions
        .optional
        .iter()
        .any(|name| name == LOCAL_IPC_PERMISSION);
    let declares_activation_permissions =
        ["background.run", "projects.read", UNITY_SESSION_PERMISSION]
            .iter()
            .all(|permission| {
                manifest
                    .permissions
                    .required
                    .iter()
                    .chain(&manifest.permissions.optional)
                    .any(|name| name == permission)
            });
    if manifest.schema != 1
        || manifest.api != 1
        || !valid_extension_id(&manifest.id)
        || Version::parse(&manifest.version).is_err()
        || manifest.name.is_empty()
        || manifest.name.len() > 120
        || manifest.publisher_name.is_empty()
        || manifest.publisher_name.len() > 120
        || manifest.license.is_empty()
        || manifest.license.len() > 128
        || manifest.entrypoints.component != COMPONENT_PATH
        || manifest
            .resources
            .as_ref()
            .is_some_and(|item| item.catalog != RESOURCES_PATH)
        || manifest
            .ui
            .as_ref()
            .is_some_and(|ui| ui.protocol != "portable-v1")
        || manifest
            .installation_terms
            .as_ref()
            .is_some_and(|terms| !terms.valid())
        || !valid_fingerprint(&manifest.publisher_key_fingerprint)
        || !valid_requirements(&manifest.interfaces, 32, valid_interface)
        || !valid_requirements(&manifest.permissions, 64, valid_permission)
        || (integration_count != 0 && integration_count != BACKGROUND_INTEGRATION_INTERFACES.len())
        || manifest
            .interfaces
            .optional
            .iter()
            .any(|id| BACKGROUND_INTEGRATION_INTERFACES.contains(&id.as_str()))
        || manifest
            .permissions
            .required
            .iter()
            .any(|name| name == LOCAL_IPC_PERMISSION)
        || declares_targets == manifest.local_ipc_targets.is_empty()
        || (declares_targets && !declares_activation_permissions)
        || manifest.local_ipc_targets.len() > 8
        || manifest
            .local_ipc_targets
            .iter()
            .any(|(id, target)| integration_count == 0 || !target.valid(id))
    {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    Ok(manifest)
}

fn resource_archives(mut captured: BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    captured.retain(|path, _| path.starts_with("component/templates/"));
    captured
}

fn capture_resource_files(
    manifest: &ExtensionManifest,
    captured: &mut BTreeMap<String, Vec<u8>>,
    mut read: impl FnMut(&str, u64) -> Result<Vec<u8>, PackageError>,
) -> Result<ExtensionResourceCatalog, PackageError> {
    if manifest.resources.is_none() {
        return Ok(ExtensionResourceCatalog::default());
    }
    let invalid = || error(PackageErrorCode::ManifestInvalid);
    capture_file(captured, RESOURCES_PATH, MAX_MANIFEST_BYTES, &mut read)?;
    let mut catalog: ExtensionResourceCatalog = serde_json::from_slice(&captured[RESOURCES_PATH])
        .map_err(|cause| invalid().with_source(cause))?;
    if catalog.repositories.len() > MAX_RESOURCE_ENTRIES
        || catalog.templates.len() > MAX_RESOURCE_ENTRIES
    {
        return Err(invalid());
    }
    let mut keys = std::collections::HashSet::new();
    for repository in &mut catalog.repositories {
        if !alcomd_application::valid_extension_resource_key(&repository.key)
            || !keys.insert(repository.key.as_str())
        {
            return Err(invalid());
        }
        repository.url = alcomd_application::canonical_extension_repository_url(&repository.url)
            .ok_or_else(invalid)?;
    }
    keys.clear();
    for template in &catalog.templates {
        if !alcomd_application::valid_extension_resource_key(&template.key)
            || !keys.insert(template.key.as_str())
            || !valid_resource_archive_path(&template.archive)
        {
            return Err(invalid());
        }
        capture_file(captured, &template.archive, MAX_ENTRY_BYTES, &mut read)?;
    }
    Ok(catalog)
}

fn capture_file(
    files: &mut BTreeMap<String, Vec<u8>>,
    path: &str,
    maximum: u64,
    read: impl FnOnce(&str, u64) -> Result<Vec<u8>, PackageError>,
) -> Result<(), PackageError> {
    if !files.contains_key(path) {
        let retained: u64 = files.values().map(|bytes| bytes.len() as u64).sum();
        let limit = maximum.min(MAX_TOTAL_BYTES.saturating_sub(retained));
        files.insert(path.to_owned(), read(path, limit)?);
    }
    Ok(())
}

pub fn valid_resource_archive_path(path: &str) -> bool {
    path.strip_prefix("component/templates/")
        .and_then(|filename| filename.strip_suffix(".alcomdtemplate"))
        .is_some_and(alcomd_application::valid_extension_resource_key)
}

pub fn open_verified_ordinary_archive(
    directory: &Path,
    package_digest: &[u8; 32],
    archive: &str,
) -> Result<Vec<u8>, PackageError> {
    if !valid_resource_archive_path(archive) {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    let mut package = inspect_extension_directory(directory)?;
    if &package.package_digest != package_digest || !package.manifest.host_resources() {
        return Err(error(PackageErrorCode::SignatureInvalid));
    }
    package
        .resource_archives
        .remove(archive)
        .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))
}

pub fn valid_extension_id(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

fn valid_requirements(
    values: &ManifestRequirements,
    maximum: usize,
    validate: fn(&str) -> bool,
) -> bool {
    for list in [&values.required, &values.optional] {
        if list.len() > maximum
            || !list.windows(2).all(|pair| pair[0] < pair[1])
            || !list.iter().all(|value| validate(value))
        {
            return false;
        }
    }
    values
        .required
        .iter()
        .all(|value| !values.optional.contains(value))
}

fn valid_interface(value: &str) -> bool {
    value.len() <= 128
        && value.contains(':')
        && value.contains('/')
        && value.rsplit_once('@').is_some_and(|(_, version)| {
            Version::parse(version).is_ok() && version.split('.').count() == 3
        })
}

fn valid_permission(value: &str) -> bool {
    (3..=128).contains(&value.len())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
}

fn verify_signature(
    manifest: &ExtensionManifest,
    package_digest: [u8; 32],
    envelope: &SignatureEnvelope,
) -> Result<(), PackageError> {
    if envelope.format_version != 1
        || envelope.algorithm != "ed25519"
        || envelope.package_digest != hex(&package_digest)
        || envelope.publisher_fingerprint != manifest.publisher_key_fingerprint
        || !valid_fingerprint(&envelope.publisher_fingerprint)
    {
        return Err(error(PackageErrorCode::SignatureInvalid));
    }
    let public_key: [u8; 32] = decode_hex(&envelope.public_key)?;
    let signature: [u8; 64] = decode_hex(&envelope.signature)?;
    let expected_fingerprint = format!("ed25519-sha256:{}", hex(&Sha256::digest(public_key)));
    if envelope.publisher_fingerprint != expected_fingerprint {
        return Err(error(PackageErrorCode::SignatureInvalid));
    }
    let key = VerifyingKey::from_bytes(&public_key)
        .map_err(|cause| error(PackageErrorCode::SignatureInvalid).with_source(cause))?;
    let signature = Signature::from_bytes(&signature);
    let mut message = Vec::with_capacity(29 + package_digest.len());
    message.extend_from_slice(b"ALCOMD-EXT-SIGNATURE-V1\0");
    message.extend_from_slice(&package_digest);
    key.verify_strict(&message, &signature)
        .map_err(|cause| error(PackageErrorCode::SignatureInvalid).with_source(cause))
}

pub(crate) fn valid_fingerprint(value: &str) -> bool {
    value.len() == 79
        && value.strip_prefix("ed25519-sha256:").is_some_and(|hex| {
            hex.bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
}

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], PackageError> {
    if value.len() != N * 2 {
        return Err(error(PackageErrorCode::SignatureInvalid));
    }
    let mut output = [0_u8; N];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        let pair = std::str::from_utf8(pair)
            .map_err(|cause| error(PackageErrorCode::SignatureInvalid).with_source(cause))?;
        output[index] = u8::from_str_radix(pair, 16)
            .map_err(|cause| error(PackageErrorCode::SignatureInvalid).with_source(cause))?;
    }
    Ok(output)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[(byte >> 4) as usize]));
        output.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    output
}

fn error(code: PackageErrorCode) -> PackageError {
    PackageError {
        code,
        context: alcomd_application::TechnicalErrorContext::default(),
    }
}

struct EntryDeclarations {
    tools: Vec<alcomd_application::ToolDeclaration>,
    commands: Vec<alcomd_application::ToolDeclaration>,
}
fn read_entry_declarations(
    manifest: &ExtensionManifest,
    mut read: impl FnMut(&str) -> Result<Vec<u8>, PackageError>,
) -> Result<EntryDeclarations, PackageError> {
    use alcomd_application::{
        CLI_COMMANDS_PATH, CliCommandDeclarations, MCP_TOOLS_PATH, ToolDeclarations,
    };
    let invalid = || error(PackageErrorCode::ManifestInvalid);
    let tools = if let Some(mcp) = &manifest.mcp {
        if mcp.tools != MCP_TOOLS_PATH {
            return Err(invalid());
        }
        ToolDeclarations::parse(&read(MCP_TOOLS_PATH)?).map_err(|_| invalid())?
    } else {
        Vec::new()
    };
    let commands = if let Some(cli) = &manifest.cli {
        if cli.commands != CLI_COMMANDS_PATH {
            return Err(invalid());
        }
        CliCommandDeclarations::parse(&read(CLI_COMMANDS_PATH)?).map_err(|_| invalid())?
    } else {
        Vec::new()
    };
    for tool in tools.iter().chain(&commands) {
        for permission in tool.permissions() {
            if !manifest
                .permissions
                .required
                .iter()
                .chain(&manifest.permissions.optional)
                .any(|p| p == &permission)
            {
                return Err(invalid());
            }
        }
    }
    Ok(EntryDeclarations { tools, commands })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use zip::write::SimpleFileOptions;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temporary_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "alcomd-m6-extension-{name}-{}-{}",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn canonical_for(entries: &[(&str, &[u8])]) -> [u8; 32] {
        let mut entries = entries.to_vec();
        entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        let mut digest = Sha256::new();
        digest.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
        for (path, content) in entries {
            digest.update(
                u32::try_from(path.len())
                    .expect("path length")
                    .to_le_bytes(),
            );
            digest.update(path.as_bytes());
            digest.update(
                u64::try_from(content.len())
                    .expect("content length")
                    .to_le_bytes(),
            );
            digest.update(content);
        }
        digest.finalize().into()
    }

    fn signed_package(extra: &[(&str, &[u8])], fingerprint_override: Option<&str>) -> PathBuf {
        signed_package_with_manifest(extra, fingerprint_override, |value| value)
    }

    #[test]
    fn signed_resources_require_anonymous_https_and_an_archive_in_the_content_tree() {
        let archive = "component/templates/sample.alcomdtemplate";
        let manifest = |value| format!("{value}\n[resources]\ncatalog = '{RESOURCES_PATH}'\n");
        let catalog = |url: &str| {
            serde_json::to_vec(&serde_json::json!({
                "repositories": [{"key": "fixtures", "url": url}],
                "templates": [{"key": "sample", "archive": archive}]
            }))
            .expect("resource catalog")
        };
        let valid = catalog("https://EXAMPLE.test:443/index.json");
        let package = signed_package_with_manifest(
            &[(RESOURCES_PATH, &valid), (archive, b"archive")],
            None,
            manifest,
        );
        let verified = inspect_extension_package(&package).expect("valid signed resource catalog");
        assert_eq!(
            verified.resources.repositories[0].url,
            "https://example.test/index.json"
        );
        assert_eq!(
            verified.resource_archives.get(archive).map(Vec::as_slice),
            Some(b"archive".as_slice())
        );
        std::fs::remove_file(package).expect("clean fixture");

        for url in [
            "http://example.test/index.json",
            "https://user@example.test/index.json",
        ] {
            let catalog = catalog(url);
            let package = signed_package_with_manifest(
                &[(RESOURCES_PATH, &catalog), (archive, b"archive")],
                None,
                manifest,
            );
            assert_eq!(
                inspect_extension_package(&package)
                    .expect_err("reject non-anonymous HTTPS URL")
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
            std::fs::remove_file(package).expect("clean fixture");
        }
        let package = signed_package_with_manifest(&[(RESOURCES_PATH, &valid)], None, manifest);
        assert!(inspect_extension_package(&package).is_err());
        std::fs::remove_file(package).expect("clean fixture");
    }

    fn signed_package_with_manifest(
        extra: &[(&str, &[u8])],
        fingerprint_override: Option<&str>,
        change: impl FnOnce(String) -> String,
    ) -> PathBuf {
        let signing = SigningKey::from_bytes(&[7_u8; 32]);
        let public_key = signing.verifying_key().to_bytes();
        let fingerprint = format!("ed25519-sha256:{}", hex(&Sha256::digest(public_key)));
        let manifest = format!(
            "schema = 1\nid = \"dev.example.fixture\"\nname = \"Fixture\"\nversion = \"1.0.0\"\napi = 1\npublisher_name = \"Fixture Publisher\"\npublisher_key_fingerprint = \"{}\"\nlicense = \"MIT\"\n\n[entrypoints]\ncomponent = \"component/extension.wasm\"\n\n[interfaces]\nrequired = [\"alcomd:extension/host-data@1.0.0\", \"alcomd:extension/host-projects@1.0.0\"]\noptional = []\n\n[permissions]\nrequired = [\"background.run\", \"projects.read\"]\noptional = []\n",
            fingerprint_override.unwrap_or(&fingerprint)
        );
        let manifest = change(manifest);
        let component = b"\0asm\x0d\0\x01\0";
        let mut content_entries = vec![
            (MANIFEST_PATH, manifest.as_bytes()),
            (COMPONENT_PATH, component.as_slice()),
        ];
        content_entries.extend_from_slice(extra);
        let package_digest = canonical_for(&content_entries);
        let mut message = b"ALCOMD-EXT-SIGNATURE-V1\0".to_vec();
        message.extend_from_slice(&package_digest);
        let signature = signing.sign(&message).to_bytes();
        let envelope = serde_json::json!({
            "formatVersion": 1,
            "algorithm": "ed25519",
            "packageDigest": hex(&package_digest),
            "publicKey": hex(&public_key),
            "publisherFingerprint": fingerprint,
            "signature": hex(&signature),
        });
        let path = temporary_path("package.alcomdextension");
        let file = File::create(&path).expect("create package");
        let mut writer = zip::ZipWriter::new(file);
        for (name, content) in content_entries {
            writer
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("start content entry");
            writer.write_all(content).expect("write content entry");
        }
        writer
            .start_file(
                SIGNATURE_PATH,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .expect("start signature");
        writer
            .write_all(envelope.to_string().as_bytes())
            .expect("write signature");
        writer.finish().expect("finish package");
        path
    }

    #[test]
    fn signed_package_is_bounded_parsed_and_strictly_verified() {
        let path = signed_package(&[], None);
        let package = inspect_extension_package(&path).expect("verify package");
        assert_eq!(package.manifest.id, "dev.example.fixture");
        assert_eq!(package.manifest.version, "1.0.0");
        assert_eq!(package.manifest.api, 1);
        assert_eq!(package.publisher_fingerprint.len(), 79);
        let archive_bytes = std::fs::read(&path).expect("distribution archive bytes");
        let archive_digest = hex(&Sha256::digest(archive_bytes));
        assert_eq!(
            inspect_extension_package_with_archive_digest(&path, &archive_digest)
                .expect("verify distribution evidence and extension signature"),
            package
        );
        assert_eq!(
            inspect_extension_package_with_archive_digest(&path, &"00".repeat(32))
                .expect_err(
                    "a valid signature is insufficient for a mismatched distribution digest"
                )
                .code(),
            PackageErrorCode::SignatureInvalid
        );
        std::fs::remove_file(path).expect("remove package");
    }

    #[test]
    fn non_utf8_member_name_fails_before_signature_verification() {
        let name = "component/a";
        let path = signed_package(&[(name, b"fixture")], None);
        let mut bytes = std::fs::read(&path).expect("signed package bytes");
        let (local_name, central_name) = {
            let mut archive =
                ZipArchive::new(std::io::Cursor::new(&bytes)).expect("signed archive");
            let entry = archive.by_name(name).expect("extra fixture entry");
            (
                usize::try_from(entry.header_start()).expect("local offset") + 30,
                usize::try_from(entry.central_header_start()).expect("central offset") + 46,
            )
        };
        for position in [local_name, central_name] {
            assert_eq!(&bytes[position..position + name.len()], name.as_bytes());
            bytes[position + name.len() - 1] = 0x82;
        }
        std::fs::write(&path, bytes).expect("non-UTF-8 member name");
        assert_eq!(
            inspect_extension_package(&path)
                .expect_err("raw names must remain UTF-8 before signature verification")
                .code(),
            PackageErrorCode::UnsafePath
        );
        std::fs::remove_file(path).expect("remove fixture package");
    }

    #[test]
    fn dos_member_type_declarations_keep_regular_files_and_reject_special_files() {
        for (mode, expected_error) in [
            (0, None),
            (0o100644_u32, None),
            (0o120777, Some(PackageErrorCode::UnsupportedEntry)),
            (0o010600, Some(PackageErrorCode::UnsupportedEntry)),
        ] {
            let name = "component/member";
            let path = signed_package(&[(name, b"fixture")], None);
            let mut bytes = std::fs::read(&path).expect("signed package bytes");
            let central = {
                let mut archive =
                    ZipArchive::new(std::io::Cursor::new(&bytes)).expect("signed archive");
                usize::try_from(
                    archive
                        .by_name(name)
                        .expect("extra fixture entry")
                        .central_header_start(),
                )
                .expect("central offset")
            };
            bytes[central + 5] = 0; // MS-DOS creator system.
            bytes[central + 38..central + 42].copy_from_slice(&(mode << 16).to_le_bytes());
            std::fs::write(&path, bytes).expect("DOS member type declaration");
            let result = inspect_extension_package(&path);
            if let Some(expected) = expected_error {
                assert_eq!(
                    result
                        .expect_err("declared links and special files must remain forbidden")
                        .code(),
                    expected
                );
            } else {
                result.expect("ordinary DOS metadata remains supported and signed");
            }
            std::fs::remove_file(path).expect("remove fixture package");
        }
    }

    #[test]
    fn portable_ui_manifest_is_optional_and_old_web_shape_fails_closed() {
        let base = "schema = 1\nid = \"dev.example.fixture\"\nname = \"Fixture\"\nversion = \"1.0.0\"\napi = 1\npublisher_name = \"Fixture Publisher\"\npublisher_key_fingerprint = \"ed25519-sha256:0000000000000000000000000000000000000000000000000000000000000000\"\nlicense = \"MIT\"\n\n[entrypoints]\ncomponent = \"component/extension.wasm\"\n";
        let suffix = "\n[interfaces]\nrequired = []\noptional = []\n\n[permissions]\nrequired = []\noptional = []\n";
        let backend = parse_manifest(format!("{base}{suffix}").as_bytes()).expect("backend");
        assert!(backend.ui.is_none());

        let portable = parse_manifest(
            format!("{base}\n[ui]\nprotocol = \"portable-v1\"\n{suffix}").as_bytes(),
        )
        .expect("portable UI");
        assert_eq!(portable.ui.expect("UI declaration").protocol, "portable-v1");

        let old_background = base.replace("component =", "background_component =");
        assert_eq!(
            parse_manifest(format!("{old_background}{suffix}").as_bytes())
                .expect_err("old background field")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
        let old_ui = format!("{base}ui_entry = \"ui/index.html\"\n{suffix}");
        assert_eq!(
            parse_manifest(old_ui.as_bytes())
                .expect_err("old UI field")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
        assert_eq!(
            validate_allowed_root("ui/index.html", false)
                .expect_err("static UI root")
                .code(),
            PackageErrorCode::UnsafePath
        );
    }

    #[test]
    fn manifest_publisher_mismatch_and_hostile_paths_fail_closed() {
        let mismatch = signed_package(
            &[],
            Some("ed25519-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        );
        assert_eq!(
            inspect_extension_package(&mismatch)
                .expect_err("publisher mismatch")
                .code(),
            PackageErrorCode::SignatureInvalid
        );
        std::fs::remove_file(mismatch).expect("remove mismatch");

        let signing = SigningKey::from_bytes(&[7_u8; 32]);
        let fingerprint = format!(
            "ed25519-sha256:{}",
            hex(&Sha256::digest(signing.verifying_key().to_bytes()))
        );
        let path = signed_package(&[("ui/../escape", b"bad")], Some(fingerprint.as_str()));
        assert_eq!(
            inspect_extension_package(&path)
                .expect_err("hostile path")
                .code(),
            PackageErrorCode::UnsafePath
        );
        std::fs::remove_file(path).expect("remove hostile package");
    }

    #[test]
    fn case_collision_and_link_entries_fail_closed() {
        let collision = signed_package(
            &[
                ("component/Panel.bin", b"first"),
                ("component/panel.bin", b"second"),
            ],
            None,
        );
        assert_eq!(
            inspect_extension_package(&collision)
                .expect_err("case collision")
                .code(),
            PackageErrorCode::PathCollision
        );
        std::fs::remove_file(collision).expect("remove collision package");

        let link = temporary_path("link.alcomdextension");
        let file = File::create(&link).expect("create link package");
        let mut writer = zip::ZipWriter::new(file);
        for (name, content) in [
            (MANIFEST_PATH, b"invalid".as_slice()),
            (COMPONENT_PATH, b"component".as_slice()),
            (SIGNATURE_PATH, b"{}".as_slice()),
        ] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .expect("required entry");
            writer.write_all(content).expect("required content");
        }
        writer
            .add_symlink("component/link", "target", SimpleFileOptions::default())
            .expect("link entry");
        writer.finish().expect("finish link package");
        assert_eq!(
            inspect_extension_package(&link)
                .expect_err("link entry")
                .code(),
            PackageErrorCode::UnsupportedEntry
        );
        std::fs::remove_file(link).expect("remove link package");
    }
    #[test]
    fn signed_installation_terms_round_trip_and_tampering_breaks_signature() {
        let path = signed_package_with_manifest(&[], None, |manifest| {
            format!(
                "{manifest}\n[installation_terms]\ntitle = \"Use conditions\"\ntext = \"Disposable data only.\"\n"
            )
        });
        let verified = inspect_extension_package(&path).expect("signed installation terms fixture");
        assert_eq!(
            verified
                .manifest
                .installation_terms
                .as_ref()
                .expect("signed installation terms fixture")
                .text,
            "Disposable data only."
        );
        let file = File::open(&path).expect("signed installation terms fixture");
        let mut archive = zip::ZipArchive::new(file).expect("signed installation terms fixture");
        let mut manifest = Vec::new();
        archive
            .by_name(MANIFEST_PATH)
            .expect("signed installation terms fixture")
            .read_to_end(&mut manifest)
            .expect("signed installation terms fixture");
        let mut envelope = Vec::new();
        archive
            .by_name(SIGNATURE_PATH)
            .expect("signed installation terms fixture")
            .read_to_end(&mut envelope)
            .expect("signed installation terms fixture");
        drop(archive);
        let changed = String::from_utf8(manifest)
            .expect("signed installation terms fixture")
            .replace("Disposable data only.", "Different conditions.");
        let file = File::create(&path).expect("signed installation terms fixture");
        let mut zip = zip::ZipWriter::new(file);
        for (name, bytes) in [
            (MANIFEST_PATH, changed.as_bytes()),
            (COMPONENT_PATH, verified.component_bytes.as_slice()),
            (SIGNATURE_PATH, envelope.as_slice()),
        ] {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .expect("signed installation terms fixture");
            zip.write_all(bytes)
                .expect("signed installation terms fixture");
        }
        zip.finish().expect("signed installation terms fixture");
        assert_eq!(
            inspect_extension_package(&path)
                .expect_err("signed installation terms fixture must reject")
                .code(),
            PackageErrorCode::SignatureInvalid
        );
        std::fs::remove_file(path).expect("signed installation terms fixture");
    }

    #[test]
    fn unscoped_permissions_can_be_required_or_optional_and_terms_are_bounded() {
        let path = signed_package(&[], None);
        let fixture = inspect_extension_package(&path).expect("signed installation terms fixture");
        std::fs::remove_file(path).expect("signed installation terms fixture");
        for permission in alcomd_application::EXTENSION_PERMISSIONS {
            for required in [false, true] {
                let declarations = if required {
                    format!("required = [\"{permission}\"]\noptional = []")
                } else {
                    format!("required = []\noptional = [\"{permission}\"]")
                };
                let mut manifest = format!(
                    "schema = 1\nid = \"dev.example.fixture\"\nname = \"Fixture\"\nversion = \"1.0.0\"\napi = 1\npublisher_name = \"Fixture\"\npublisher_key_fingerprint = \"{}\"\nlicense = \"MIT\"\n[entrypoints]\ncomponent = \"component/extension.wasm\"\n[interfaces]\nrequired = []\noptional = []\n[permissions]\n{declarations}\n",
                    fixture.publisher_fingerprint
                );
                let expected = *permission != alcomd_application::LOCAL_IPC_PERMISSION;
                assert_eq!(
                    parse_manifest(manifest.as_bytes()).is_ok(),
                    expected,
                    "{permission}"
                );
                manifest.push_str("\n[installation_terms]\ntitle = \"Terms\"\ntext = \"Acknowledge before installing.\"\n");
                assert_eq!(
                    parse_manifest(manifest.as_bytes()).is_ok(),
                    expected,
                    "{permission}"
                );
            }
        }
        let valid = alcomd_application::ExtensionInstallationTerms {
            title: "条".repeat(128),
            text: "a".repeat(16384),
        };
        assert!(valid.valid());
        assert!(
            !alcomd_application::ExtensionInstallationTerms {
                title: "条".repeat(129),
                ..valid.clone()
            }
            .valid()
        );
        assert!(
            !alcomd_application::ExtensionInstallationTerms {
                text: "条".repeat(5462),
                ..valid.clone()
            }
            .valid()
        );
        assert!(
            !alcomd_application::ExtensionInstallationTerms {
                text: "bad\u{0000}text".into(),
                ..valid
            }
            .valid()
        );
    }

    #[test]
    fn local_ipc_requires_a_target_and_all_activation_permissions() {
        let manifest = include_str!(
            "../../../extensions/first-party/alcomd-extension-discord/alcomd-extension.toml"
        );
        assert!(parse_manifest(manifest.as_bytes()).is_ok());
        for permission in ["background.run", "projects.read", "unity.sessions.read"] {
            let missing = manifest
                .replace(&format!("\"{permission}\", "), "")
                .replace(&format!(", \"{permission}\""), "");
            assert_eq!(
                parse_manifest(missing.as_bytes())
                    .expect_err(permission)
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
        }
        let (no_target, _) = manifest
            .split_once("[local_ipc_targets.discord]")
            .expect("target declaration");
        assert_eq!(
            parse_manifest(no_target.as_bytes())
                .expect_err("missing target")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
    }
    #[test]
    fn signed_tool_provider_uses_the_signed_declaration() {
        let catalogue=br#"{"version":1,"tools":[{"name":"echo","title":"Echo","description":"Pure echo","inputSchema":{"type":"object","properties":{},"additionalProperties":false},"outputSchema":{"type":"object","properties":{},"additionalProperties":false},"uses":[]}]}"#;
        let add_mcp =
            |manifest: String| manifest + "\n[mcp]\ntools = \"component/mcp-tools.json\"\n";
        let path = signed_package_with_manifest(
            &[(alcomd_application::MCP_TOOLS_PATH, catalogue)],
            None,
            add_mcp,
        );
        assert_eq!(
            inspect_extension_package(&path)
                .expect("signed provider")
                .mcp_tools
                .len(),
            1
        );
        std::fs::remove_file(path).expect("remove fixture");
        let missing = signed_package_with_manifest(&[], None, add_mcp);
        assert!(inspect_extension_package(&missing).is_err());
        std::fs::remove_file(missing).expect("remove fixture");
    }
}
