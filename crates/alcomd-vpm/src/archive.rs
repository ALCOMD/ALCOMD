use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use zip::CompressionMethod;
use zip::ZipArchive;

pub use alcomd_application::package_archive_limits::{
    MAX_ARCHIVE_BYTES, MAX_ENTRY_BYTES, MAX_EXPANSION_RATIO, MAX_TOTAL_UNCOMPRESSED_BYTES,
};
pub const MAX_ARCHIVE_ENTRIES: usize = 65_536;
pub const MAX_PATH_DEPTH: usize = 64;
pub const MAX_NORMALIZED_PATH_BYTES: usize = 1_024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArchiveLimits {
    pub archive_bytes: u64,
    pub entries: usize,
    pub entry_bytes: u64,
    pub total_uncompressed_bytes: u64,
    pub path_depth: usize,
    pub normalized_path_bytes: usize,
    pub expansion_ratio: u64,
}

impl ArchiveLimits {
    #[must_use]
    pub const fn package() -> Self {
        Self {
            archive_bytes: MAX_ARCHIVE_BYTES,
            entries: MAX_ARCHIVE_ENTRIES,
            entry_bytes: MAX_ENTRY_BYTES,
            total_uncompressed_bytes: MAX_TOTAL_UNCOMPRESSED_BYTES,
            path_depth: MAX_PATH_DEPTH,
            normalized_path_bytes: MAX_NORMALIZED_PATH_BYTES,
            expansion_ratio: MAX_EXPANSION_RATIO,
        }
    }

    #[must_use]
    pub const fn backup() -> Self {
        Self {
            archive_bytes: 68_719_476_736,
            entries: 500_000,
            entry_bytes: 34_359_738_368,
            total_uncompressed_bytes: 137_438_953_472,
            path_depth: 128,
            normalized_path_bytes: 1_024,
            expansion_ratio: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveErrorCode {
    Invalid,
    UnsupportedCompression,
    Encrypted,
    UnsafePath,
    LinkOrSpecialFile,
    PathCollision,
    QuotaExceeded,
    Io,
}

#[derive(Debug)]
pub struct ArchiveError {
    code: ArchiveErrorCode,
    context: alcomd_application::TechnicalErrorContext,
}

impl ArchiveError {
    #[must_use]
    pub fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.context = self.context.with_source(source);
        self
    }
    #[must_use]
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.context = self.context.with_path(path);
        self
    }
    #[must_use]
    pub fn path(&self) -> Option<&str> {
        self.context.path.as_deref()
    }

    #[must_use]
    pub const fn code(&self) -> ArchiveErrorCode {
        self.code
    }
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "package archive rejected: {:?}", self.code)?;
        if let Some(path) = self.context.path.as_deref() {
            write!(formatter, " at {path}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ArchiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.context.source_error()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveEntry {
    pub index: usize,
    pub relative_path: PathBuf,
    pub directory: bool,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchivePreflight {
    pub entries: Vec<ArchiveEntry>,
    pub total_uncompressed_bytes: u64,
}

pub fn preflight_archive(path: &Path) -> Result<ArchivePreflight, ArchiveError> {
    preflight_archive_with_limits(path, ArchiveLimits::package())
}

pub fn preflight_archive_with_limits(
    path: &Path,
    limits: ArchiveLimits,
) -> Result<ArchivePreflight, ArchiveError> {
    let metadata = std::fs::metadata(path).map_err(|cause| {
        archive_error(ArchiveErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    if !metadata.is_file() || metadata.len() > limits.archive_bytes {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    let file = File::open(path).map_err(|cause| {
        archive_error(ArchiveErrorCode::Io)
            .with_source(cause)
            .with_path(path.display().to_string())
    })?;
    preflight_reader(file, limits)
}

pub fn extract_archive(
    archive_path: &Path,
    destination: &Path,
) -> Result<ArchivePreflight, ArchiveError> {
    extract_archive_with_limits(archive_path, destination, ArchiveLimits::package())
}

pub fn extract_archive_with_limits(
    archive_path: &Path,
    destination: &Path,
    limits: ArchiveLimits,
) -> Result<ArchivePreflight, ArchiveError> {
    extract_archive_checked(archive_path, destination, limits, |_| Ok(()), None)
}

pub(crate) fn extract_archive_checked(
    archive_path: &Path,
    destination: &Path,
    limits: ArchiveLimits,
    validate: impl FnOnce(&ArchivePreflight) -> Result<(), ArchiveErrorCode>,
    progress: Option<&alcomd_application::Work>,
) -> Result<ArchivePreflight, ArchiveError> {
    let mut file = File::open(archive_path)
        .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
    extract_archive_from_file(&mut file, destination, limits, validate, || false, progress)
}

pub(crate) fn extract_archive_from_file(
    file: &mut File,
    destination: &Path,
    limits: ArchiveLimits,
    validate: impl FnOnce(&ArchivePreflight) -> Result<(), ArchiveErrorCode>,
    cancelled: impl Fn() -> bool,
    progress: Option<&alcomd_application::Work>,
) -> Result<ArchivePreflight, ArchiveError> {
    validate_empty_destination(destination)?;
    let metadata = file
        .metadata()
        .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
    if !metadata.is_file() || metadata.len() > limits.archive_bytes {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    let mut archive = ZipArchive::new(file)
        .map_err(|cause| archive_error(ArchiveErrorCode::Invalid).with_source(cause))?;
    let preflight = preflight_zip(&mut archive, limits)?;
    validate(&preflight).map_err(archive_error)?;
    if let Some(work) = progress {
        work.inventory(
            preflight.total_uncompressed_bytes,
            preflight.entries.len() as u64,
        );
    }
    let mut streamed_total = 0_u64;
    for planned in &preflight.entries {
        check_cancelled(&cancelled)
            .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
        let mut entry = archive
            .by_index(planned.index)
            .map_err(|cause| archive_error(ArchiveErrorCode::Invalid).with_source(cause))?;
        if entry.name_raw() != normalized_archive_name(&entry)?.as_bytes()
            && std::str::from_utf8(entry.name_raw()).is_err()
        {
            return Err(archive_error(ArchiveErrorCode::UnsafePath));
        }
        let target = destination.join(&planned.relative_path);
        if planned.directory {
            create_directory_path(destination, &planned.relative_path)?;
            if let Some(work) = progress {
                work.finish_entry();
            }
            continue;
        }
        let parent = planned
            .relative_path
            .parent()
            .unwrap_or_else(|| Path::new(""));
        create_directory_path(destination, parent)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
        let copied = copy_bounded(
            &mut CancelCheckedRead(&mut entry, &cancelled, progress),
            &mut output,
            planned.uncompressed_size,
            limits.entry_bytes,
        )?;
        if copied != planned.uncompressed_size {
            return Err(archive_error(ArchiveErrorCode::Invalid));
        }
        streamed_total = streamed_total
            .checked_add(copied)
            .filter(|total| *total <= limits.total_uncompressed_bytes)
            .ok_or_else(|| archive_error(ArchiveErrorCode::QuotaExceeded))?;
        output
            .flush()
            .and_then(|()| output.sync_all())
            .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
        if let Some(work) = progress {
            work.finish_entry();
        }
    }
    if streamed_total
        != preflight
            .entries
            .iter()
            .filter(|entry| !entry.directory)
            .map(|entry| entry.uncompressed_size)
            .sum::<u64>()
    {
        return Err(archive_error(ArchiveErrorCode::Invalid));
    }
    sync_tree_directories(destination, &preflight.entries)?;
    Ok(preflight)
}

struct CancelCheckedRead<'a, R, C>(R, C, Option<&'a alcomd_application::Work>);

impl<R: Read, C: Fn() -> bool> Read for CancelCheckedRead<'_, R, C> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        check_cancelled(&self.1)?;
        let read = self.0.read(buffer)?;
        if let Some(work) = self.2 {
            work.advance(read as u64);
        }
        Ok(read)
    }
}

fn check_cancelled(cancelled: impl Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        // Interrupted would be retried by io::copy.
        return Err(io::Error::other("archive extraction cancelled"));
    }
    Ok(())
}

fn preflight_reader<R: Read + Seek>(
    reader: R,
    limits: ArchiveLimits,
) -> Result<ArchivePreflight, ArchiveError> {
    let mut archive = ZipArchive::new(reader)
        .map_err(|cause| archive_error(ArchiveErrorCode::Invalid).with_source(cause))?;
    preflight_zip(&mut archive, limits)
}

pub(crate) fn preflight_zip<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    limits: ArchiveLimits,
) -> Result<ArchivePreflight, ArchiveError> {
    if archive.len() > limits.entries {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut total = 0_u64;
    let mut normalized_paths = BTreeMap::<String, bool>::new();
    let mut explicit_paths = BTreeSet::<PathBuf>::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|cause| archive_error(ArchiveErrorCode::Invalid).with_source(cause))?;
        validate_entry_type(&entry)?;
        let raw_name = std::str::from_utf8(entry.name_raw())
            .map_err(|cause| archive_error(ArchiveErrorCode::UnsafePath).with_source(cause))?;
        let decoded_name = entry
            .name()
            .map_err(|cause| archive_error(ArchiveErrorCode::UnsafePath).with_source(cause))?;
        if raw_name != decoded_name.as_ref() {
            return Err(archive_error(ArchiveErrorCode::UnsafePath));
        }
        let (relative_path, collision_key) = normalize_path(raw_name, limits)?;
        let directory = entry.is_dir();
        validate_collision(
            &relative_path,
            &collision_key,
            directory,
            &mut normalized_paths,
            &mut explicit_paths,
        )?;
        let uncompressed_size = entry.size();
        let compressed_size = entry.compressed_size();
        if uncompressed_size > limits.entry_bytes
            || expansion_ratio_exceeded(uncompressed_size, compressed_size, limits.expansion_ratio)
        {
            return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
        }
        total = total
            .checked_add(uncompressed_size)
            .filter(|total| *total <= limits.total_uncompressed_bytes)
            .ok_or_else(|| archive_error(ArchiveErrorCode::QuotaExceeded))?;
        entries.push(ArchiveEntry {
            index,
            relative_path,
            directory,
            compressed_size,
            uncompressed_size,
        });
    }
    Ok(ArchivePreflight {
        entries,
        total_uncompressed_bytes: total,
    })
}

fn validate_entry_type<R: Read>(entry: &zip::read::ZipFile<'_, R>) -> Result<(), ArchiveError> {
    if entry.encrypted() {
        return Err(archive_error(ArchiveErrorCode::Encrypted));
    }
    if !matches!(
        entry.compression(),
        CompressionMethod::Stored | CompressionMethod::Deflated
    ) {
        return Err(archive_error(ArchiveErrorCode::UnsupportedCompression));
    }
    // DOS mode projection ignores the encoded Unix type in ZIP 9. Preserve
    // rejection of declared links and special files as well as interpreted types.
    for mode in [Some(entry.external_attributes() >> 16), entry.unix_mode()]
        .into_iter()
        .flatten()
    {
        let file_type = mode & 0o170000;
        let valid = file_type == 0 || file_type == 0o040000 || file_type == 0o100000;
        if !valid || (entry.is_dir() && file_type == 0o100000) {
            return Err(archive_error(ArchiveErrorCode::LinkOrSpecialFile));
        }
    }
    Ok(())
}

fn normalized_archive_name<R: Read>(
    entry: &zip::read::ZipFile<'_, R>,
) -> Result<String, ArchiveError> {
    std::str::from_utf8(entry.name_raw())
        .map(str::to_owned)
        .map_err(|cause| archive_error(ArchiveErrorCode::UnsafePath).with_source(cause))
}

pub(crate) fn normalize_path(
    raw: &str,
    limits: ArchiveLimits,
) -> Result<(PathBuf, String), ArchiveError> {
    if raw.is_empty()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.bytes().any(|byte| byte == 0 || byte.is_ascii_control())
    {
        return Err(archive_error(ArchiveErrorCode::UnsafePath));
    }
    let normalized_separators = raw.replace('\\', "/");
    let trimmed = normalized_separators
        .strip_suffix('/')
        .unwrap_or(&normalized_separators);
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.split('/').any(|segment| segment.is_empty())
    {
        return Err(archive_error(ArchiveErrorCode::UnsafePath));
    }
    let segments = trimmed.split('/').collect::<Vec<_>>();
    if segments.len() > limits.path_depth {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    for segment in &segments {
        validate_segment(segment)?;
    }
    let normalized = segments
        .iter()
        .map(|segment| segment.nfc().collect::<String>())
        .collect::<Vec<_>>()
        .join("/");
    if normalized.len() > limits.normalized_path_bytes {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    let collision_key = normalized.to_lowercase();
    Ok((PathBuf::from(normalized), collision_key))
}

pub(crate) fn validate_segment(segment: &str) -> Result<(), ArchiveError> {
    if matches!(segment, "." | "..")
        || segment.contains(':')
        || segment.ends_with('.')
        || segment.ends_with(' ')
    {
        return Err(archive_error(ArchiveErrorCode::UnsafePath));
    }
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9'));
    if reserved {
        return Err(archive_error(ArchiveErrorCode::UnsafePath));
    }
    Ok(())
}

pub(crate) fn validate_collision(
    path: &Path,
    collision_key: &str,
    directory: bool,
    normalized_paths: &mut BTreeMap<String, bool>,
    explicit_paths: &mut BTreeSet<PathBuf>,
) -> Result<(), ArchiveError> {
    if normalized_paths
        .insert(collision_key.to_owned(), directory)
        .is_some()
        || !explicit_paths.insert(path.to_path_buf())
    {
        return Err(archive_error(ArchiveErrorCode::PathCollision));
    }
    let mut ancestor = path.parent();
    while let Some(parent) = ancestor {
        if parent.as_os_str().is_empty() {
            break;
        }
        let key = parent.to_string_lossy().replace('\\', "/").to_lowercase();
        if normalized_paths.get(&key) == Some(&false) {
            return Err(archive_error(ArchiveErrorCode::PathCollision));
        }
        ancestor = parent.parent();
    }
    if !directory {
        let prefix = format!("{collision_key}/");
        if normalized_paths
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(key, _)| key.starts_with(&prefix))
        {
            return Err(archive_error(ArchiveErrorCode::PathCollision));
        }
    }
    Ok(())
}

fn expansion_ratio_exceeded(uncompressed: u64, compressed: u64, limit: u64) -> bool {
    if uncompressed == 0 {
        false
    } else if compressed == 0 {
        true
    } else {
        uncompressed > compressed.saturating_mul(limit)
    }
}

fn validate_empty_destination(destination: &Path) -> Result<(), ArchiveError> {
    let metadata = std::fs::symlink_metadata(destination).map_err(|cause| {
        archive_error(ArchiveErrorCode::Io)
            .with_source(cause)
            .with_path(destination.display().to_string())
    })?;
    if !metadata.is_dir() || is_link_or_reparse(&metadata) {
        return Err(archive_error(ArchiveErrorCode::UnsafePath));
    }
    if std::fs::read_dir(destination)
        .map_err(|cause| {
            archive_error(ArchiveErrorCode::Io)
                .with_source(cause)
                .with_path(destination.display().to_string())
        })?
        .next()
        .is_some()
    {
        return Err(archive_error(ArchiveErrorCode::PathCollision));
    }
    Ok(())
}

fn create_directory_path(root: &Path, relative: &Path) -> Result<(), ArchiveError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.is_dir() && !is_link_or_reparse(&metadata) => {}
            Ok(_) => return Err(archive_error(ArchiveErrorCode::UnsafePath)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                std::fs::create_dir(&current)
                    .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
                let metadata = std::fs::symlink_metadata(&current)
                    .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
                if !metadata.is_dir() || is_link_or_reparse(&metadata) {
                    return Err(archive_error(ArchiveErrorCode::UnsafePath));
                }
            }
            Err(_) => return Err(archive_error(ArchiveErrorCode::Io)),
        }
    }
    Ok(())
}

fn copy_bounded<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    expected: u64,
    maximum: u64,
) -> Result<u64, ArchiveError> {
    let mut limited = reader.take(expected.saturating_add(1));
    let copied = io::copy(&mut limited, writer)
        .map_err(|cause| archive_error(ArchiveErrorCode::Io).with_source(cause))?;
    if copied > expected || copied > maximum {
        return Err(archive_error(ArchiveErrorCode::QuotaExceeded));
    }
    Ok(copied)
}

fn sync_tree_directories(root: &Path, entries: &[ArchiveEntry]) -> Result<(), ArchiveError> {
    let mut directories = entries
        .iter()
        .flat_map(|entry| entry.relative_path.ancestors().skip(1))
        .map(|relative| root.join(relative))
        .collect::<BTreeSet<_>>();
    directories.insert(root.to_path_buf());
    for directory in directories.into_iter().rev() {
        alcomd_platform::sync_directory(&directory).map_err(|cause| {
            archive_error(ArchiveErrorCode::Io)
                .with_source(cause)
                .with_path(root.display().to_string())
        })?;
    }
    Ok(())
}

#[cfg(windows)]
fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(unix)]
fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn archive_error(code: ArchiveErrorCode) -> ArchiveError {
    ArchiveError {
        code,
        context: alcomd_application::TechnicalErrorContext::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, SeekFrom};
    use std::sync::atomic::{AtomicU64, Ordering};
    use zip::write::SimpleFileOptions;

    static NEXT_TEMPORARY_PATH: AtomicU64 = AtomicU64::new(0);

    fn temporary_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "alcomd-m4-archive-{name}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos(),
            NEXT_TEMPORARY_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn archive_with(entries: &[(&str, &[u8])]) -> (PathBuf, PathBuf) {
        let archive_path = temporary_path("input.zip");
        let destination = temporary_path("output");
        let file = File::create(&archive_path).expect("create archive");
        let mut writer = zip::ZipWriter::new(file);
        for (name, bytes) in entries {
            writer
                .start_file(
                    *name,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("entry");
            writer.write_all(bytes).expect("content");
        }
        writer.finish().expect("finish archive");
        std::fs::create_dir(&destination).expect("destination");
        (archive_path, destination)
    }

    struct CountedReader<'a> {
        inner: Cursor<&'a [u8]>,
        bytes_read: usize,
        seeks: usize,
    }

    impl Read for CountedReader<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.bytes_read += read;
            Ok(read)
        }
    }

    impl Seek for CountedReader<'_> {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            self.seeks += 1;
            self.inner.seek(position)
        }
    }

    fn archive_with_false_end_records(headers: usize, distinct_offsets: bool) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..headers {
            writer
                .start_file(
                    format!("entry-{index:02}"),
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .expect("valid central directory entry");
        }
        let mut bytes = writer
            .finish()
            .expect("complete source archive")
            .into_inner();
        let end = bytes.len() - 22;
        assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
        let directory_start =
            u32::from_le_bytes(bytes[end + 16..end + 20].try_into().expect("CD offset")) as usize;
        let mut positions = Vec::with_capacity(headers);
        let mut position = directory_start;
        for _ in 0..headers {
            assert_eq!(&bytes[position..position + 4], b"PK\x01\x02");
            positions.push(position);
            let variable_bytes = [28, 30, 32]
                .into_iter()
                .map(|field| {
                    usize::from(u16::from_le_bytes(
                        bytes[position + field..position + field + 2]
                            .try_into()
                            .expect("central variable length"),
                    ))
                })
                .sum::<usize>();
            position += 46 + variable_bytes;
        }
        assert_eq!(position, end);
        bytes.truncate(end);
        // Every candidate has a non-abutting directory and claims one header
        // beyond a valid chain, so parsing must consider the earlier records.
        bytes.extend_from_slice(&[0xff; 16]);
        for candidate in 0..headers {
            let first = if distinct_offsets { candidate } else { 0 };
            let entries = u16::try_from(headers - first + 1).expect("small entry count");
            let directory_bytes = u32::try_from(end - positions[first]).expect("small directory");
            let directory_offset = u32::try_from(positions[first]).expect("small offset");
            bytes.extend_from_slice(b"PK\x05\x06");
            bytes.extend_from_slice(&0_u16.to_le_bytes());
            bytes.extend_from_slice(&0_u16.to_le_bytes());
            bytes.extend_from_slice(&entries.to_le_bytes());
            bytes.extend_from_slice(&entries.to_le_bytes());
            bytes.extend_from_slice(&directory_bytes.to_le_bytes());
            bytes.extend_from_slice(&directory_offset.to_le_bytes());
            bytes.extend_from_slice(&0_u16.to_le_bytes());
        }
        bytes
    }

    fn assert_end_record_work_is_bounded(distinct_offsets: bool) {
        for headers in [16, 32, 64] {
            let bytes = archive_with_false_end_records(headers, distinct_offsets);
            assert!(
                bytes.len() < 12 * 1024,
                "the regression fixture stays small"
            );
            let mut reader = CountedReader {
                inner: Cursor::new(&bytes),
                bytes_read: 0,
                seeks: 0,
            };
            assert_eq!(
                preflight_reader(&mut reader, ArchiveLimits::package())
                    .expect_err("all EOCD candidates have a truncated directory")
                    .code(),
                ArchiveErrorCode::Invalid
            );
            eprintln!(
                "EOCD work: distinct_offsets={distinct_offsets} headers={headers} input={} read={} seeks={}",
                bytes.len(),
                reader.bytes_read,
                reader.seeks
            );
            // Count actual work rather than elapsed time. Both bounds scale
            // with the input and reject repeatedly walking an O(n^2) chain.
            assert!(reader.bytes_read <= 8 * bytes.len() + 1024);
            assert!(reader.seeks <= 32 * headers + 64);
        }
    }

    #[test]
    fn repeated_eocd_shared_directory_has_bounded_preflight_work() {
        assert_end_record_work_is_bounded(false);
    }

    #[test]
    fn repeated_eocd_overlapping_directories_have_bounded_preflight_work() {
        assert_end_record_work_is_bounded(true);
    }

    #[test]
    fn non_utf8_member_names_are_rejected_without_decoding_fallback() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "a",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .expect("fixture entry");
        writer.write_all(b"content").expect("fixture content");
        let mut bytes = writer.finish().expect("fixture ZIP").into_inner();
        let (local_name, central_name) = {
            let mut archive = ZipArchive::new(Cursor::new(&bytes)).expect("source archive");
            let entry = archive.by_index(0).expect("source entry");
            (
                usize::try_from(entry.header_start()).expect("local offset") + 30,
                usize::try_from(entry.central_header_start()).expect("central offset") + 46,
            )
        };
        for position in [local_name, central_name] {
            assert_eq!(bytes[position], b'a');
            bytes[position] = 0x82; // CP437 e-acute is not a valid UTF-8 byte.
        }
        let mut archive = ZipArchive::new(Cursor::new(&bytes)).expect("CP437 archive is readable");
        assert_eq!(
            archive
                .by_index(0)
                .expect("CP437 entry")
                .name()
                .expect("decoded name"),
            "é"
        );
        assert_eq!(
            preflight_reader(Cursor::new(&bytes), ArchiveLimits::package())
                .expect_err("only raw UTF-8 names are accepted")
                .code(),
            ArchiveErrorCode::UnsafePath
        );
    }

    #[test]
    fn dos_member_type_declarations_cannot_hide_links_or_special_files() {
        for mode in [0o120777_u32, 0o010600] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(
                    "Runtime/member",
                    SimpleFileOptions::default()
                        .compression_method(CompressionMethod::Stored)
                        .system(zip::System::Dos)
                        .external_attributes(mode << 16),
                )
                .expect("DOS member with an encoded special type");
            writer.write_all(b"target").expect("fixture content");
            let bytes = writer.finish().expect("fixture ZIP").into_inner();
            let mut archive = ZipArchive::new(Cursor::new(&bytes)).expect("DOS archive");
            let entry = archive.by_index(0).expect("DOS member");
            assert_eq!(entry.external_attributes() >> 16, mode);
            assert_eq!(entry.unix_mode(), Some(0o100664));
            assert_eq!(
                preflight_reader(Cursor::new(&bytes), ArchiveLimits::package())
                    .expect_err("declared links and special files must remain forbidden")
                    .code(),
                ArchiveErrorCode::LinkOrSpecialFile
            );
        }
    }

    #[test]
    fn dos_member_type_declarations_preserve_valid_regular_files() {
        for attributes in [0, 0x20, 0o100644_u32 << 16] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(
                    "Runtime/member",
                    SimpleFileOptions::default()
                        .compression_method(CompressionMethod::Stored)
                        .system(zip::System::Dos)
                        .external_attributes(attributes),
                )
                .expect("valid DOS regular member");
            writer.write_all(b"content").expect("fixture content");
            let bytes = writer.finish().expect("fixture ZIP").into_inner();
            let preflight = preflight_reader(Cursor::new(&bytes), ArchiveLimits::package())
                .expect("ordinary DOS metadata remains supported");
            assert_eq!(preflight.entries.len(), 1);
            assert!(!preflight.entries[0].directory);
            assert_eq!(preflight.total_uncompressed_bytes, 7);
        }
    }

    #[test]
    fn accepted_paths_extract_with_exact_content() {
        let (archive, destination) =
            archive_with(&[("package.json", b"{}"), ("Runtime/Example.dll", b"fixture")]);
        let result = extract_archive(&archive, &destination).expect("extract");
        assert_eq!(result.entries.len(), 2);
        assert_eq!(
            std::fs::read(destination.join("Runtime/Example.dll")).expect("read"),
            b"fixture"
        );
        std::fs::remove_file(archive).expect("remove archive");
        std::fs::remove_dir_all(destination).expect("remove destination");
    }

    #[test]
    fn frozen_adversarial_paths_are_rejected() {
        for path in [
            "../escape",
            "/escape",
            "C:/escape",
            "//server/share/file",
            "//?/C:/escape",
            "file.txt:stream",
            "Runtime//file",
            "Runtime/line\nbreak",
            "Runtime/CON",
            "Runtime/name.",
            "Runtime/name ",
        ] {
            let (archive, destination) = archive_with(&[(path, b"bad")]);
            assert!(preflight_archive(&archive).is_err(), "{path}");
            std::fs::remove_file(archive).expect("remove archive");
            std::fs::remove_dir_all(destination).expect("remove destination");
        }
    }

    #[test]
    fn duplicate_case_unicode_and_file_directory_collisions_are_rejected() {
        for entries in [
            vec![("Runtime/File", b"1".as_slice()), ("runtime/file", b"2")],
            vec![("Runtime/café", b"1"), ("Runtime/cafe\u{301}", b"2")],
            vec![("Runtime/a", b"1"), ("Runtime/a/b", b"2")],
        ] {
            let (archive, destination) = archive_with(&entries);
            assert_eq!(
                preflight_archive(&archive).expect_err("collision").code(),
                ArchiveErrorCode::PathCollision
            );
            std::fs::remove_file(archive).expect("remove archive");
            std::fs::remove_dir_all(destination).expect("remove destination");
        }
    }

    #[test]
    fn destination_must_be_owned_empty_staging_not_a_prepopulated_tree() {
        let (archive, destination) = archive_with(&[("package.json", b"{}")]);
        std::fs::write(destination.join("existing"), b"do not overwrite").expect("prepopulate");
        assert_eq!(
            extract_archive(&archive, &destination)
                .expect_err("nonempty")
                .code(),
            ArchiveErrorCode::PathCollision
        );
        std::fs::remove_file(archive).expect("remove archive");
        std::fs::remove_dir_all(destination).expect("remove destination");
    }
}
