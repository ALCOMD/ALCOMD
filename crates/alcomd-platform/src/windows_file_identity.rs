//! Private Windows FFI for authoritative filesystem-object identity.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{MaybeUninit, size_of};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_STANDARD_INFO, FileIdInfo, FileStandardInfo, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, VOLUME_NAME_NONE,
};

/// Authoritative identity of one filesystem object on the current Windows machine.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowsFileIdentity {
    volume_serial_number: u64,
    file_id: [u8; 16],
}

impl WindowsFileIdentity {
    /// Stable M3 encoding: 8-byte little-endian volume serial followed by 16-byte file ID.
    #[must_use]
    pub fn to_key(self) -> [u8; 24] {
        let mut key = [0_u8; 24];
        key[..8].copy_from_slice(&self.volume_serial_number.to_le_bytes());
        key[8..].copy_from_slice(&self.file_id);
        key
    }
}

/// Returns the final target object's volume serial and 128-bit file ID.
pub fn file_identity(path: &Path) -> io::Result<WindowsFileIdentity> {
    let handle = open_object(path)?;
    file_identity_from_file(&handle)
}

pub(crate) fn file_identity_from_file(file: &std::fs::File) -> io::Result<WindowsFileIdentity> {
    identity_from_handle(file.as_raw_handle())
}

/// Checks the object itself, rather than treating a drive-letter alias as a volume root.
pub(crate) fn is_volume_root(file: &std::fs::File) -> io::Result<bool> {
    let mut name = [0_u16; 2];
    // SAFETY: file owns the live handle. The writable buffer is exactly two
    // UTF-16 code units. Longer paths yield the required buffer length.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle().cast(),
            name.as_mut_ptr(),
            name.len() as u32,
            VOLUME_NAME_NONE,
        )
    };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(length == 1 && name == [u16::from(b'\\'), 0])
}

fn identity_from_handle(handle: HANDLE) -> io::Result<WindowsFileIdentity> {
    let mut information = MaybeUninit::<FILE_ID_INFO>::zeroed();
    // SAFETY: `handle` is a valid owned HANDLE. `information` is writable,
    // correctly aligned storage exactly `size_of::<FILE_ID_INFO>()` bytes long;
    // GetFileInformationByHandleEx initializes it on a nonzero return.
    let succeeded = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            information.as_mut_ptr().cast::<c_void>(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful call above initialized the complete FILE_ID_INFO
    // output buffer. Its Win32 representation is copied immediately into pure
    // Rust integers/bytes and no FILE_ID_INFO or pointer escapes this module.
    let information = unsafe { information.assume_init() };
    Ok(WindowsFileIdentity {
        volume_serial_number: information.VolumeSerialNumber,
        file_id: information.FileId.Identifier,
    })
}

/// Returns the authoritative hard-link count for one final target filesystem object.
pub fn file_link_count(path: &Path) -> io::Result<u32> {
    let handle = open_object(path)?;
    let mut information = MaybeUninit::<FILE_STANDARD_INFO>::zeroed();
    // SAFETY: `handle` is a valid exclusively owned HANDLE and `information` is writable,
    // correctly aligned storage exactly `size_of::<FILE_STANDARD_INFO>()` bytes long.
    // FileStandardInfo initializes the complete output on a nonzero return.
    let succeeded = unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileStandardInfo,
            information.as_mut_ptr().cast::<c_void>(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful FileStandardInfo query initialized the complete
    // FILE_STANDARD_INFO buffer. NumberOfLinks is copied into a pure Rust u32;
    // neither the Win32 structure nor the owned HANDLE escapes this module.
    let information = unsafe { information.assume_init() };
    Ok(information.NumberOfLinks)
}

fn open_object(path: &Path) -> io::Result<File> {
    // Keep the metadata-only directory handle and normal target resolution.
    // Rust's Windows filesystem API handles absolute paths beyond MAX_PATH.
    OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::thread;

    use super::*;

    fn temporary_directory(label: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "alcomd-file-identity-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("create temporary directory");
        directory
    }

    #[test]
    fn key_encoding_is_fixed_24_byte_little_endian() {
        let identity = WindowsFileIdentity {
            volume_serial_number: 0x0102_0304_0506_0708,
            file_id: [0xA5; 16],
        };
        assert_eq!(
            identity.to_key(),
            [
                0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5,
                0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5, 0xA5,
            ]
        );
    }

    #[test]
    fn identity_tracks_object_across_spelling_symlink_and_rename() {
        let root = temporary_directory("object");
        let target = root.join("TargetDirectory");
        let other = root.join("OtherDirectory");
        let link = root.join("TargetLink");
        fs::create_dir(&target).expect("create target");
        fs::create_dir(&other).expect("create other");
        std::os::windows::fs::symlink_dir(&target, &link).expect("create directory symlink");

        let expected = file_identity(&target).expect("target identity");
        assert_eq!(expected, file_identity(&target).expect("repeat identity"));
        assert_eq!(
            expected,
            file_identity(&std::path::PathBuf::from(
                target.as_os_str().to_string_lossy().to_uppercase()
            ))
            .expect("case-insensitive identity")
        );
        assert_eq!(
            expected,
            file_identity(&link).expect("symlink target identity")
        );
        assert_ne!(expected, file_identity(&other).expect("other identity"));

        let renamed = root.join("RenamedDirectory");
        fs::rename(&target, &renamed).expect("rename target");
        assert_eq!(expected, file_identity(&renamed).expect("renamed identity"));

        fs::remove_dir(&link).expect("remove symlink");
        fs::remove_dir(&renamed).expect("remove renamed target");
        fs::create_dir(&target).expect("recreate path");
        let _fresh_identity = file_identity(&target).expect("fresh identity query");
        fs::remove_dir_all(&root).expect("remove temporary tree");
    }

    #[test]
    fn metadata_queries_accept_long_windows_paths() {
        use std::os::windows::ffi::OsStrExt;

        let root = temporary_directory("long");
        let first = root.join("a".repeat(125));
        let directory = first.join("b".repeat(125));
        let path = directory.join("manifest.json");
        assert!(path.as_os_str().encode_wide().count() > 260);
        fs::create_dir_all(&directory).expect("create long directory path");
        fs::write(&path, b"{}").expect("write manifest");

        let opened = File::open(&path).expect("open manifest with normal file API");
        let expected = file_identity_from_file(&opened).expect("read identity from open handle");
        drop(opened);
        assert_eq!(file_identity(&path).expect("long file identity"), expected);
        assert_eq!(file_link_count(&path).expect("long file link count"), 1);
        file_identity(&directory).expect("long directory identity");

        fs::remove_file(path).expect("remove manifest");
        fs::remove_dir(directory).expect("remove inner directory");
        fs::remove_dir(first).expect("remove outer directory");
        fs::remove_dir(root).expect("remove fixture root");
    }

    #[test]
    fn parallel_short_queries_do_not_block_rename_or_leak_handles() {
        let root = temporary_directory("parallel");
        let target = Arc::new(root.join("Target"));
        fs::create_dir(target.as_ref()).expect("create target");
        let expected = file_identity(target.as_ref()).expect("initial identity");
        let mut workers = Vec::new();
        for _ in 0..8 {
            let target = Arc::clone(&target);
            workers.push(thread::spawn(move || {
                for _ in 0..128 {
                    assert_eq!(
                        expected,
                        file_identity(target.as_ref()).expect("parallel identity")
                    );
                }
            }));
        }
        for worker in workers {
            worker.join().expect("identity worker");
        }
        let renamed = root.join("Renamed");
        fs::rename(target.as_ref(), &renamed).expect("rename after all handles close");
        fs::remove_dir_all(&root).expect("remove temporary tree");
    }

    #[test]
    fn missing_target_is_an_io_error() {
        let root = temporary_directory("missing");
        let missing = root.join("missing");
        assert_eq!(
            file_identity(&missing)
                .expect_err("missing identity")
                .kind(),
            io::ErrorKind::NotFound
        );
        fs::remove_dir(&root).expect("remove temporary directory");
    }

    #[test]
    fn link_count_is_one_for_an_ordinary_file_and_handles_are_released() {
        let root = temporary_directory("link-count-one");
        let file = root.join("ordinary.txt");
        let directory = root.join("ordinary-directory");
        fs::write(&file, b"ordinary").expect("write ordinary file");
        fs::create_dir(&directory).expect("create ordinary directory");
        for _ in 0..256 {
            assert_eq!(file_link_count(&file).expect("query link count"), 1);
            let _ = file_link_count(&directory).expect("query directory link count");
        }
        let renamed = root.join("renamed.txt");
        let renamed_directory = root.join("renamed-directory");
        fs::rename(&file, &renamed).expect("rename after link-count queries");
        fs::rename(&directory, &renamed_directory)
            .expect("rename directory after link-count queries");
        fs::remove_file(&renamed).expect("remove after link-count queries");
        fs::remove_dir(&renamed_directory).expect("remove directory after link-count queries");
        fs::remove_dir(&root).expect("remove fixture root");
    }

    #[test]
    fn link_count_detects_links_inside_and_outside_a_project() {
        let root = temporary_directory("hard-links");
        let project = root.join("Project");
        fs::create_dir(&project).expect("create project");
        let source = project.join("source.txt");
        let inside = project.join("inside.txt");
        let outside = root.join("outside.txt");
        fs::write(&source, b"linked").expect("write source");
        fs::hard_link(&source, &inside).expect("create inside hard link");
        assert_eq!(file_link_count(&source).expect("two links"), 2);
        fs::hard_link(&source, &outside).expect("create outside hard link");
        assert_eq!(file_link_count(&source).expect("three links"), 3);
        fs::remove_dir_all(&root).expect("remove hard-link fixture");
    }

    #[test]
    fn link_count_query_failure_is_an_io_error() {
        let root = temporary_directory("link-count-missing");
        let missing = root.join("missing.txt");
        assert_eq!(
            file_link_count(&missing)
                .expect_err("missing link count")
                .kind(),
            io::ErrorKind::NotFound
        );
        fs::remove_dir(&root).expect("remove fixture root");
    }
}
