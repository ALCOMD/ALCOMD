use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alcomd_application::package_archive_limits::{
    MAX_ARCHIVE_BYTES, MAX_ENTRY_BYTES, MAX_EXPANSION_RATIO, MAX_TOTAL_UNCOMPRESSED_BYTES,
};
use alcomd_application::{
    ExtensionLocalization, LinuxLocalIpcTarget, LocalIpcTarget, MacLocalIpcTarget,
    WindowsLocalIpcTarget,
};
use semver::Version;
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zip::{CompressionMethod, ZipArchive};

use crate::json::{Object, UniqueMap, object, optional_object};
use crate::localization::{localizations, optional_text, valid_description, valid_display_name};

const MANIFEST_PATH: &str = "package.json";
const LICENSE_PATH: &str = "LICENSE.md";
const COMPONENT_PATH: &str = "component/extension.wasm";
const MAX_ENTRIES: usize = 1_024;
const MAX_RESOURCE_ENTRIES: usize = 256;
const MAX_RESOURCE_CATALOG_BYTES: u64 = 65_536;
const MAX_PATH_DEPTH: usize = 16;
const MAX_PATH_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageErrorCode {
    Io,
    InvalidArchive,
    ArchiveLimitExceeded,
    UnsafePath,
    PathCollision,
    UnsupportedEntry,
    ManifestInvalid,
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
pub struct ManifestAuthor {
    pub name: String,
    #[serde(default, deserialize_with = "optional_text")]
    pub url: Option<String>,
    pub email: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExtensionManifest {
    #[serde(default, deserialize_with = "optional_object")]
    pub installation_terms: Option<alcomd_application::ExtensionInstallationTerms>,
    pub schema: u32,
    pub id: String,
    #[serde(rename = "displayName")]
    pub name: String,
    #[serde(default, deserialize_with = "optional_text")]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "localizations")]
    pub localizations: BTreeMap<String, ExtensionLocalization>,
    pub version: String,
    pub api: u32,
    #[serde(deserialize_with = "object")]
    pub author: ManifestAuthor,
    #[serde(default, deserialize_with = "optional_text")]
    pub license: Option<String>,
    #[serde(rename = "licensesUrl", default, deserialize_with = "optional_text")]
    pub licenses_url: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(deserialize_with = "object")]
    pub entrypoints: ManifestEntrypoints,
    #[serde(default, deserialize_with = "optional_object")]
    pub ui: Option<ManifestUi>,
    #[serde(default, deserialize_with = "optional_object")]
    pub mcp: Option<ManifestMcp>,
    #[serde(default, deserialize_with = "optional_object")]
    pub cli: Option<ManifestCli>,
    #[serde(default, deserialize_with = "optional_object")]
    pub resources: Option<ManifestResources>,
    #[serde(deserialize_with = "object")]
    pub interfaces: ManifestRequirements,
    #[serde(deserialize_with = "object")]
    pub permissions: ManifestRequirements,
    #[serde(default, deserialize_with = "manifest_local_ipc_targets")]
    pub local_ipc_targets: BTreeMap<String, LocalIpcTarget>,
}

fn manifest_local_ipc_targets<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, LocalIpcTarget>, D::Error> {
    // Decode optional platform declarations as JSON objects while preserving the
    // application type's separate serialization contract.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Target {
        label: String,
        #[serde(default, deserialize_with = "optional_object")]
        windows: Option<WindowsLocalIpcTarget>,
        #[serde(default, deserialize_with = "optional_object")]
        macos: Option<MacLocalIpcTarget>,
        #[serde(default, deserialize_with = "optional_object")]
        linux: Option<LinuxLocalIpcTarget>,
    }

    let UniqueMap(targets) = UniqueMap::<Object<Target>>::deserialize(deserializer)?;
    Ok(targets
        .into_iter()
        .map(|(id, Object(target))| {
            let Target {
                label,
                windows,
                macos,
                linux,
            } = target;
            (
                id,
                LocalIpcTarget {
                    label,
                    windows,
                    macos,
                    linux,
                },
            )
        })
        .collect())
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
    pub(crate) resource_archive_digests: ResourceArchiveDigests,
    pub mcp_tools: Vec<alcomd_application::ToolDeclaration>,
    pub cli_commands: Vec<alcomd_application::ToolDeclaration>,
    pub component_bytes: Arc<Vec<u8>>,
    pub package_digest: [u8; 32],
    pub manifest_digest: [u8; 32],
    pub component_digest: [u8; 32],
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

/// Verify the distribution digest over the exact archive bytes used for package inspection.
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
    if crate::remote::hex(&Sha256::digest(&bytes)) != expected_archive_sha256 {
        return Err(error(PackageErrorCode::InvalidArchive));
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
    let manifest_bytes = read_named(&mut archive, &plans, MANIFEST_PATH, MAX_ENTRY_BYTES)?;
    let manifest = parse_package_manifest(
        &manifest_bytes,
        plans.iter().any(|entry| entry.path == LICENSE_PATH),
    )?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();
    let component_bytes = read_named(&mut archive, &plans, COMPONENT_PATH, MAX_ENTRY_BYTES)?;
    let component_digest = Sha256::digest(&component_bytes).into();
    let mut captured = BTreeMap::from([
        (MANIFEST_PATH.to_owned(), manifest_bytes),
        (COMPONENT_PATH.to_owned(), component_bytes),
    ]);
    let resources = capture_resource_files(&manifest, &mut captured, |path, limit| {
        read_named(&mut archive, &plans, path, limit)
    })?;
    let declarations = read_entry_declarations(&manifest, |path| {
        let bytes = read_named(
            &mut archive,
            &plans,
            path,
            alcomd_application::MCP_TOOLS_BYTES as u64,
        )?;
        captured.insert(path.to_owned(), bytes.clone());
        Ok(bytes)
    })?;
    let (package_digest, resource_archive_digests) =
        canonical_digest(&mut archive, &plans, &captured)?;
    validate_resource_archives(&resources, &resource_archive_digests)?;
    let component_bytes = take_component(&mut captured)?;
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archive_digests,
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        component_bytes,
        package_digest,
        manifest_digest,
        component_digest,
    })
}

pub fn extract_extension_package(
    source: &Path,
    destination: &Path,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let expected_digest = inspect_extension_package(source)?.package_digest;
    if destination.exists() {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    std::fs::create_dir(destination)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    let result = extract_into(source, destination).and_then(|()| {
        let extracted = inspect_extension_directory(destination)?;
        if extracted.package_digest != expected_digest {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
        Ok(extracted)
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(destination);
    }
    result
}

pub fn inspect_extension_directory(root: &Path) -> Result<VerifiedExtensionPackage, PackageError> {
    let mut files = BTreeMap::new();
    let mut remaining = MAX_TOTAL_UNCOMPRESSED_BYTES;
    collect_directory(root, root, 0, &mut files, &mut remaining)?;
    if files.len() > MAX_ENTRIES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let manifest_bytes = read_bounded_file(
        files
            .get(MANIFEST_PATH)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?,
        MAX_ENTRY_BYTES,
    )?;
    let component_bytes = read_bounded_file(
        files
            .get(COMPONENT_PATH)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?,
        MAX_ENTRY_BYTES,
    )?;
    let manifest = parse_package_manifest(&manifest_bytes, files.contains_key(LICENSE_PATH))?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();
    let mut captured = BTreeMap::from([
        (MANIFEST_PATH.to_owned(), manifest_bytes),
        (COMPONENT_PATH.to_owned(), component_bytes),
    ]);
    let resources = capture_resource_files(&manifest, &mut captured, |path, limit| {
        read_bounded_file(
            files
                .get(path)
                .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))?,
            limit,
        )
    })?;
    let declarations = read_entry_declarations(&manifest, |path| {
        let bytes = read_bounded_file(
            files
                .get(path)
                .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))?,
            alcomd_application::MCP_TOOLS_BYTES as u64,
        )?;
        captured.insert(path.to_owned(), bytes.clone());
        Ok(bytes)
    })?;
    let (package_digest, resource_archive_digests) = directory_digest(&files, &captured)?;
    validate_resource_archives(&resources, &resource_archive_digests)?;
    let component_bytes = take_component(&mut captured)?;
    let component_digest = Sha256::digest(component_bytes.as_slice()).into();
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archive_digests,
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        component_bytes,
        package_digest,
        manifest_digest,
        component_digest,
    })
}

fn collect_directory(
    root: &Path,
    directory: &Path,
    depth: usize,
    files: &mut BTreeMap<String, PathBuf>,
    remaining: &mut u64,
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
            collect_directory(root, &entry.path(), depth + 1, files, remaining)?;
        } else if metadata.is_file() {
            if metadata.len() > MAX_ENTRY_BYTES || files.len() >= MAX_ENTRIES {
                return Err(error(PackageErrorCode::ArchiveLimitExceeded));
            }
            *remaining = remaining
                .checked_sub(metadata.len())
                .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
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
    let size = metadata.len();
    let mut bytes = entry_buffer(size)?;
    File::open(path)
        .map_err(io_error)?
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > maximum {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    if bytes.len() as u64 != size {
        return Err(error(PackageErrorCode::InvalidArchive));
    }
    Ok(bytes)
}

fn entry_buffer(size: u64) -> Result<Vec<u8>, PackageError> {
    let capacity = usize::try_from(size.saturating_add(1))
        .map_err(|cause| error(PackageErrorCode::ArchiveLimitExceeded).with_source(cause))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|cause| error(PackageErrorCode::ArchiveLimitExceeded).with_source(cause))?;
    Ok(bytes)
}

fn directory_digest(
    files: &BTreeMap<String, PathBuf>,
    captured: &BTreeMap<String, Vec<u8>>,
) -> Result<PackageDigests, PackageError> {
    let mut digest = Sha256::new();
    digest.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    let mut resource_archives = BTreeMap::new();
    for (path, source) in files {
        let retained = captured.get(path);
        let size = if let Some(bytes) = retained {
            bytes.len() as u64
        } else {
            std::fs::metadata(source)
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?
                .len()
        };
        if size > MAX_ENTRY_BYTES {
            return Err(error(PackageErrorCode::ArchiveLimitExceeded));
        }
        total = total
            .checked_add(size)
            .filter(|value| *value <= MAX_TOTAL_UNCOMPRESSED_BYTES)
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
        let file =
            File::open(source).map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        hash_entry(
            file,
            path,
            size,
            &mut buffer,
            &mut digest,
            &mut resource_archives,
        )?;
    }
    Ok((digest.finalize().into(), resource_archives))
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
        let mut declared_directory = false;
        for mode in [Some(entry.external_attributes() >> 16), entry.unix_mode()]
            .into_iter()
            .flatten()
        {
            let kind = mode & 0o170000;
            if !matches!(kind, 0 | 0o040000 | 0o100000) {
                return Err(error(PackageErrorCode::UnsupportedEntry));
            }
            declared_directory |= kind == 0o040000;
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
        let directory = entry.is_dir() || (path == LICENSE_PATH && declared_directory);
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
            .filter(|value| *value <= MAX_TOTAL_UNCOMPRESSED_BYTES)
            .ok_or_else(|| error(PackageErrorCode::ArchiveLimitExceeded))?;
        if !directory {
            plans.push(EntryPlan { index, path, size });
        }
    }
    for required in [MANIFEST_PATH, COMPONENT_PATH] {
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
    if (directory && path == "component")
        || path == MANIFEST_PATH
        || (!directory && path == LICENSE_PATH)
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
    let mut bytes = entry_buffer(plan.size)?;
    entry
        .take(plan.size.saturating_add(1))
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
) -> Result<PackageDigests, PackageError> {
    let mut sorted = plans.iter().collect::<Vec<_>>();
    sorted.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    let mut digest = Sha256::new();
    digest.update(b"ALCOMD-EXT-CONTENT-SHA256-V1\0");
    let mut buffer = [0_u8; 64 * 1024];
    let mut resource_archives = BTreeMap::new();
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
        let entry = archive
            .by_index(plan.index)
            .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
        hash_entry(
            entry,
            &plan.path,
            plan.size,
            &mut buffer,
            &mut digest,
            &mut resource_archives,
        )?;
    }
    Ok((digest.finalize().into(), resource_archives))
}

fn hash_entry(
    mut reader: impl Read,
    path: &str,
    size: u64,
    buffer: &mut [u8],
    package: &mut Sha256,
    resource_archives: &mut ResourceArchiveDigests,
) -> Result<(), PackageError> {
    let mut resource = valid_resource_archive_path(path).then(Sha256::new);
    let mut remaining = size;
    loop {
        let count = reader
            .read(buffer)
            .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        if count == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or_else(|| error(PackageErrorCode::InvalidArchive))?;
        package.update(&buffer[..count]);
        if let Some(digest) = resource.as_mut() {
            digest.update(&buffer[..count]);
        }
    }
    if remaining != 0 {
        return Err(error(PackageErrorCode::InvalidArchive));
    }
    if let Some(digest) = resource {
        resource_archives.insert(path.to_owned(), digest.finalize().into());
    }
    Ok(())
}

fn valid_metadata_text(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

fn valid_metadata_url(value: &str) -> bool {
    let Some((scheme, authority)) = value.split_once("://") else {
        return false;
    };
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !authority.is_empty()
        && !authority.contains('@')
        && !value.contains('\\')
        && !value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        && url::Url::parse(value).is_ok_and(|url| url.has_host())
}

fn parse_package_manifest(
    bytes: &[u8],
    has_license_file: bool,
) -> Result<ExtensionManifest, PackageError> {
    let manifest = parse_manifest(bytes)?;
    if manifest.license.is_none() && !has_license_file {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    Ok(manifest)
}

fn parse_manifest(bytes: &[u8]) -> Result<ExtensionManifest, PackageError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))?;
    if text.starts_with('\u{feff}') || text.bytes().any(|byte| byte == 0) {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    let Object(manifest) = serde_json::from_str::<Object<ExtensionManifest>>(text)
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
        || !valid_display_name(&manifest.name)
        || manifest
            .description
            .as_deref()
            .is_some_and(|value| !valid_description(value))
        || !valid_display_name(&manifest.author.name)
        || !valid_metadata_text(&manifest.author.email)
        || manifest
            .author
            .url
            .as_deref()
            .is_some_and(|value| !valid_metadata_url(value))
        || manifest
            .licenses_url
            .as_deref()
            .is_some_and(|value| !valid_metadata_url(value))
        || manifest
            .keywords
            .iter()
            .any(|value| !valid_metadata_text(value))
        || manifest
            .license
            .as_deref()
            .is_some_and(|value| !valid_metadata_text(value))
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

type ResourceArchiveDigests = BTreeMap<String, [u8; 32]>;
type PackageDigests = ([u8; 32], ResourceArchiveDigests);

fn take_component(captured: &mut BTreeMap<String, Vec<u8>>) -> Result<Arc<Vec<u8>>, PackageError> {
    captured
        .remove(COMPONENT_PATH)
        .map(Arc::new)
        .ok_or_else(|| error(PackageErrorCode::InvalidArchive))
}

fn validate_resource_archives(
    catalog: &ExtensionResourceCatalog,
    archive_digests: &ResourceArchiveDigests,
) -> Result<(), PackageError> {
    if catalog
        .templates
        .iter()
        .any(|item| !archive_digests.contains_key(&item.archive))
    {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    Ok(())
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
    capture_file(
        captured,
        RESOURCES_PATH,
        MAX_RESOURCE_CATALOG_BYTES,
        &mut read,
    )?;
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
        let limit = maximum.min(MAX_TOTAL_UNCOMPRESSED_BYTES.saturating_sub(retained));
        files.insert(path.to_owned(), read(path, limit)?);
    }
    Ok(())
}

pub fn valid_resource_archive_path(path: &str) -> bool {
    path.strip_prefix("component/templates/")
        .and_then(|filename| filename.strip_suffix(".alcomdtemplate"))
        .is_some_and(alcomd_application::valid_extension_resource_key)
}

enum ResourceArchiveSource {
    Zip {
        archive: ZipArchive<File>,
        plans: Vec<EntryPlan>,
    },
    Directory(PathBuf),
}

pub(crate) struct ResourceArchiveReader(ResourceArchiveSource);

impl ResourceArchiveReader {
    pub(crate) fn from_archive(path: &Path) -> Result<Self, PackageError> {
        let mut archive = ZipArchive::new(open_archive(path)?)
            .map_err(|cause| error(PackageErrorCode::InvalidArchive).with_source(cause))?;
        let plans = preflight(&mut archive)?;
        Ok(Self(ResourceArchiveSource::Zip { archive, plans }))
    }

    pub(crate) fn from_directory(path: PathBuf) -> Self {
        Self(ResourceArchiveSource::Directory(path))
    }

    pub(crate) fn read_verified(
        &mut self,
        path: &str,
        digest: &[u8; 32],
    ) -> Result<Vec<u8>, PackageError> {
        if !valid_resource_archive_path(path) {
            return Err(error(PackageErrorCode::UnsafePath));
        }
        let bytes = match &mut self.0 {
            ResourceArchiveSource::Zip { archive, plans } => {
                read_named(archive, plans, path, MAX_ENTRY_BYTES)?
            }
            ResourceArchiveSource::Directory(root) => {
                read_bounded_file(&safe_target(root, path)?, MAX_ENTRY_BYTES)?
            }
        };
        let actual: [u8; 32] = Sha256::digest(&bytes).into();
        if &actual != digest {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
        Ok(bytes)
    }
}

pub fn open_verified_ordinary_archive(
    directory: &Path,
    package_digest: &[u8; 32],
    archive: &str,
) -> Result<Vec<u8>, PackageError> {
    if !valid_resource_archive_path(archive) {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    let package = inspect_extension_directory(directory)?;
    if &package.package_digest != package_digest || !package.manifest.host_resources() {
        return Err(error(PackageErrorCode::InvalidArchive));
    }
    let digest = *package
        .resource_archive_digests
        .get(archive)
        .ok_or_else(|| error(PackageErrorCode::ManifestInvalid))?;
    drop(package);
    ResourceArchiveReader::from_directory(directory.to_path_buf()).read_verified(archive, &digest)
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
    use serde_json::{Value, json};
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

    fn fixture_package(extra: &[(&str, &[u8])]) -> PathBuf {
        package_with_manifest(extra, |_| {})
    }

    #[test]
    fn resources_require_anonymous_https_and_an_archive_in_the_content_tree() {
        let archive = "component/templates/sample.alcomdtemplate";
        let manifest = |value: &mut Value| value["resources"] = json!({"catalog": RESOURCES_PATH});
        let catalog = |url: &str| {
            serde_json::to_vec(&serde_json::json!({
                "repositories": [{"key": "fixtures", "url": url}],
                "templates": [{"key": "sample", "archive": archive}]
            }))
            .expect("resource catalog")
        };
        let valid = catalog("https://EXAMPLE.test:443/index.json");
        let package =
            package_with_manifest(&[(RESOURCES_PATH, &valid), (archive, b"archive")], manifest);
        let verified = inspect_extension_package(&package).expect("valid resource catalog");
        assert_eq!(
            verified.resources.repositories[0].url,
            "https://example.test/index.json"
        );
        let digest = verified
            .resource_archive_digests
            .get(archive)
            .expect("resource digest");
        let mut reader = ResourceArchiveReader::from_archive(&package).expect("archive reader");
        assert_eq!(
            reader
                .read_verified(archive, digest)
                .expect("verified resource"),
            b"archive"
        );
        assert!(reader.read_verified(archive, &[0; 32]).is_err());
        drop(reader);
        let directory = temporary_path("resource-with-frozen-digest");
        extract_extension_package(&package, &directory).expect("extract checked resources");
        let mut reader = ResourceArchiveReader::from_directory(directory.clone());
        assert_eq!(
            reader
                .read_verified(archive, digest)
                .expect("verified resource"),
            b"archive"
        );
        std::fs::write(directory.join(archive), b"changed").expect("alter resource");
        assert!(reader.read_verified(archive, digest).is_err());
        std::fs::remove_dir_all(directory).expect("clean extracted package");
        std::fs::remove_file(package).expect("clean fixture");

        for url in [
            "http://example.test/index.json",
            "https://user@example.test/index.json",
        ] {
            let catalog = catalog(url);
            let package = package_with_manifest(
                &[(RESOURCES_PATH, &catalog), (archive, b"archive")],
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
        let package = package_with_manifest(&[(RESOURCES_PATH, &valid)], manifest);
        assert!(inspect_extension_package(&package).is_err());
        std::fs::remove_file(package).expect("clean fixture");
    }

    fn fixture_manifest() -> Value {
        json!({
            "schema": 1,
            "id": "dev.example.fixture",
            "displayName": "Fixture",
            "version": "1.0.0",
            "api": 1,
            "author": {"name": "Fixture Publisher", "email": "author@example.test"},
            "license": "MIT",
            "entrypoints": {"component": COMPONENT_PATH},
            "interfaces": {
                "required": ["alcomd:extension/host-data@1.0.0", "alcomd:extension/host-projects@1.0.0"],
                "optional": []
            },
            "permissions": {"required": ["background.run", "projects.read"], "optional": []}
        })
    }

    #[test]
    fn manifest_validates_author_license_link_and_keywords() {
        let mut data = fixture_manifest();
        data["author"] = json!({
            "name": "Example",
            "url": "https://example.test/profile#author",
            "email": "author@example.test",
        });
        let license = "MIT OR Apache-2.0 OR ".repeat(8) + "BSD-3-Clause";
        data["license"] = license.clone().into();
        data["licensesUrl"] = "https://example.test/licenses/MIT".into();
        data["keywords"] = json!(["projects", "example"]);
        let verified =
            parse_manifest(&serde_json::to_vec(&data).expect("fixture JSON")).expect("manifest");
        assert_eq!(verified.author.name, "Example");
        assert_eq!(verified.author.email, "author@example.test");
        assert_eq!(verified.license.as_deref(), Some(license.as_str()));
        assert_eq!(
            verified.licenses_url.as_deref(),
            Some("https://example.test/licenses/MIT")
        );
        assert_eq!(verified.keywords, ["projects", "example"]);

        for (field, invalid) in [
            ("author", json!({"url": "https://example.test"})),
            (
                "author",
                json!({"name": "Example", "email": "author@example.test", "url": "javascript:alert(1)"}),
            ),
            ("author", json!({"name": "Example"})),
            ("author", json!({"name": "Example", "email": null})),
            ("licensesUrl", json!("https://user@example.test")),
            ("license", Value::Null),
            ("license", json!(" ")),
            ("license", json!("MIT\nApache-2.0")),
            ("keywords", json!([" "])),
        ] {
            let mut data = fixture_manifest();
            data[field] = invalid;
            assert_eq!(
                parse_manifest(&serde_json::to_vec(&data).expect("fixture JSON"))
                    .expect_err("invalid package metadata")
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
        }
    }

    #[test]
    fn manifest_accepts_display_metadata_and_validates_localizations() {
        let mut data = fixture_manifest();
        data["description"] = "Fixture description".into();
        data["localizations"] = json!({
            "zh-Hans-CN": {"displayName": "Fixture", "description": "测试扩展"},
            "es-419": {"description": "Extensión de prueba"}
        });
        let bytes = serde_json::to_vec(&data).expect("fixture JSON");
        let verified = parse_manifest(&bytes).expect("localized manifest");
        assert_eq!(verified.name, "Fixture");
        assert_eq!(verified.description.as_deref(), Some("Fixture description"));
        assert_eq!(verified.localizations["es-419"].display_name, None);
        assert_eq!(
            verified.localizations["zh-Hans-CN"].description.as_deref(),
            Some("测试扩展")
        );

        for invalid in [
            Value::Null,
            json!({"en": {"displayName": "Fixture"}}),
            json!({"en-US": {}, "zh-CN": {"displayName":"Fixture"}}),
            json!({"ja-JP": {"description": null}}),
            json!({"ja-JP": {"description": "  "}}),
            json!({"ja-JP": {"name": "Fixture"}}),
            json!({"en-US": {"displayName": "One"}, "en-us": {"displayName":"Two"}}),
        ] {
            data["localizations"] = invalid;
            let bytes = serde_json::to_vec(&data).expect("fixture JSON");
            assert_eq!(
                parse_manifest(&bytes).expect_err("invalid metadata").code(),
                PackageErrorCode::ManifestInvalid
            );
        }
    }

    fn package_with_manifest(extra: &[(&str, &[u8])], change: impl FnOnce(&mut Value)) -> PathBuf {
        let mut manifest = fixture_manifest();
        change(&mut manifest);
        let manifest = serde_json::to_vec(&manifest).expect("fixture manifest");
        let mut entries = vec![
            (MANIFEST_PATH, manifest.as_slice()),
            (COMPONENT_PATH, b"\0asm\x0d\0\x01\0".as_slice()),
        ];
        entries.extend_from_slice(extra);
        package_with_entries(&entries)
    }

    fn package_with_entries(entries: &[(&str, &[u8])]) -> PathBuf {
        let path = temporary_path("package.alcomdextension");
        let file = File::create(&path).expect("create package");
        let mut writer = zip::ZipWriter::new(file);
        for &(name, content) in entries {
            writer
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("start content entry");
            writer.write_all(content).expect("write content entry");
        }
        writer.finish().expect("finish package");
        path
    }

    #[test]
    fn package_content_digest_covers_every_file_and_survives_extraction() {
        let path = fixture_package(&[("component/payload.bin", b"other content")]);
        let package = inspect_extension_package(&path).expect("verify package");
        assert_eq!(package.manifest.id, "dev.example.fixture");
        assert_eq!(package.manifest.version, "1.0.0");
        assert_eq!(package.manifest.api, 1);
        let archive_bytes = std::fs::read(&path).expect("distribution archive bytes");
        let archive_digest = crate::remote::hex(&Sha256::digest(&archive_bytes));
        assert_eq!(
            inspect_extension_package_with_archive_digest(&path, &archive_digest)
                .expect("verify the distribution digest and extension archive"),
            package
        );
        assert_eq!(
            inspect_extension_package_with_archive_digest(&path, &"00".repeat(32))
                .expect_err("the distribution digest must match the archive bytes")
                .code(),
            PackageErrorCode::InvalidArchive
        );
        let extracted = temporary_path("extracted-package");
        let from_directory = extract_extension_package(&path, &extracted).expect("extract package");
        let manifest = std::fs::read(extracted.join(MANIFEST_PATH)).expect("manifest");
        let entries = [
            (MANIFEST_PATH, manifest.as_slice()),
            (COMPONENT_PATH, package.component_bytes.as_slice()),
            ("component/payload.bin", b"other content".as_slice()),
        ];
        assert_eq!(package.package_digest, canonical_for(&entries));
        assert_eq!(from_directory, package);
        std::fs::write(extracted.join("component/payload.bin"), b"changed content")
            .expect("change payload");
        let changed = inspect_extension_directory(&extracted).expect("verify changed package");
        assert_ne!(changed.package_digest, package.package_digest);
        assert_eq!(changed.manifest, package.manifest);
        std::fs::remove_dir_all(extracted).expect("remove extracted package");
        std::fs::remove_file(path).expect("remove package");
    }

    #[test]
    fn package_accepts_entries_between_the_old_and_shared_expansion_ratios() {
        let payload = "component/compressible.txt";
        let path = temporary_path("package-expansion-ratio");
        let mut zip = zip::ZipWriter::new(File::create(&path).expect("create archive"));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(MANIFEST_PATH, stored).expect("manifest");
        zip.write_all(fixture_manifest().to_string().as_bytes())
            .expect("manifest bytes");
        zip.start_file(COMPONENT_PATH, stored).expect("component");
        zip.write_all(b"\0asm\x0d\0\x01\0")
            .expect("component bytes");
        zip.start_file(
            payload,
            stored.compression_method(CompressionMethod::Deflated),
        )
        .expect("payload");
        zip.write_all(&[b'x'; 32 * 1024]).expect("payload bytes");
        zip.finish().expect("finish zip");
        let mut zip = ZipArchive::new(File::open(&path).expect("open zip")).expect("read zip");
        let entry = zip.by_name(payload).expect("payload entry");
        assert!(entry.size() > entry.compressed_size() * 100);
        assert!(entry.size() <= entry.compressed_size() * MAX_EXPANSION_RATIO);
        drop(entry);
        drop(zip);
        inspect_extension_package(&path).expect("shared expansion ratio permits package");
        std::fs::remove_file(path).expect("remove package");
    }

    #[test]
    fn package_uses_the_aggregate_budget_for_regular_files() {
        let payload_path = "component/payload.bin";
        let payload_size = 32 * 1024 * 1024 + 1;
        let license = "MIT ".repeat(20_000);
        let path = package_with_manifest(&[(payload_path, &vec![0; payload_size])], |manifest| {
            manifest["license"] = license.clone().into();
        });
        let directory = temporary_path("large-package-files");
        let package =
            extract_extension_package(&path, &directory).expect("files within package size");
        assert_eq!(package.manifest.license.as_deref(), Some(license.as_str()));
        let payload = directory.join(payload_path);
        assert_eq!(
            std::fs::metadata(&payload).expect("payload").len(),
            payload_size as u64
        );

        let mut remaining = payload_size as u64;
        let mut files = BTreeMap::new();
        assert_eq!(
            collect_directory(&directory, &directory, 0, &mut files, &mut remaining)
                .expect_err("files above the aggregate budget")
                .code(),
            PackageErrorCode::ArchiveLimitExceeded
        );
        std::fs::remove_dir_all(directory).expect("remove extracted package");
        std::fs::remove_file(path).expect("remove package");
    }

    #[test]
    fn package_accepts_an_ordinary_root_license_file_instead_of_manifest_text() {
        let omit_license = |manifest: &mut Value| {
            manifest
                .as_object_mut()
                .expect("manifest")
                .remove("license");
            manifest["licensesUrl"] = "https://example.test/license".into();
        };

        let path = package_with_manifest(&[(LICENSE_PATH, b"License text")], omit_license);
        let directory = temporary_path("package-with-license");
        let package =
            extract_extension_package(&path, &directory).expect("package with a license file");
        assert_eq!(package.manifest.license, None);
        let license_path = directory.join(LICENSE_PATH);
        assert_eq!(
            std::fs::read(&license_path).expect("license file"),
            b"License text"
        );
        std::fs::write(&license_path, b"Updated license text").expect("change license file");
        assert_ne!(
            inspect_extension_directory(&directory)
                .expect("directory with license")
                .package_digest,
            package.package_digest
        );
        std::fs::remove_file(license_path).expect("remove license file");
        assert_eq!(
            inspect_extension_directory(&directory)
                .expect_err("missing license")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
        std::fs::remove_dir_all(directory).expect("remove extracted package");
        std::fs::remove_file(path).expect("remove package");

        for extra in [
            [].as_slice(),
            [("component/LICENSE.md", b"License text".as_slice())].as_slice(),
        ] {
            let path = package_with_manifest(extra, omit_license);
            assert_eq!(
                inspect_extension_package(&path)
                    .expect_err("missing root license")
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
            std::fs::remove_file(path).expect("remove package");
        }

        assert_eq!(
            validate_allowed_root(LICENSE_PATH, true)
                .expect_err("license with directory path")
                .code(),
            PackageErrorCode::UnsafePath
        );
    }

    #[test]
    fn non_utf8_member_name_fails_preflight() {
        let name = "component/a";
        let path = fixture_package(&[(name, b"fixture")]);
        let mut bytes = std::fs::read(&path).expect("package bytes");
        let (local_name, central_name) = {
            let mut archive = ZipArchive::new(std::io::Cursor::new(&bytes)).expect("archive");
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
                .expect_err("raw names must remain UTF-8")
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
            let path = fixture_package(&[(name, b"fixture")]);
            let mut bytes = std::fs::read(&path).expect("package bytes");
            let central = {
                let mut archive = ZipArchive::new(std::io::Cursor::new(&bytes)).expect("archive");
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
                result.expect("ordinary DOS metadata remains supported");
            }
            std::fs::remove_file(path).expect("remove fixture package");
        }
    }

    #[test]
    fn portable_ui_manifest_is_optional_and_old_web_shape_fails_closed() {
        let mut manifest = fixture_manifest();
        let backend = parse_manifest(manifest.to_string().as_bytes()).expect("backend");
        assert!(backend.ui.is_none());

        manifest["ui"] = json!({"protocol": "portable-v1"});
        let portable = parse_manifest(manifest.to_string().as_bytes()).expect("portable UI");
        assert_eq!(portable.ui.expect("UI declaration").protocol, "portable-v1");

        manifest["entrypoints"] = json!({"background_component": COMPONENT_PATH});
        assert_eq!(
            parse_manifest(manifest.to_string().as_bytes())
                .expect_err("old background field")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
        manifest["entrypoints"] = json!({"component": COMPONENT_PATH, "ui_entry": "ui/index.html"});
        assert_eq!(
            parse_manifest(manifest.to_string().as_bytes())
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
    fn manifest_rejects_invalid_json_encoding_and_object_shape() {
        let base = fixture_manifest();
        let base_text = base.to_string();
        let mut unknown = base.clone();
        unknown["interfaces"]["unexpected"] = json!([]);
        let mut null = base.clone();
        null["ui"] = Value::Null;
        let mut array = base.clone();
        array["entrypoints"] = json!([COMPONENT_PATH]);
        for invalid in [
            b"\xff".to_vec(),
            format!("\u{feff}{base_text}").into_bytes(),
            format!("{base_text}\n{{}}").into_bytes(),
            format!(r#"{{"schema":1,{}"#, &base_text[1..]).into_bytes(),
            base_text
                .replace(
                    "\"component\":",
                    r#""component":"component/extension.wasm","comp\u006fnent":"#,
                )
                .into_bytes(),
            unknown.to_string().into_bytes(),
            null.to_string().into_bytes(),
            array.to_string().into_bytes(),
        ] {
            assert_eq!(
                parse_manifest(&invalid)
                    .expect_err("invalid manifest")
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
        }
    }

    #[test]
    fn zip_package_requires_a_root_package_json_with_json_content() {
        let component = (COMPONENT_PATH, b"\0asm\x0d\0\x01\0".as_slice());
        let toml = b"schema = 1\nid = \"dev.example.fixture\"\n";
        for (name, expected_error) in [
            ("alcomd-extension.toml", PackageErrorCode::UnsafePath),
            (MANIFEST_PATH, PackageErrorCode::ManifestInvalid),
        ] {
            let package = package_with_entries(&[(name, toml), component]);
            assert_eq!(
                inspect_extension_package(&package)
                    .expect_err("reject invalid manifest entry")
                    .code(),
                expected_error
            );
            std::fs::remove_file(package).expect("remove fixture");
        }
    }

    #[test]
    fn hostile_paths_and_unsupported_roots_fail_closed() {
        for name in ["component/../escape", "other-root/data"] {
            let path = fixture_package(&[(name, b"bad")]);
            assert_eq!(
                inspect_extension_package(&path)
                    .expect_err("hostile path")
                    .code(),
                PackageErrorCode::UnsafePath
            );
            std::fs::remove_file(path).expect("remove hostile package");
        }
    }

    #[test]
    fn case_collision_and_link_entries_fail_closed() {
        let collision = fixture_package(&[
            ("component/Panel.bin", b"first"),
            ("component/panel.bin", b"second"),
        ]);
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
    fn changing_installation_terms_changes_manifest_and_package_digests() {
        let package = |terms| {
            package_with_manifest(&[], |manifest| {
                manifest["installation_terms"] = json!({"title": "Use conditions", "text": terms});
            })
        };
        let path = package("Disposable data only.");
        let verified = inspect_extension_package(&path).expect("installation terms fixture");
        assert_eq!(
            verified
                .manifest
                .installation_terms
                .as_ref()
                .expect("installation terms fixture")
                .text,
            "Disposable data only."
        );
        let changed_path = package("Different conditions.");
        let changed = inspect_extension_package(&changed_path).expect("changed installation terms");
        assert_ne!(changed.package_digest, verified.package_digest);
        assert_ne!(changed.manifest_digest, verified.manifest_digest);
        assert_eq!(changed.component_digest, verified.component_digest);
        std::fs::remove_file(path).expect("remove installation terms fixture");
        std::fs::remove_file(changed_path).expect("remove changed installation terms fixture");
    }

    #[test]
    fn unscoped_permissions_can_be_required_or_optional_and_terms_are_bounded() {
        for permission in alcomd_application::EXTENSION_PERMISSIONS {
            for required in [false, true] {
                let mut manifest = fixture_manifest();
                manifest["permissions"] = if required {
                    json!({"required": [permission], "optional": []})
                } else {
                    json!({"required": [], "optional": [permission]})
                };
                let expected = *permission != alcomd_application::LOCAL_IPC_PERMISSION;
                assert_eq!(
                    parse_manifest(manifest.to_string().as_bytes()).is_ok(),
                    expected,
                    "{permission}"
                );
                manifest["installation_terms"] =
                    json!({"title": "Terms", "text": "Acknowledge before installing."});
                assert_eq!(
                    parse_manifest(manifest.to_string().as_bytes()).is_ok(),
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
        let text =
            include_str!("../../../extensions/first-party/alcomd-extension-discord/package.json");
        assert!(parse_manifest(text.as_bytes()).is_ok());
        let mut manifest: Value = serde_json::from_str(text).expect("Discord fixture");
        for permission in ["background.run", "projects.read", "unity.sessions.read"] {
            let mut missing = manifest.clone();
            for mode in ["required", "optional"] {
                missing["permissions"][mode]
                    .as_array_mut()
                    .expect("permissions")
                    .retain(|value| value != permission);
            }
            assert_eq!(
                parse_manifest(missing.to_string().as_bytes())
                    .expect_err(permission)
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
        }
        manifest
            .as_object_mut()
            .expect("manifest")
            .remove("local_ipc_targets");
        assert_eq!(
            parse_manifest(manifest.to_string().as_bytes())
                .expect_err("missing target")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
    }

    #[test]
    fn local_ipc_manifest_rejects_duplicate_keys_and_null_platforms() {
        let text =
            include_str!("../../../extensions/first-party/alcomd-extension-discord/package.json");
        let mut manifest: Value = serde_json::from_str(text).expect("Discord fixture");
        let target = manifest["local_ipc_targets"]["discord"].to_string();
        let original = manifest.to_string();
        let duplicate_key = original.replace(
            &format!("\"discord\":{target}"),
            &format!("\"discord\":{target},\"discord\":{target}"),
        );
        assert_ne!(original, duplicate_key);
        manifest["local_ipc_targets"]["discord"]["linux"] = Value::Null;
        for invalid in [duplicate_key, manifest.to_string()] {
            assert_eq!(
                parse_manifest(invalid.as_bytes())
                    .expect_err("invalid local IPC declaration")
                    .code(),
                PackageErrorCode::ManifestInvalid
            );
        }
    }

    #[test]
    fn tool_provider_uses_its_declared_catalogue() {
        let catalogue=br#"{"version":1,"tools":[{"name":"echo","title":"Echo","description":"Pure echo","inputSchema":{"type":"object","properties":{},"additionalProperties":false},"outputSchema":{"type":"object","properties":{},"additionalProperties":false},"uses":[]}]}"#;
        let add_mcp = |manifest: &mut Value| {
            manifest["mcp"] = json!({"tools": alcomd_application::MCP_TOOLS_PATH});
        };
        let path =
            package_with_manifest(&[(alcomd_application::MCP_TOOLS_PATH, catalogue)], add_mcp);
        assert_eq!(
            inspect_extension_package(&path)
                .expect("tool provider")
                .mcp_tools
                .len(),
            1
        );
        std::fs::remove_file(path).expect("remove fixture");
        let missing = package_with_manifest(&[], add_mcp);
        assert!(inspect_extension_package(&missing).is_err());
        std::fs::remove_file(missing).expect("remove fixture");
    }
}
