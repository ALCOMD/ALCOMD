//! Read-only process enumeration for native Windows installation maintenance.

#![allow(unsafe_code)]

use std::fs;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;

use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// A running product executable identified by its native image path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsInstalledProcess {
    pub executable: PathBuf,
    pub process_id: u32,
}

/// Lists product processes for installer diagnostics. File replacement remains
/// governed by the native file locks, including processes we cannot query.
pub fn windows_installed_executables(
    paths: &[PathBuf],
) -> io::Result<Vec<WindowsInstalledProcess>> {
    let canonical = paths
        .iter()
        .map(fs::canonicalize)
        .collect::<io::Result<Vec<_>>>()?;
    if canonical.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids = vec![0u32; 1024];
    loop {
        let capacity = u32::try_from(size_of_val(ids.as_slice())).map_err(io::Error::other)?;
        let mut used = 0;
        // SAFETY: The slice has `capacity` writable bytes and `used` is a writable u32.
        if unsafe { K32EnumProcesses(ids.as_mut_ptr(), capacity, &mut used) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if used < capacity {
            ids.truncate(used as usize / size_of::<u32>());
            break;
        }
        ids.resize(ids.len() * 2, 0);
    }
    Ok(ids
        .into_iter()
        .filter(|&id| id != 0 && id != std::process::id())
        .filter_map(|process_id| {
            // SAFETY: Windows validates the PID and returns a new handle with query access only.
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
            if handle.is_null() {
                return None;
            }
            // SAFETY: This non-null handle belongs to this call and has not transferred ownership.
            let process = unsafe { OwnedHandle::from_raw_handle(handle) };
            let image = crate::windows::executable_path(process.as_raw_handle()).ok()?;
            let executable = fs::canonicalize(image).ok()?;
            canonical
                .contains(&executable)
                .then_some(WindowsInstalledProcess {
                    executable,
                    process_id,
                })
        })
        .collect())
}
