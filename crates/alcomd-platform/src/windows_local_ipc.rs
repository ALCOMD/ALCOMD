//! Core pipe peer identity, process image paths and Authenticode checks.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{from_mut, null_mut};

use tokio::net::windows::named_pipe::NamedPipeClient;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::Cryptography::{
    CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrustEx,
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use super::security::process_user_sid_string;

pub(super) fn verify_local_server_user(pipe: &NamedPipeClient, sid: &str) -> io::Result<()> {
    let handle = pipe.as_raw_handle();
    let pid = server_pid(handle)?;
    // SAFETY: a non-null OpenProcess result is an owned query handle for the named-pipe peer.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(denied());
    }
    // SAFETY: ownership transfers to OwnedHandle and the query handle closes on return.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    if process_user_sid_string(process.as_raw_handle()).map_err(|_| denied())? != sid
        || server_pid(handle)? != pid
    {
        return Err(denied());
    }
    Ok(())
}

impl super::IpcStream {
    /// Delegate foreground activation only to the connected Core, never to all processes.
    pub fn allow_core_foreground(&self) -> io::Result<()> {
        let Self::Client(pipe) = self else {
            return Err(denied());
        };
        let pid = server_pid(pipe.as_raw_handle())?;
        if pid == u32::MAX {
            return Err(denied());
        }
        // SAFETY: This PID comes from the current account-verified pipe, not RPC input.
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn server_pid(pipe: HANDLE) -> io::Result<u32> {
    let mut pid = 0;
    // SAFETY: `pipe` is borrowed from a live client handle; the output points to a writable u32.
    if unsafe { GetNamedPipeServerProcessId(pipe, &mut pid) } == 0 || pid == 0 {
        return Err(denied());
    }
    Ok(pid)
}

pub(crate) fn executable_path(process: HANDLE) -> io::Result<PathBuf> {
    let mut buffer = vec![0_u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: the process handle is borrowed; the buffer length is provided in UTF-16 code units.
    if unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(
        &buffer[..length as usize],
    )))
}

pub(crate) fn verify_publisher(path: &Path, publisher: &str) -> io::Result<()> {
    let image = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let wide_path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide_path.as_ptr(),
        hFile: image.as_raw_handle(),
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: from_mut(&mut file),
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: file and path outlive both WinVerifyTrustEx calls. The state is always closed
    // after any copied signer information has been read.
    let matches = unsafe {
        let trusted = WinVerifyTrustEx(null_mut(), &mut action, &mut data) == 0;
        let accepted = trusted && signer_matches(data.hWVTStateData, publisher);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrustEx(null_mut(), &mut action, &mut data);
        accepted
    };
    if matches { Ok(()) } else { Err(denied()) }
}

unsafe fn signer_matches(state: HANDLE, expected: &str) -> bool {
    if state.is_null() {
        return false;
    }
    // SAFETY: the caller holds an open, successfully verified WinTrust state.
    // Each borrowed chain object is checked for null before its use.
    unsafe {
        let data = WTHelperProvDataFromStateData(state);
        if data.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(data, 0, 0, 0);
        if signer.is_null() {
            return false;
        }
        let Some(entry) = WTHelperGetProvCertFromChain(signer, 0).as_ref() else {
            return false;
        };
        if entry.pCert.is_null() {
            return false;
        }
        let mut name = [0_u16; 257];
        let length = CertGetNameStringW(
            entry.pCert,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME.cast(),
            name.as_mut_ptr(),
            name.len() as u32,
        ) as usize;
        length > 1
            && length <= name.len()
            && name[..length - 1]
                .iter()
                .copied()
                .eq(expected.encode_utf16())
    }
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
