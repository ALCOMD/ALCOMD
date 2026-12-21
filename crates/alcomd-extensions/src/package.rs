use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use alcomd_application::package_archive_limits::{
    MAX_ARCHIVE_BYTES, MAX_ENTRY_BYTES, MAX_EXPANSION_RATIO, MAX_TOTAL_UNCOMPRESSED_BYTES,
};
use alcomd_application::{
    ExtensionBackend, ExtensionLocalization, ExtensionPageDeclaration, PAGES_PATH,
};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zip::{CompressionMethod, ZipArchive};

use crate::json::{Object, object, optional_object};
use crate::localization::{localizations, optional_text, valid_description, valid_display_name};

const MANIFEST_PATH: &str = "package.json";
const LICENSE_PATH: &str = "LICENSE.md";
const MAX_MANIFEST_BYTES: u64 = 128 * 1024;
pub const CURRENT_TARGET: &str = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    "windows-x86_64"
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    "linux-x86_64"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "macos-aarch64"
} else {
    // Resource-only packages have no architecture requirement.
    ""
};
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
    #[serde(default, deserialize_with = "optional_object")]
    pub backend: Option<ExtensionBackend>,
    #[serde(default, deserialize_with = "optional_object")]
    pub ui: Option<ManifestUi>,
    #[serde(default, deserialize_with = "optional_object")]
    pub mcp: Option<ManifestMcp>,
    #[serde(default, deserialize_with = "optional_object")]
    pub cli: Option<ManifestCli>,
    #[serde(default, deserialize_with = "optional_object")]
    pub resources: Option<ManifestResources>,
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

pub const RESOURCES_PATH: &str = "resources/catalog.json";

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
    pub pages: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageCatalog {
    version: u32,
    pages: Vec<ExtensionPageDeclaration>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedExtensionPackage {
    pub manifest: ExtensionManifest,
    pub resources: ExtensionResourceCatalog,
    pub(crate) resource_archive_digests: ResourceArchiveDigests,
    pub mcp_tools: Vec<alcomd_application::ToolDeclaration>,
    pub cli_commands: Vec<alcomd_application::ToolDeclaration>,
    pub pages: Vec<ExtensionPageDeclaration>,
    pub package_digest: [u8; 32],
    pub manifest_digest: [u8; 32],
}

#[derive(Clone, Debug)]
struct EntryPlan {
    index: usize,
    path: String,
    size: u64,
}

pub fn inspect_extension_package(path: &Path) -> Result<VerifiedExtensionPackage, PackageError> {
    inspect_archive(open_archive(path)?)
}

fn open_archive(path: &Path) -> Result<ZipArchive<File>, PackageError> {
    let metadata = std::fs::metadata(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_ARCHIVE_BYTES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let mut reader = File::open(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    // The ZIP reader also accepts appended bytes. Bind its selected central directory
    // and comment to the exact end of this single-disk, non-ZIP64 package.
    const FOOTER: usize = 22;
    let invalid = || error(PackageErrorCode::InvalidArchive);
    let size = reader
        .seek(SeekFrom::End(0))
        .map_err(|cause| invalid().with_source(cause))?;
    if size > MAX_ARCHIVE_BYTES {
        return Err(error(PackageErrorCode::ArchiveLimitExceeded));
    }
    let tail_size = size.min((FOOTER + usize::from(u16::MAX)) as u64);
    let mut tail = vec![0; usize::try_from(tail_size).map_err(|_| invalid())?];
    reader
        .seek(SeekFrom::Start(size - tail_size))
        .and_then(|_| reader.read_exact(&mut tail))
        .map_err(|cause| invalid().with_source(cause))?;
    let archive = ZipArchive::new(reader).map_err(|cause| {
        invalid()
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    let offset = tail
        .len()
        .checked_sub(FOOTER + archive.comment().len())
        .ok_or_else(invalid)?;
    let end = &tail[offset..];
    let count = u16::from_le_bytes([end[10], end[11]]);
    let central_size = u32::from_le_bytes(end[12..16].try_into().map_err(|_| invalid())?);
    let central_offset = u32::from_le_bytes(end[16..20].try_into().map_err(|_| invalid())?);
    if !end.starts_with(b"PK\x05\x06\0\0\0\0")
        || end[8..10] != count.to_le_bytes()
        || usize::from(count) != archive.len()
        || archive.raw_zip64_extensible_data_sector().is_some()
        || archive.offset() != 0
        || u64::from(central_offset) != archive.central_directory_start()
        || u64::from(central_offset) + u64::from(central_size) != size - end.len() as u64
        || usize::from(u16::from_le_bytes([end[20], end[21]])) != archive.comment().len()
        || &end[FOOTER..] != archive.comment()
    {
        return Err(invalid());
    }
    Ok(archive)
}

fn inspect_archive(
    mut archive: ZipArchive<File>,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let plans = preflight(&mut archive)?;
    let manifest_bytes = read_named(&mut archive, &plans, MANIFEST_PATH, MAX_MANIFEST_BYTES)?;
    let manifest = parse_package_manifest(
        &manifest_bytes,
        plans.iter().any(|entry| entry.path == LICENSE_PATH),
    )?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();

    let mut captured = BTreeMap::from([(MANIFEST_PATH.to_owned(), manifest_bytes)]);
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
    validate_layout(
        &manifest,
        &resources,
        plans.iter().map(|entry| entry.path.as_str()),
    )?;
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archive_digests,
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        pages: declarations.pages,
        package_digest,
        manifest_digest,
    })
}

pub fn extract_extension_package(
    source: &Path,
    destination: &Path,
    progress: Option<&alcomd_application::Work>,
) -> Result<VerifiedExtensionPackage, PackageError> {
    let expected_digest = inspect_extension_package(source)?.package_digest;
    if destination.exists() {
        return Err(error(PackageErrorCode::UnsafePath));
    }
    std::fs::create_dir(destination)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    let result = extract_into(source, destination, progress).and_then(|()| {
        let extracted = inspect_extension_directory(destination)?;
        if extracted.package_digest != expected_digest {
            return Err(error(PackageErrorCode::InvalidArchive));
        }
        #[cfg(unix)]
        if let Some(backend) = &extracted.manifest.backend {
            use std::os::unix::fs::PermissionsExt;
            let entry = safe_target(destination, &backend.targets[CURRENT_TARGET])?;
            std::fs::set_permissions(entry, std::fs::Permissions::from_mode(0o700))
                .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        }
        Ok(extracted)
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(destination);
    }
    result
}

pub fn inspect_extension_directory(root: &Path) -> Result<VerifiedExtensionPackage, PackageError> {
    let metadata = std::fs::symlink_metadata(root)
        .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
    if !metadata.is_dir() || link_or_reparse(&metadata) {
        return Err(error(PackageErrorCode::UnsupportedEntry));
    }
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
        MAX_MANIFEST_BYTES,
    )?;
    let manifest = parse_package_manifest(&manifest_bytes, files.contains_key(LICENSE_PATH))?;
    let manifest_digest = Sha256::digest(&manifest_bytes).into();

    let mut captured = BTreeMap::from([(MANIFEST_PATH.to_owned(), manifest_bytes)]);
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
    validate_layout(&manifest, &resources, files.keys().map(String::as_str))?;
    Ok(VerifiedExtensionPackage {
        manifest,
        resources,
        resource_archive_digests,
        mcp_tools: declarations.tools,
        cli_commands: declarations.commands,
        pages: declarations.pages,
        package_digest,
        manifest_digest,
    })
}

fn link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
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
    let mut siblings = std::collections::HashSet::new();
    for entry in entries {
        let entry = entry.map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        let metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|cause| error(PackageErrorCode::Io).with_source(cause))?;
        if link_or_reparse(&metadata) {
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
        if normalized != relative || !siblings.insert(collision) {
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

fn read_bounded_file(path: &Path, maximum: u64) -> Result<Vec<u8>, PackageError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|cause| {
        error(PackageErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    if !metadata.is_file() || link_or_reparse(&metadata) || metadata.len() > maximum {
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

fn extract_into(
    source: &Path,
    destination: &Path,
    progress: Option<&alcomd_application::Work>,
) -> Result<(), PackageError> {
    let mut archive = open_archive(source)?;
    let plans = preflight(&mut archive)?;
    if let Some(work) = progress {
        work.report(0, Some(plans.iter().map(|entry| entry.size).sum()));
    }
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
            if let Some(work) = progress {
                work.advance(count as u64);
            }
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
            || entry.external_attributes() & 0x440 != 0
            || entry
                .extra_data_fields()
                .any(|field| matches!(field, zip::ExtraField::Zip64ExtendedInformation(_)))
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
        let directory = entry.is_dir();
        if declared_directory && !directory || directory && entry.size() != 0 {
            return Err(error(PackageErrorCode::UnsupportedEntry));
        }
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

    if !plans.iter().any(|entry| entry.path == MANIFEST_PATH) {
        return Err(error(PackageErrorCode::InvalidArchive));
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
    if !directory && matches!(path, MANIFEST_PATH | LICENSE_PATH)
        || ["resources", "bin", "cli", "mcp", "ui"]
            .into_iter()
            .any(|root| {
                (directory && path == root)
                    || path
                        .strip_prefix(root)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
    {
        Ok(())
    } else {
        Err(error(PackageErrorCode::UnsafePath))
    }
}

fn validate_layout<'a>(
    manifest: &ExtensionManifest,
    resources: &ExtensionResourceCatalog,
    paths: impl Iterator<Item = &'a str>,
) -> Result<(), PackageError> {
    let files = paths.collect::<std::collections::HashSet<_>>();
    let invalid = || error(PackageErrorCode::ManifestInvalid);
    if let Some(backend) = &manifest.backend {
        if !backend.targets.contains_key(CURRENT_TARGET)
            || backend.targets.iter().any(|(target, entry)| {
                !matches!(
                    target.as_str(),
                    "windows-x86_64" | "linux-x86_64" | "macos-aarch64"
                ) || !entry.starts_with(&format!("bin/{target}/"))
                    || !files.contains(entry.as_str())
                    || (target == "windows-x86_64" && !entry.to_ascii_lowercase().ends_with(".exe"))
            })
        {
            return Err(invalid());
        }
    } else if manifest.ui.is_some()
        || manifest.cli.is_some()
        || manifest.mcp.is_some()
        || (resources.repositories.is_empty() && resources.templates.is_empty())
    {
        return Err(invalid());
    }
    for path in files {
        let valid = match path {
            MANIFEST_PATH | LICENSE_PATH => true,
            RESOURCES_PATH => manifest.resources.is_some(),
            PAGES_PATH => manifest.ui.is_some(),
            alcomd_application::CLI_COMMANDS_PATH => manifest.cli.is_some(),
            alcomd_application::MCP_TOOLS_PATH => manifest.mcp.is_some(),
            _ if path.starts_with("bin/") => manifest.backend.as_ref().is_some_and(|b| {
                path.split('/')
                    .nth(1)
                    .is_some_and(|target| b.targets.contains_key(target))
                    && path.split('/').count() >= 3
            }),
            _ => resources.templates.iter().any(|t| t.archive == path),
        };
        if !valid {
            return Err(invalid());
        }
    }
    Ok(())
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

// Maps and arbitrary JSON Schema objects would otherwise silently keep the last duplicate.
// Validate the bounded document before any conversion to serde_json::Value or BTreeMap.
fn check_json_keys(bytes: &[u8]) -> Result<(), PackageError> {
    use serde::de::{Error, MapAccess, SeqAccess, Visitor};
    struct Unique;
    impl<'de> Deserialize<'de> for Unique {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            d.deserialize_any(Unique)
        }
    }
    impl<'de> Visitor<'de> for Unique {
        type Value = Self;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON value with unique object keys")
        }
        fn visit_unit<E>(self) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_str<E>(self, _: &str) -> Result<Self, E> {
            Ok(self)
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut values: S) -> Result<Self, S::Error> {
            while values.next_element::<Self>()?.is_some() {}
            Ok(self)
        }
        fn visit_map<M: MapAccess<'de>>(self, mut values: M) -> Result<Self, M::Error> {
            let mut keys = std::collections::HashSet::new();
            while let Some(key) = values.next_key::<String>()? {
                if !keys.insert(key) {
                    return Err(M::Error::custom("duplicate JSON key"));
                }
                values.next_value::<Self>()?;
            }
            Ok(self)
        }
    }
    serde_json::from_slice::<Object<Unique>>(bytes)
        .map(|_| ())
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))
}

fn parse_manifest(bytes: &[u8]) -> Result<ExtensionManifest, PackageError> {
    check_json_keys(bytes)?;
    let text = std::str::from_utf8(bytes)
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))?;
    if text.starts_with('\u{feff}') || text.bytes().any(|byte| byte == 0) {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    let Object(manifest) = serde_json::from_str::<Object<ExtensionManifest>>(text)
        .map_err(|cause| error(PackageErrorCode::ManifestInvalid).with_source(cause))?;
    if manifest.schema != 1
        || manifest.api != 1
        || !valid_extension_id(&manifest.id)
        || manifest.version.len() > 128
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
        || manifest
            .resources
            .as_ref()
            .is_some_and(|item| item.catalog != RESOURCES_PATH)
        || manifest
            .ui
            .as_ref()
            .is_some_and(|ui| ui.pages != PAGES_PATH)
        || manifest
            .installation_terms
            .as_ref()
            .is_some_and(|terms| !terms.valid())
    {
        return Err(error(PackageErrorCode::ManifestInvalid));
    }
    Ok(manifest)
}

type ResourceArchiveDigests = BTreeMap<String, [u8; 32]>;
type PackageDigests = ([u8; 32], ResourceArchiveDigests);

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
    path.strip_prefix("resources/templates/")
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
        let mut archive = open_archive(path)?;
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
    if &package.package_digest != package_digest
        || !package
            .resources
            .templates
            .iter()
            .any(|template| template.archive == archive)
    {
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

fn error(code: PackageErrorCode) -> PackageError {
    PackageError {
        code,
        context: alcomd_application::TechnicalErrorContext::default(),
    }
}

struct EntryDeclarations {
    tools: Vec<alcomd_application::ToolDeclaration>,
    commands: Vec<alcomd_application::ToolDeclaration>,

    pages: Vec<ExtensionPageDeclaration>,
}
fn read_entry_declarations(
    manifest: &ExtensionManifest,
    mut read: impl FnMut(&str) -> Result<Vec<u8>, PackageError>,
) -> Result<EntryDeclarations, PackageError> {
    use alcomd_application::{
        CLI_COMMANDS_PATH, CliCommandDeclarations, MCP_TOOLS_PATH, ToolDeclarations,
    };
    let invalid = || error(PackageErrorCode::ManifestInvalid);
    let mut read = |path: &str| {
        let bytes = read(path)?;
        check_json_keys(&bytes)?;
        Ok::<_, PackageError>(bytes)
    };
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

    let pages = if manifest.ui.is_some() {
        let catalog: PageCatalog =
            serde_json::from_slice(&read(PAGES_PATH)?).map_err(|_| invalid())?;
        let mut ids = std::collections::HashSet::new();
        if catalog.version != 1
            || catalog.pages.is_empty()
            || catalog.pages.len() > 32
            || catalog.pages.iter().any(|p| {
                !ids.insert(&p.id)
                    || !alcomd_application::valid_entry_name(&p.id)
                    || !valid_display_name(&p.title)
                    || p.components.is_empty()
                    || p.components.len() > 64
                    || p.components
                        .iter()
                        .any(|name| !alcomd_application::valid_entry_name(name))
                    || p.components
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        != p.components.len()
            })
        {
            return Err(invalid());
        }
        catalog.pages
    } else {
        vec![]
    };
    Ok(EntryDeclarations {
        tools,
        commands,
        pages,
    })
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

    const TEST_PROGRAM: &str = if cfg!(windows) {
        "bin/windows-x86_64/fixture.exe"
    } else if cfg!(target_os = "macos") {
        "bin/macos-aarch64/fixture"
    } else {
        "bin/linux-x86_64/fixture"
    };
    const PROGRAM_BYTES: &[u8] = b"fixture backend bytes";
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
        let archive = "resources/templates/sample.alcomdtemplate";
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
        extract_extension_package(&package, &directory, None).expect("extract checked resources");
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
            "backend": {"mode":"on_demand","targets":{(CURRENT_TARGET):TEST_PROGRAM}}
        })
    }

    #[test]
    fn backend_modes_match_manifest_and_native_protocol() {
        let manifest: Value = serde_json::from_str(include_str!(
            "../../../specs/extensions/manifest-v1.schema.json"
        ))
        .expect("manifest schema");
        let protocol: Value = serde_json::from_str(include_str!(
            "../../../specs/extensions/native-protocol-v1.schema.json"
        ))
        .expect("native schema");
        let modes = json!(["on_demand", "follow_core"]);
        assert_eq!(
            manifest["properties"]["backend"]["properties"]["mode"]["enum"],
            modes
        );
        assert_eq!(protocol["$defs"]["runMode"]["enum"], modes);
        let mut data = fixture_manifest();
        for mode in ["on_demand", "follow_core", "resource", "unknown"] {
            data["backend"]["mode"] = json!(mode);
            assert_eq!(
                parse_manifest(&serde_json::to_vec(&data).expect("manifest")).is_ok(),
                matches!(mode, "on_demand" | "follow_core"),
                "{mode}"
            );
        }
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
            (TEST_PROGRAM, PROGRAM_BYTES),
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
        let path = fixture_package(&[(
            &format!("bin/{CURRENT_TARGET}/payload.bin"),
            b"other content",
        )]);
        let package = inspect_extension_package(&path).expect("verify package");
        assert_eq!(package.manifest.id, "dev.example.fixture");
        assert_eq!(package.manifest.version, "1.0.0");
        assert_eq!(package.manifest.api, 1);
        let extracted = temporary_path("extracted-package");
        let from_directory =
            extract_extension_package(&path, &extracted, None).expect("extract package");
        let manifest = std::fs::read(extracted.join(MANIFEST_PATH)).expect("manifest");
        let entries = [
            (MANIFEST_PATH, manifest.as_slice()),
            (TEST_PROGRAM, PROGRAM_BYTES),
            (
                &format!("bin/{CURRENT_TARGET}/payload.bin"),
                b"other content".as_slice(),
            ),
        ];
        assert_eq!(package.package_digest, canonical_for(&entries));
        assert_eq!(from_directory, package);
        std::fs::write(
            extracted.join(format!("bin/{CURRENT_TARGET}/payload.bin")),
            b"changed content",
        )
        .expect("change payload");
        let changed = inspect_extension_directory(&extracted).expect("verify changed package");
        assert_ne!(changed.package_digest, package.package_digest);
        assert_eq!(changed.manifest, package.manifest);
        std::fs::remove_dir_all(extracted).expect("remove extracted package");
        std::fs::remove_file(path).expect("remove package");
    }

    #[test]
    fn package_accepts_entries_between_the_old_and_shared_expansion_ratios() {
        let payload = &format!("bin/{CURRENT_TARGET}/compressible.txt");
        let path = temporary_path("package-expansion-ratio");
        let mut zip = zip::ZipWriter::new(File::create(&path).expect("create archive"));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(MANIFEST_PATH, stored).expect("manifest");
        zip.write_all(fixture_manifest().to_string().as_bytes())
            .expect("manifest bytes");
        zip.start_file(TEST_PROGRAM, stored).expect("component");
        zip.write_all(PROGRAM_BYTES).expect("component bytes");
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
        let payload_path = &format!("bin/{CURRENT_TARGET}/payload.bin");
        let payload_size = 32 * 1024 * 1024 + 1;
        let license = "MIT ".repeat(20_000);
        let path = package_with_manifest(&[(payload_path, &vec![0; payload_size])], |manifest| {
            manifest["license"] = license.clone().into();
        });
        let directory = temporary_path("large-package-files");
        let package =
            extract_extension_package(&path, &directory, None).expect("files within package size");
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
        let package = extract_extension_package(&path, &directory, None)
            .expect("package with a license file");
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
            [(
                format!("bin/{CURRENT_TARGET}/LICENSE.md").as_str(),
                b"License text".as_slice(),
            )]
            .as_slice(),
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
        let name = &format!("bin/{CURRENT_TARGET}/a");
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
            let name = &format!("bin/{CURRENT_TARGET}/member");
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
    fn manifest_rejects_invalid_json_encoding_and_object_shape() {
        let base = fixture_manifest();
        let base_text = base.to_string();
        let mut unknown = base.clone();
        unknown["backend"]["unexpected"] = json!([]);
        let mut null = base.clone();
        null["ui"] = Value::Null;
        let mut array = base.clone();
        array["backend"] = json!([TEST_PROGRAM]);
        for invalid in [
            b"\xff".to_vec(),
            format!("\u{feff}{base_text}").into_bytes(),
            format!("{base_text}\n{{}}").into_bytes(),
            format!(r#"{{"schema":1,{}"#, &base_text[1..]).into_bytes(),
            base_text
                .replace("\"mode\":", r#""mode":"follow_core","m\u006fde":"#)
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
        let component = (TEST_PROGRAM, PROGRAM_BYTES);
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
        for name in [
            &format!("bin/{CURRENT_TARGET}/../escape"),
            "other-root/data",
        ] {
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
            (&format!("bin/{CURRENT_TARGET}/Panel.bin"), b"first"),
            (&format!("bin/{CURRENT_TARGET}/panel.bin"), b"second"),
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
            (TEST_PROGRAM, b"component".as_slice()),
        ] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .expect("required entry");
            writer.write_all(content).expect("required content");
        }
        writer
            .add_symlink(
                format!("bin/{CURRENT_TARGET}/link"),
                "target",
                SimpleFileOptions::default(),
            )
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
        assert_eq!(changed.manifest.backend, verified.manifest.backend);
        std::fs::remove_file(path).expect("remove installation terms fixture");
        std::fs::remove_file(changed_path).expect("remove changed installation terms fixture");
    }

    #[test]
    fn pure_resources_exclude_program_files_and_dynamic_entries() {
        let mut manifest = fixture_manifest();
        manifest
            .as_object_mut()
            .expect("manifest")
            .remove("backend");
        manifest["resources"] = json!({"catalog":RESOURCES_PATH});
        let bytes = serde_json::to_vec(&manifest).expect("encode");
        let catalog=br#"{"repositories":[{"key":"main","url":"https://example.test/index.json"}],"templates":[]}"#;
        let mut entries = vec![
            (MANIFEST_PATH, bytes.as_slice()),
            (RESOURCES_PATH, catalog.as_slice()),
        ];
        let path = package_with_entries(&entries);
        assert!(
            inspect_extension_package(&path)
                .expect("pure resource")
                .manifest
                .backend
                .is_none()
        );
        std::fs::remove_file(path).expect("remove");
        entries.push((TEST_PROGRAM, PROGRAM_BYTES));
        let path = package_with_entries(&entries);
        assert!(inspect_extension_package(&path).is_err());
        std::fs::remove_file(path).expect("remove");
    }

    #[test]
    fn native_package_requires_declared_current_target_and_strict_pages() {
        for change in [
            json!({}),
            json!({"unknown":"bin/unknown/a"}),
            json!({(CURRENT_TARGET):"bin/../outside"}),
        ] {
            let path = package_with_manifest(&[], |m| m["backend"]["targets"] = change);
            assert!(inspect_extension_package(&path).is_err());
            std::fs::remove_file(path).expect("remove");
        }
        let page = json!({"id":"inspect","title":"Inspect","components":["file","table"]});
        for (pages, ok) in [
            (json!([page]), true),
            (json!([page, page]), false),
            (json!([]), false),
        ] {
            let bytes = serde_json::to_vec(&json!({"version":1,"pages":pages})).expect("encode");
            let path = package_with_manifest(&[(PAGES_PATH, &bytes)], |m| {
                m["ui"] = json!({"pages":PAGES_PATH})
            });
            assert_eq!(inspect_extension_package(&path).is_ok(), ok);
            std::fs::remove_file(path).expect("remove");
        }
    }

    #[test]
    fn archive_end_and_regular_entries_are_checked_before_installation() {
        let path = fixture_package(&[]);
        let original = std::fs::read(&path).expect("archive");
        let mut bytes = original.clone();
        bytes.extend(b"appended data");
        std::fs::write(&path, bytes).expect("trailing bytes");
        assert!(inspect_extension_package(&path).is_err());
        // A normal comment is part of the archive and remains accepted.
        let mut bytes = original.clone();
        let end = bytes.len();
        bytes[end - 2..].copy_from_slice(&3_u16.to_le_bytes());
        bytes.extend(b"zip");
        std::fs::write(&path, bytes).expect("valid comment");
        inspect_extension_package(&path).expect("package with comment");
        let mut bytes = original;
        let central = {
            let mut zip = ZipArchive::new(std::io::Cursor::new(&bytes)).expect("archive");
            usize::try_from(
                zip.by_name(TEST_PROGRAM)
                    .expect("program")
                    .central_header_start(),
            )
            .expect("central directory offset")
        };
        bytes[central + 39] |= 4; // FILE_ATTRIBUTE_REPARSE_POINT
        std::fs::write(&path, bytes).expect("reparse point");
        assert_eq!(
            inspect_extension_package(&path)
                .expect_err("reparse entry")
                .code(),
            PackageErrorCode::UnsupportedEntry
        );
        let file = File::create(&path).expect("zip64 archive");
        let mut writer = zip::ZipWriter::new(file);
        writer.set_raw_zip64_extensible_data_sector(vec![0; 8].into_boxed_slice());
        for (name, value) in [
            (MANIFEST_PATH, fixture_manifest().to_string().as_bytes()),
            (TEST_PROGRAM, PROGRAM_BYTES),
        ] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .expect("entry");
            writer.write_all(value).expect("contents");
        }
        writer.finish().expect("archive");
        assert!(inspect_extension_package(&path).is_err());
        std::fs::remove_file(path).expect("remove");
    }

    #[test]
    fn duplicate_backend_targets_and_nested_tool_schema_keys_are_rejected() {
        let target = format!(r#""{CURRENT_TARGET}":"{TEST_PROGRAM}""#);
        let raw = fixture_manifest()
            .to_string()
            .replace(&target, &format!("{target},{target}"));
        assert_eq!(
            parse_manifest(raw.as_bytes())
                .expect_err("duplicate target")
                .code(),
            PackageErrorCode::ManifestInvalid
        );
        for (kind, key, path) in [
            ("cli", "commands", alcomd_application::CLI_COMMANDS_PATH),
            ("mcp", "tools", alcomd_application::MCP_TOOLS_PATH),
        ] {
            for field in ["inputSchema", "outputSchema"] {
                let mut entry = json!({"name":"inspect","title":"Inspect","description":"Inspect package",
                    "inputSchema":{"type":"object"},"outputSchema":{"type":"object"}});
                entry[field] = json!({"type":"object", "properties":{"name":{"type":"string"}}});
                let raw = json!({"version":1,(key):[entry]}).to_string().replace(
                    r#""type":"string""#,
                    r#""type":"number","t\u0079pe":"string""#,
                );
                let archive = package_with_manifest(&[(path, raw.as_bytes())], |manifest| {
                    manifest[kind] = json!({(key):path});
                });
                assert_eq!(
                    inspect_extension_package(&archive)
                        .expect_err("duplicate child key")
                        .code(),
                    PackageErrorCode::ManifestInvalid
                );
                std::fs::remove_file(archive).expect("remove");
            }
        }
    }

    #[test]
    fn declarations_share_a_handler_but_are_registered_independently() {
        let entry = json!({"name":"inspect","handler":"parse","title":"Inspect","description":"Read a package",
            "inputSchema":{"type":"object"},"outputSchema":{"type":"object"}});
        let cli = serde_json::to_vec(&json!({"version":1,"commands":[entry]})).expect("cli");
        let mcp = serde_json::to_vec(&json!({"version":1,"tools":[entry]})).expect("tools");
        let path = package_with_manifest(
            &[("cli/commands.json", &cli), ("mcp/tools.json", &mcp)],
            |m| {
                m["cli"] = json!({"commands":"cli/commands.json"});
                m["mcp"] = json!({"tools":"mcp/tools.json"});
            },
        );
        let verified = inspect_extension_package(&path).expect("verified");
        assert_eq!(verified.mcp_tools, verified.cli_commands);
        assert_eq!(verified.mcp_tools[0].handler.as_deref(), Some("parse"));
        std::fs::remove_file(path).expect("remove");
    }
}
