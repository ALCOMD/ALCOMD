//! Per-user Core launch paths backed by local files with trusted DACLs.
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::{GENERIC_ALL, GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_APPEND_DATA, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA,
    FILE_WRITE_EA, READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};

use super::file_link_count;
use super::security::{
    current_user_sid_string, is_fixed_drive, package_appdata_capability_sid,
    validate_installation_dacl, validate_msi_directory_inheritance,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum InstallationTrust {
    User,
    Machine,
}

impl InstallationTrust {
    pub(crate) fn open_record(self, path: &Path) -> io::Result<File> {
        open_checked_file(path, FILE_READ_DATA, self)
    }

    pub(crate) fn open_record_for_removal(self, path: &Path) -> io::Result<File> {
        open_checked_file(path, FILE_READ_DATA | DELETE, self)
    }

    pub(crate) fn check_executable(self, path: &Path) -> io::Result<()> {
        open_checked_file(path, 0, self).map(drop)
    }

    pub(crate) fn open_manifest(self, path: &Path) -> io::Result<File> {
        open_checked_file(path, GENERIC_READ, self)
    }

    pub(crate) fn open_uninstall_request(self, path: &Path) -> io::Result<File> {
        // The uninstall process owns DELETE access for its delete-on-close file.
        open_checked_file_with_sharing(
            path,
            GENERIC_READ,
            self,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
        )
    }

    fn user_sid(self) -> io::Result<Option<String>> {
        match self {
            Self::User => current_user_sid_string().map(Some),
            Self::Machine => Ok(None),
        }
    }

    pub(crate) fn validate_parent(self, path: &Path) -> io::Result<()> {
        validate_parent(path, self.user_sid()?.as_deref())
    }

    /// Creating a protected child only requires its existing ancestors to resist replacement.
    pub(crate) fn validate_creation_parent(self, path: &Path) -> io::Result<()> {
        validate_parent_with_access(path, self.user_sid()?.as_deref(), REPLACE_ACCESS)
    }

    /// Checks the directory and the ACL that Windows Installer may propagate
    /// when creating runtime files and directories below it.
    pub(crate) fn validate_msi_directory(self, directory: &Path) -> io::Result<()> {
        self.validate_parent(&directory.join(crate::WINDOWS_ACTIVE_RUNTIME_RECORD))?;
        let file = OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(directory)?;
        let metadata = file.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(untrusted());
        }
        validate_msi_directory_inheritance(
            file.as_raw_handle().cast(),
            self.user_sid()?.as_deref(),
            MODIFY_ACCESS,
        )
    }
}

pub(crate) fn open_registration(path: &Path) -> io::Result<File> {
    InstallationTrust::User.open_record(path)
}

pub(crate) fn open_registration_for_removal(path: &Path) -> io::Result<File> {
    InstallationTrust::User.open_record_for_removal(path)
}

pub(crate) fn validate_core_executable(path: &Path) -> io::Result<()> {
    InstallationTrust::User.check_executable(path)
}

const REPLACE_ACCESS: u32 =
    DELETE | FILE_DELETE_CHILD | WRITE_DAC | WRITE_OWNER | GENERIC_WRITE | GENERIC_ALL;
const MODIFY_ACCESS: u32 =
    REPLACE_ACCESS | FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES | FILE_WRITE_EA;

pub(crate) fn validate_registration_parent(path: &Path) -> io::Result<()> {
    InstallationTrust::User.validate_parent(path)
}

fn validate_parent(path: &Path, user_sid: Option<&str>) -> io::Result<()> {
    validate_parent_with_access(path, user_sid, MODIFY_ACCESS)
}

fn validate_parent_with_access(
    path: &Path,
    user_sid: Option<&str>,
    parent_access: u32,
) -> io::Result<()> {
    let root = local_drive_root(path)?;
    let mut directory = root;
    let directories = path.parent().ok_or_else(untrusted)?;
    // On Windows 11 the two virtual AppData directories have an ACE for the
    // current package. The excluded product directory and record use the
    // ordinary user ACL checks, as do all unrelated paths.
    let store_ancestors = store_appdata_ancestors(path, user_sid)?;

    // Other users may create new folders in some volume roots. No ancestor
    // may allow them to replace the existing path being followed.
    let ancestors = directories.components().skip(2);
    check_directory(&directory, user_sid, REPLACE_ACCESS, true, None)?;
    for component in ancestors {
        let Component::Normal(name) = component else {
            return Err(untrusted());
        };
        directory.push(name);
        let mask = if directory == directories {
            parent_access
        } else {
            REPLACE_ACCESS
        };
        let appdata_package_sid = store_ancestors
            .as_ref()
            .filter(|(local, _)| directory == *local || local.parent() == Some(directory.as_path()))
            .map(|(_, sid)| sid.as_str());
        check_directory(&directory, user_sid, mask, false, appdata_package_sid)?;
    }

    Ok(())
}

fn store_appdata_ancestors(
    path: &Path,
    user_sid: Option<&str>,
) -> io::Result<Option<(PathBuf, String)>> {
    if user_sid.is_none()
        || !crate::windows_in_store_package()?
        || crate::windows_current_store_runtime(&std::env::current_exe()?)?.is_none()
    {
        return Ok(None);
    }
    let local = super::local_app_data_directory()?;
    let profile = super::user_profile_directory()?;
    if local.parent().and_then(Path::parent) != Some(profile.as_path()) {
        return Ok(None);
    }
    let local = if matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::VerbatimDisk(_)))
    {
        // A verified retired runtime is stored with the filesystem's verbatim spelling.
        crate::resolve_plain_storage_directory(&local)?.0
    } else {
        local
    };
    if !path.starts_with(&local) {
        return Ok(None);
    }
    let family = crate::windows_store_package_family().ok_or_else(untrusted)?;
    Ok(Some((local, package_appdata_capability_sid(family)?)))
}

fn open_checked_file(path: &Path, access: u32, trust: InstallationTrust) -> io::Result<File> {
    open_checked_file_with_sharing(path, access, trust, FILE_SHARE_READ)
}

fn open_checked_file_with_sharing(
    path: &Path,
    access: u32,
    trust: InstallationTrust,
    sharing: u32,
) -> io::Result<File> {
    let user_sid = trust.user_sid()?;
    validate_parent(path, user_sid.as_deref())?;
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | access)
        .share_mode(sharing)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || file_link_count(path)? != 1
    {
        return Err(untrusted());
    }
    validate_installation_dacl(
        file.as_raw_handle().cast(),
        user_sid.as_deref(),
        MODIFY_ACCESS,
        None,
    )?;
    Ok(file)
}

fn check_directory(
    path: &Path,
    user_sid: Option<&str>,
    mask: u32,
    drive_root: bool,
    appdata_package_sid: Option<&str>,
) -> io::Result<()> {
    let directory = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(untrusted());
    }
    let mask = if drive_root {
        if !super::is_volume_root(&directory)? {
            return Err(untrusted());
        }
        // A volume root has no parent entry to delete. FILE_DELETE_CHILD still
        // governs the ability to replace the first component of our path.
        mask & !DELETE
    } else {
        mask
    };
    validate_installation_dacl(
        directory.as_raw_handle().cast(),
        user_sid,
        mask,
        appdata_package_sid,
    )
}

pub(crate) fn local_drive_root(path: &Path) -> io::Result<PathBuf> {
    let mut components = path.components();
    let prefix = match components.next() {
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) =>
        {
            prefix
        }
        _ => return Err(untrusted()),
    };
    if components.next() != Some(Component::RootDir)
        || components.any(|component| {
            !matches!(component, Component::Normal(name) if name.to_str().is_some_and(|name|
                !name.contains(':') && !name.ends_with(['.', ' '])
            ))
        })
    {
        return Err(untrusted());
    }
    let mut root = prefix.as_os_str().to_os_string();
    root.push("\\");
    let root = PathBuf::from(root);
    if !is_fixed_drive(root.as_os_str()) {
        return Err(untrusted());
    }
    Ok(root)
}

fn untrusted() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "untrusted Core installation path",
    )
}
