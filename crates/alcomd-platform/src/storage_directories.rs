//! User home discovery and the narrow filesystem operations for storage roots.

use std::io;
use std::path::{Component, Path, PathBuf};

const MAX_PATH_BYTES: usize = 4096;

/// Checks whether an unprivileged caller has any blocks and file entries available.
#[cfg(target_os = "linux")]
pub fn linux_filesystem_is_full(path: &Path) -> io::Result<bool> {
    let available = rustix::fs::statvfs(path)?;
    Ok(available.f_bavail == 0 || (available.f_files != 0 && available.f_favail == 0))
}

/// Resolves platform defaults without creating directories or inspecting project data.
pub fn default_storage_directories() -> io::Result<(PathBuf, PathBuf)> {
    let home = home_directory()?;
    validate_path_text(&home)?;
    let root = home.join(env!("ALCOMD_PRODUCT_DIRECTORY"));
    let projects = root.join("Projects");
    let backups = root.join("Backups");
    validate_path_text(&projects)?;
    validate_path_text(&backups)?;
    Ok((projects, backups))
}

#[cfg(windows)]
fn home_directory() -> io::Result<PathBuf> {
    crate::windows::user_profile_directory()
}

#[cfg(unix)]
fn home_directory() -> io::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| invalid("HOME is unavailable"))
}

fn validate_path_text(path: &Path) -> io::Result<()> {
    validate_bounded_path(path, MAX_PATH_BYTES)
}

fn validate_bounded_path(path: &Path, max_bytes: usize) -> io::Result<()> {
    let text = path
        .to_str()
        .ok_or_else(|| invalid("directory path is not Unicode"))?;
    if !path.is_absolute()
        || text.len() > max_bytes
        || text.chars().any(char::is_control)
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(invalid("directory must be an absolute bounded path"));
    }
    Ok(())
}

/// Opens a regular file without following a link at the leaf and identifies the open object.
#[cfg(windows)]
pub fn open_plain_file(path: &Path) -> io::Result<(std::fs::File, Vec<u8>)> {
    open_windows_plain_file(path, false)
}

/// Opens a release asset for reading and denies write/delete sharing until it is dropped.
#[cfg(windows)]
pub fn hold_windows_release_asset(path: &Path) -> io::Result<std::fs::File> {
    open_windows_plain_file(path, true).map(|(file, _)| file)
}

#[cfg(windows)]
fn open_windows_plain_file(path: &Path, hold: bool) -> io::Result<(std::fs::File, Vec<u8>)> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

    validate_path_text(path)?;
    let mut options = std::fs::OpenOptions::new();
    options
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if hold {
        options.share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_link_or_reparse(&metadata) {
        return Err(invalid("file must be a plain regular file"));
    }
    let identity = crate::windows::file_identity_from_file(&file)?
        .to_key()
        .to_vec();
    Ok((file, identity))
}

/// Flushes an already identified plain file, rejecting a changed object or parent.
/// Windows requires a writable handle for FlushFileBuffers even when no bytes are changed.
pub fn sync_plain_file(path: &Path, expected_identity: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| invalid("file has no parent directory"))?;
    let (directory, directory_identity) = resolve_plain_storage_directory(directory)?;
    let path = directory.join(
        path.file_name()
            .ok_or_else(|| invalid("file has no name"))?,
    );
    #[cfg(windows)]
    let (file, identity) = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || is_link_or_reparse(&metadata) {
            return Err(invalid("file must be a plain regular file"));
        }
        let identity = crate::windows::file_identity_from_file(&file)?
            .to_key()
            .to_vec();
        (file, identity)
    };
    #[cfg(unix)]
    let (file, identity) = open_plain_file(&path)?;
    if identity != expected_identity
        || resolve_plain_storage_directory(&directory)?.1 != directory_identity
    {
        return Err(invalid("file or parent changed before synchronization"));
    }
    file.sync_all()?;
    if resolve_plain_storage_directory(&directory)?.1 != directory_identity {
        return Err(invalid("file parent changed during synchronization"));
    }
    Ok(())
}

/// Holds an exclusively opened plain Windows file until its caller has checked
/// the bytes and identity, then deletes that same open object by handle.
#[cfg(windows)]
pub struct PlainFileForDeletion {
    file: std::fs::File,
    identity: Vec<u8>,
}

#[cfg(windows)]
impl PlainFileForDeletion {
    pub fn file(&self) -> &std::fs::File {
        &self.file
    }

    pub fn identity(&self) -> &[u8] {
        &self.identity
    }

    pub fn delete(self) -> io::Result<()> {
        crate::windows::delete_open_file(self.file)
    }
}

/// Opens a regular file without following a reparse point, including in any
/// parent directory. The caller must verify its identity and content before
/// calling `PlainFileForDeletion::delete`.
#[cfg(windows)]
pub fn open_plain_file_for_deletion(path: &Path) -> io::Result<PlainFileForDeletion> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::GENERIC_READ;
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_REPARSE_POINT};

    validate_path_text(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| invalid("file has no parent directory"))?;
    let (parent, parent_identity) = resolve_plain_storage_directory(parent)?;
    let path = parent.join(
        path.file_name()
            .ok_or_else(|| invalid("file has no name"))?,
    );
    let file = std::fs::OpenOptions::new()
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_link_or_reparse(&metadata) {
        return Err(invalid("file must be a plain regular file"));
    }
    let identity = crate::windows::file_identity_from_file(&file)?
        .to_key()
        .to_vec();
    if resolve_plain_storage_directory(&parent)?.1 != parent_identity {
        return Err(invalid("file parent changed while opening"));
    }
    Ok(PlainFileForDeletion { file, identity })
}

/// An identified Unix file anchored to its original account-controlled parent directory.
#[cfg(unix)]
pub struct PlainFileForDeletion {
    file: std::fs::File,
    identity: Vec<u8>,
    parent: rustix::fd::OwnedFd,
    parent_path: PathBuf,
    parent_identity: Vec<u8>,
    name: std::ffi::OsString,
    parent_scope: UnixDeletionParent,
}

#[cfg(unix)]
enum UnixDeletionParent {
    Account,
    #[cfg(target_os = "macos")]
    MacosApplication {
        bundle: PathBuf,
        identity: Vec<u8>,
    },
}

#[cfg(unix)]
impl UnixDeletionParent {
    fn open(&self, parent: &Path) -> io::Result<rustix::fd::OwnedFd> {
        match self {
            Self::Account => {
                validate_state_publication_parent(parent)?;
                crate::unix::open_protected_directory_chain(parent)
            }
            #[cfg(target_os = "macos")]
            Self::MacosApplication { bundle, identity } => {
                if !parent.starts_with(bundle) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                let root = crate::unix::open_macos_bundle_directory_chain(bundle)?;
                if unix_stat_identity(&rustix::fs::fstat(&root).map_err(io::Error::from)?)
                    != *identity
                {
                    return Err(invalid("application deletion root changed"));
                }
                let directory = crate::unix::open_macos_bundle_directory_chain(parent)?;
                let stat = rustix::fs::fstat(&directory).map_err(io::Error::from)?;
                if stat.st_uid != rustix::process::geteuid().as_raw() || stat.st_mode & 0o022 != 0 {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Ok(directory)
            }
        }
    }
}

#[cfg(unix)]
impl PlainFileForDeletion {
    pub fn file(&self) -> &std::fs::File {
        &self.file
    }

    pub fn identity(&self) -> &[u8] {
        &self.identity
    }

    pub fn delete(self) -> io::Result<()> {
        use rustix::fs::{AtFlags, fstat, statat, unlinkat};
        let current_parent = self.parent_scope.open(&self.parent_path)?;
        if unix_stat_identity(&fstat(&current_parent).map_err(io::Error::from)?)
            != self.parent_identity
            || unix_stat_identity(&fstat(&self.parent).map_err(io::Error::from)?)
                != self.parent_identity
            || unix_stat_identity(&fstat(&self.file).map_err(io::Error::from)?) != self.identity
        {
            return Err(invalid("deletion file or parent changed"));
        }
        // Unix unlinks an anchored name. The source owner holds its workflow lease;
        // other accounts cannot modify this parent, and the leaf is rechecked immediately before unlink.
        let named =
            statat(&self.parent, &self.name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
        if unix_stat_identity(&named) != self.identity {
            return Err(invalid("deletion entry was replaced"));
        }
        unlinkat(&self.parent, &self.name, AtFlags::empty()).map_err(io::Error::from)?;
        let result = rustix::fs::fsync(&self.parent).map_err(io::Error::from);
        #[cfg(target_os = "macos")]
        if result
            .as_ref()
            .is_err_and(|error| error.raw_os_error() == Some(libc::EINVAL))
        {
            return Ok(());
        }
        result
    }
}

#[cfg(unix)]
fn unix_stat_identity(stat: &rustix::fs::Stat) -> Vec<u8> {
    let mut identity = Vec::with_capacity(16);
    #[cfg(target_os = "macos")]
    let device = stat.st_dev as u64;
    #[cfg(not(target_os = "macos"))]
    let device = stat.st_dev;
    identity.extend_from_slice(&device.to_le_bytes());
    identity.extend_from_slice(&stat.st_ino.to_le_bytes());
    identity
}

/// Opens one plain Unix file without following any selected link and anchors its parent.
/// The caller retains its account-owned workflow lease until `delete` completes.
#[cfg(unix)]
pub fn open_plain_file_for_deletion(path: &Path) -> io::Result<PlainFileForDeletion> {
    open_unix_file_for_deletion(path, UnixDeletionParent::Account)
}

/// Opens a file in an identified macOS application, anchored to a protected parent
/// owned by this caller. The caller must compare the file's identity and bytes
/// with its approved inventory. Root workers still require root-owned parents.
#[cfg(target_os = "macos")]
pub fn open_macos_bundle_file_for_deletion(
    bundle: &Path,
    expected_bundle_identity: &[u8],
    path: &Path,
) -> io::Result<PlainFileForDeletion> {
    validate_path_text(bundle)?;
    validate_path_text(path)?;
    if !bundle
        .extension()
        .is_some_and(|extension| extension == "app")
        || path == bundle
        || !path.starts_with(bundle)
        || expected_bundle_identity.len() != 16
    {
        return Err(invalid(
            "application deletion file leaves its identified bundle",
        ));
    }
    open_unix_file_for_deletion(
        path,
        UnixDeletionParent::MacosApplication {
            bundle: bundle.to_owned(),
            identity: expected_bundle_identity.to_owned(),
        },
    )
}

/// Removes one confirmed empty directory from an identified macOS application.
/// The caller supplies the original directory and parent identities. A root worker
/// leaves the bundle root to its ordinary caller when its parent permits group writes.
#[cfg(any(target_os = "macos", test))]
fn macos_retirement_directory_authority(
    caller_uid: u32,
    directory_uid: u32,
    directory_mode: u32,
    bundle_root: bool,
    parent_mode: u32,
) -> bool {
    (directory_uid == 0 || directory_uid == caller_uid)
        && directory_mode & 0o022 == 0
        && !(caller_uid == 0 && bundle_root && parent_mode & 0o022 != 0)
}

/// Removes only the identified empty directory; filesystem permissions still apply.
#[cfg(target_os = "macos")]
pub fn remove_macos_bundle_directory(
    bundle: &Path,
    expected_bundle_identity: &[u8],
    path: &Path,
    expected_directory_identity: &[u8],
    expected_parent_identity: &[u8],
) -> io::Result<()> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, openat, statat, unlinkat};
    validate_path_text(bundle)?;
    validate_path_text(path)?;
    if !bundle
        .extension()
        .is_some_and(|extension| extension == "app")
        || !path.starts_with(bundle)
        || [
            expected_bundle_identity,
            expected_directory_identity,
            expected_parent_identity,
        ]
        .iter()
        .any(|identity| identity.len() != 16)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let root = crate::unix::open_macos_bundle_directory_chain(bundle)?;
    if unix_stat_identity(&fstat(&root).map_err(io::Error::from)?) != expected_bundle_identity {
        return Err(invalid("application deletion root changed"));
    }
    let parent_path = path
        .parent()
        .ok_or_else(|| invalid("directory has no parent"))?;
    let parent = crate::unix::open_macos_bundle_directory_chain(parent_path)?;
    let parent_stat = fstat(&parent).map_err(io::Error::from)?;
    if unix_stat_identity(&parent_stat) != expected_parent_identity {
        return Err(invalid("application directory parent changed"));
    }
    let name = path
        .file_name()
        .ok_or_else(|| invalid("directory has no name"))?;
    let leaf = openat(
        &parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let stat = fstat(&leaf).map_err(io::Error::from)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::Directory
        || unix_stat_identity(&stat) != expected_directory_identity
    {
        return Err(invalid(
            "application directory is not the protected confirmed object",
        ));
    }
    if !macos_retirement_directory_authority(
        rustix::process::geteuid().as_raw(),
        stat.st_uid,
        u32::from(stat.st_mode),
        path == bundle,
        u32::from(parent_stat.st_mode),
    ) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let current_root = crate::unix::open_macos_bundle_directory_chain(bundle)?;
    let current_parent = crate::unix::open_macos_bundle_directory_chain(parent_path)?;
    let named = statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
    if unix_stat_identity(&fstat(&current_root).map_err(io::Error::from)?)
        != expected_bundle_identity
        || unix_stat_identity(&fstat(&current_parent).map_err(io::Error::from)?)
            != expected_parent_identity
        || unix_stat_identity(&named) != expected_directory_identity
    {
        return Err(invalid("application directory changed before removal"));
    }
    // unlinkat refuses a nonempty directory; it never follows a replaced leaf.
    unlinkat(&parent, name, AtFlags::REMOVEDIR).map_err(io::Error::from)?;
    match rustix::fs::fsync(&parent).map_err(io::Error::from) {
        Err(error) if error.raw_os_error() == Some(libc::EINVAL) => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod macos_retirement_directory_authority_tests {
    use super::macos_retirement_directory_authority as allowed;

    #[test]
    fn root_never_unlinks_the_bundle_name_from_a_group_writable_parent() {
        assert!(!allowed(0, 0, 0o755, true, 0o775));
        assert!(allowed(0, 0, 0o755, true, 0o755));
        assert!(allowed(0, 0, 0o755, false, 0o755));
    }

    #[test]
    fn ordinary_caller_keeps_its_own_kernel_checked_directory_permissions() {
        assert!(allowed(501, 501, 0o755, true, 0o775));
        assert!(allowed(501, 0, 0o755, true, 0o775));
        assert!(allowed(501, 501, 0o700, false, 0o755));
    }

    #[test]
    fn foreign_or_mutable_leaf_directories_are_never_accepted() {
        assert!(!allowed(501, 502, 0o755, false, 0o755));
        assert!(!allowed(0, 501, 0o755, false, 0o755));
        assert!(!allowed(501, 501, 0o775, false, 0o755));
        assert!(!allowed(0, 0, 0o777, true, 0o755));
    }
}

#[cfg(unix)]
fn open_unix_file_for_deletion(
    path: &Path,
    parent_scope: UnixDeletionParent,
) -> io::Result<PlainFileForDeletion> {
    use rustix::fs::{FileType, Mode, OFlags, fstat, openat};
    validate_path_text(path)?;
    let (parent_path, parent_identity) = resolve_plain_storage_directory(
        path.parent().ok_or_else(|| invalid("file has no parent"))?,
    )?;
    let parent = parent_scope.open(&parent_path)?;
    if unix_stat_identity(&fstat(&parent).map_err(io::Error::from)?) != parent_identity {
        return Err(invalid("deletion parent changed while opening"));
    }
    let name = path
        .file_name()
        .ok_or_else(|| invalid("file has no name"))?
        .to_owned();
    let descriptor = openat(
        &parent,
        &name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let stat = fstat(&descriptor).map_err(io::Error::from)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile || stat.st_nlink != 1 {
        return Err(invalid("deletion target must be one plain regular file"));
    }
    if resolve_plain_storage_directory(&parent_path)?.1 != parent_identity {
        return Err(invalid("deletion parent changed while opening"));
    }
    Ok(PlainFileForDeletion {
        file: std::fs::File::from(descriptor),
        identity: unix_stat_identity(&stat),
        parent,
        parent_path,
        parent_identity,
        name,
        parent_scope,
    })
}

/// Validates an account-owned state destination parent without requiring it to be private.
/// A separate transaction directory still needs the stricter private-record validation.
pub fn validate_state_publication_parent(path: &Path) -> io::Result<()> {
    let (path, _) = resolve_plain_storage_directory(path)?;
    #[cfg(windows)]
    return crate::validate_installation_record_parent(&path.join(".state-publication-probe"));
    #[cfg(unix)]
    {
        let directory = crate::unix::open_protected_directory_chain(&path)?;
        let stat = rustix::fs::fstat(&directory).map_err(io::Error::from)?;
        if stat.st_uid != rustix::process::geteuid().as_raw() || stat.st_mode & 0o022 != 0 {
            return Err(invalid(
                "state parent must belong to this account and reject writes from other accounts",
            ));
        }
        Ok(())
    }
}

/// Opens a regular file without following a link at the leaf and identifies the open object.
#[cfg(unix)]
pub fn open_plain_file(path: &Path) -> io::Result<(std::fs::File, Vec<u8>)> {
    use rustix::fs::{Mode, OFlags, open};
    use std::os::unix::fs::MetadataExt;

    validate_path_text(path)?;
    let descriptor = open(
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?;
    let file = std::fs::File::from(descriptor);
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(invalid("file must be a plain regular file"));
    }
    let mut identity = Vec::with_capacity(16);
    identity.extend_from_slice(&metadata.dev().to_le_bytes());
    identity.extend_from_slice(&metadata.ino().to_le_bytes());
    Ok((file, identity))
}

/// Validates a selected existing directory and returns its canonical Unicode path.
pub fn normalize_storage_directory(path: &str) -> io::Result<String> {
    let path = Path::new(path);
    validate_path_text(path)?;
    let (canonical, _) = crate::resolve_directory_identity(path)?;
    validate_path_text(&canonical)?;
    canonical
        .into_os_string()
        .into_string()
        .map_err(|_| invalid("directory path is not Unicode"))
}

/// Resolves a workflow directory without accepting a link in the selected path.
/// Callers freeze the returned identity and check it again before accepting a write.
pub fn resolve_plain_storage_directory(path: &Path) -> io::Result<(PathBuf, Vec<u8>)> {
    resolve_plain_directory(path, MAX_PATH_BYTES)
}

/// Resolves a project path using the native project contract’s 32 KiB path bound.
pub fn resolve_plain_project_directory(path: &Path) -> io::Result<(PathBuf, Vec<u8>)> {
    resolve_plain_directory(path, 32_768)
}

fn resolve_plain_directory(path: &Path, max_bytes: usize) -> io::Result<(PathBuf, Vec<u8>)> {
    validate_bounded_path(path, max_bytes)?;
    for ancestor in path.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)?;
        if !metadata.is_dir() || is_link_or_reparse(&metadata) {
            return Err(invalid("workflow target must be a plain directory"));
        }
    }
    let (canonical, identity) = crate::resolve_directory_identity(path)?;
    validate_bounded_path(&canonical, max_bytes)?;
    Ok((canonical, identity))
}

/// Prepares a Core-selected storage root. No project, archive or existing entry is removed.
pub fn prepare_storage_directory(path: &Path) -> io::Result<PathBuf> {
    validate_path_text(path)?;
    let mut missing = Vec::new();
    let mut existing = path;
    while !existing.try_exists()? {
        missing.push(
            existing
                .file_name()
                .ok_or_else(|| invalid("storage directory has no parent"))?
                .to_owned(),
        );
        existing = existing
            .parent()
            .ok_or_else(|| invalid("storage directory has no parent"))?;
    }
    let (mut canonical, _) = crate::resolve_directory_identity(existing)?;
    for leaf in missing.into_iter().rev() {
        canonical.push(leaf);
        match std::fs::create_dir(&canonical) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let metadata = std::fs::symlink_metadata(&canonical)?;
        if !metadata.is_dir() || is_link_or_reparse(&metadata) {
            return Err(invalid("storage directory is not a plain directory"));
        }
    }
    let (canonical, _) = crate::resolve_directory_identity(&canonical)?;
    validate_path_text(&canonical)?;
    Ok(canonical)
}

#[cfg(windows)]
fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(unix)]
fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Atomically moves a file or directory without replacing an existing destination.
#[cfg(unix)]
pub fn publish_path_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        source,
        rustix::fs::CWD,
        destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(io::Error::from)
}

#[cfg(windows)]
pub fn publish_path_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
    crate::windows::publish_path_no_replace(source, destination)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    #[cfg(windows)]
    #[test]
    fn held_release_asset_can_be_read_but_not_replaced_or_overwritten() -> io::Result<()> {
        let root = fixture();
        std::fs::create_dir(&root)?;
        let asset = root.join("更新 test.exe");
        let renamed = root.join("renamed.exe");
        std::fs::write(&asset, b"verified installer bytes")?;
        let held = hold_windows_release_asset(&asset)?;
        assert_eq!(std::fs::read(&asset)?, b"verified installer bytes");
        assert!(std::fs::rename(&asset, &renamed).is_err());
        assert!(std::fs::write(&asset, b"different bytes").is_err());
        drop(held);
        std::fs::rename(&asset, &renamed)?;
        assert_eq!(std::fs::read(&renamed)?, b"verified installer bytes");
        std::fs::remove_file(renamed)?;
        std::fs::remove_dir(root)
    }

    #[cfg(unix)]
    #[test]
    fn unix_deletion_rejects_replaced_parent_and_replaced_leaf() {
        let root = fixture();
        std::fs::create_dir(&root).expect("fixture root");
        let root = std::fs::canonicalize(root).expect("absolute root");
        let parent = root.join("owned");
        let moved = root.join("retained");
        std::fs::create_dir(&parent).expect("owned parent");
        let leaf = parent.join("file");
        std::fs::write(&leaf, b"confirmed").expect("confirmed file");
        let held = open_plain_file_for_deletion(&leaf).expect("owned plain file");
        std::fs::rename(&parent, &moved).expect("move parent");
        std::fs::create_dir(&parent).expect("replacement parent");
        std::fs::write(&leaf, b"unrelated").expect("unrelated file");
        assert!(held.delete().is_err());
        assert_eq!(
            std::fs::read(moved.join("file")).expect("retained original"),
            b"confirmed"
        );
        assert_eq!(
            std::fs::read(&leaf).expect("retained replacement"),
            b"unrelated"
        );
        let held = open_plain_file_for_deletion(&leaf).expect("second plain file");
        std::fs::rename(&leaf, parent.join("preserved")).expect("move leaf");
        std::fs::write(&leaf, b"new entry").expect("replace leaf");
        assert!(held.delete().is_err());
        assert_eq!(
            std::fs::read(&leaf).expect("new entry preserved"),
            b"new entry"
        );
        open_plain_file_for_deletion(&leaf)
            .expect("fresh plain file")
            .delete()
            .expect("delete exact leaf");
        assert!(!leaf.exists());
        let link = parent.join("link");
        std::os::unix::fs::symlink(parent.join("preserved"), &link).expect("test symlink");
        assert!(open_plain_file_for_deletion(&link).is_err());
        assert_eq!(
            std::fs::read(parent.join("preserved")).expect("link target preserved"),
            b"unrelated"
        );
        std::fs::remove_dir_all(root).expect("remove fixture");
    }

    #[cfg(unix)]
    #[test]
    fn publication_parent_accepts_owned_0755_but_rejects_other_account_writes() {
        use std::os::unix::fs::PermissionsExt;
        let root = fixture();
        std::fs::create_dir(&root).expect("fixture root");
        let root = std::fs::canonicalize(root).expect("absolute root");
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755))
            .expect("owned parent mode");
        validate_state_publication_parent(&root).expect("non-private owned parent");
        assert!(crate::validate_installation_record_parent(&root.join("record")).is_err());
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o777))
            .expect("unsafe parent mode");
        assert!(validate_state_publication_parent(&root).is_err());
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))
            .expect("restore private mode");
        std::fs::remove_dir(root).expect("remove fixture");
    }

    #[test]
    fn flushes_only_the_same_plain_file_without_changing_its_bytes() {
        let root = fixture();
        std::fs::create_dir(&root).expect("fixture directory");
        let root = std::fs::canonicalize(&root).expect("absolute fixture");
        let file = root.join("state");
        let other = root.join("other");
        std::fs::write(&file, b"state bytes").expect("state file");
        std::fs::write(&other, b"other bytes").expect("other file");
        let (handle, identity) = open_plain_file(&file).expect("plain file");
        drop(handle);
        sync_plain_file(&file, &identity).expect("flush same file");
        assert!(sync_plain_file(&other, &identity).is_err());
        assert_eq!(
            std::fs::read(&file).expect("preserved bytes"),
            b"state bytes"
        );
        std::fs::remove_dir_all(&root).expect("remove fixture");
    }

    fn fixture() -> PathBuf {
        std::env::temp_dir().join(format!(
            "alcomd-storage-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn selected_directory_validation_and_default_preparation_are_separate() {
        let root = fixture();
        let target = root.join("projects with spaces");
        assert!(normalize_storage_directory(target.to_str().expect("path")).is_err());
        let prepared = prepare_storage_directory(&target).expect("prepare");
        assert_eq!(
            Path::new(
                &normalize_storage_directory(target.to_str().expect("path")).expect("normalize")
            ),
            prepared
        );
        assert!(normalize_storage_directory("relative/path").is_err());
        std::fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn publishing_never_replaces_an_existing_file() {
        let root = fixture();
        std::fs::create_dir(&root).expect("directory");
        let source = root.join("archive.part");
        let target = root.join("archive.zip");
        std::fs::write(&source, b"new").expect("source");
        std::fs::write(&target, b"existing").expect("target");
        assert!(publish_path_no_replace(&source, &target).is_err());
        assert_eq!(std::fs::read(&source).expect("source"), b"new");
        assert_eq!(std::fs::read(&target).expect("target"), b"existing");
        std::fs::remove_file(&target).expect("remove target");
        publish_path_no_replace(&source, &target).expect("publish");
        assert!(!source.exists());
        assert_eq!(std::fs::read(&target).expect("published"), b"new");
        std::fs::remove_dir_all(root).expect("cleanup");
    }

    #[cfg(windows)]
    #[test]
    fn deletion_handle_targets_only_a_plain_open_file() {
        use std::io::Read;

        let root = fixture();
        std::fs::create_dir(&root).expect("directory");
        let target = root.join("owned.json");
        let other = root.join("other.json");
        std::fs::write(&target, b"owned").expect("target");
        std::fs::write(&other, b"keep").expect("other");
        let expected = open_plain_file(&target).expect("identity").1;
        let held = open_plain_file_for_deletion(&target).expect("exclusive plain file");
        assert_eq!(held.identity(), expected);
        let mut bytes = Vec::new();
        let mut file = held.file();
        file.read_to_end(&mut bytes).expect("read held file");
        assert_eq!(bytes, b"owned");
        held.delete().expect("delete held file");
        assert!(!target.exists());
        assert_eq!(std::fs::read(&other).expect("other retained"), b"keep");

        let link = root.join("linked.json");
        std::os::windows::fs::symlink_file(&other, &link).expect("file symlink");
        assert!(open_plain_file_for_deletion(&link).is_err());
        assert_eq!(
            std::fs::read(&other).expect("link target retained"),
            b"keep"
        );
        std::fs::remove_file(&link).expect("remove link");

        let parent_link = root.join("linked-parent");
        std::os::windows::fs::symlink_dir(&root, &parent_link).expect("directory symlink");
        assert!(open_plain_file_for_deletion(&parent_link.join("other.json")).is_err());
        std::fs::remove_dir(&parent_link).expect("remove directory link");
        std::fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn publishing_a_directory_never_replaces_an_empty_destination() {
        let root = fixture();
        let source = root.join("staging").join("project");
        let target = root.join("project");
        std::fs::create_dir_all(&source).expect("staging project");
        std::fs::write(source.join("contents"), b"new").expect("project contents");
        std::fs::create_dir(&target).expect("existing empty directory");
        assert!(publish_path_no_replace(&source, &target).is_err());
        assert!(source.join("contents").is_file());
        assert!(
            std::fs::read_dir(&target)
                .expect("existing directory")
                .next()
                .is_none()
        );
        std::fs::remove_dir(&target).expect("release target");
        publish_path_no_replace(&source, &target).expect("publish");
        assert_eq!(
            std::fs::read(target.join("contents")).expect("published project"),
            b"new"
        );
        std::fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn default_roots_are_under_user_home() {
        let home = home_directory().expect("user home");
        let (projects, backups) = default_storage_directories().expect("default roots");
        let product = home.join(env!("ALCOMD_PRODUCT_DIRECTORY"));
        assert_eq!(projects.parent(), Some(product.as_path()));
        assert_eq!(backups.parent(), Some(product.as_path()));
        assert_eq!(projects.file_name(), Some(std::ffi::OsStr::new("Projects")));
        assert_eq!(backups.file_name(), Some(std::ffi::OsStr::new("Backups")));
    }
}
