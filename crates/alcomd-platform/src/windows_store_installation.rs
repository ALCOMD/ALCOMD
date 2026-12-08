//! Windows Store package registration and activation for the official desktop product.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Storage::Packaging::Appx::{
        GetCurrentPackageFamilyName, GetCurrentPackagePath, GetPackagePathByFullName,
        GetPackagesByPackageFamily, PACKAGE_ID, PackageFamilyNameFromId,
    },
    System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance},
    UI::Shell::{ACTIVATEOPTIONS, AO_NONE, ApplicationActivationManager},
};
use windows_sys::core::{GUID, HRESULT, IUnknown_Vtbl, PCWSTR};

use crate::windows::ComInitializationGuard;

const MARKER_PREFIX: &[u8] = b"ALCOMD-MSIX-PACKAGE-FAMILY\0";
const FAMILY: &str = env!("ALCOMD_MSIX_PACKAGE_FAMILY");
const MAX_PACKAGE_QUERY: u32 = 32_768;
const MAX_PACKAGE_NAMES: u32 = 16;
const IID_APPLICATION_ACTIVATION_MANAGER: GUID =
    GUID::from_u128(0x2e941141_7f97_4756_ba1d_9decde894a3d);
static BUILD_IDENTITY: [u8; MARKER_PREFIX.len() + FAMILY.len() + 1] = build_identity();

/// Internal desktop activation argument for starting the installed Core without a window.
pub const WINDOWS_STORE_CORE_ARGUMENT: &str = "--start-packaged-core";

// The documented IApplicationActivationManager vtable prefix (shobjidl_core.h).
#[repr(C)]
struct ApplicationActivationManagerVtable {
    base: IUnknown_Vtbl,
    activate_application: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        PCWSTR,
        ACTIVATEOPTIONS,
        *mut u32,
    ) -> HRESULT,
}

const fn build_identity() -> [u8; MARKER_PREFIX.len() + FAMILY.len() + 1] {
    let mut identity = [0; MARKER_PREFIX.len() + FAMILY.len() + 1];
    let mut index = 0;
    while index < MARKER_PREFIX.len() {
        identity[index] = MARKER_PREFIX[index];
        index += 1;
    }
    let mut offset = 0;
    while offset < FAMILY.len() {
        identity[index + offset] = FAMILY.as_bytes()[offset];
        offset += 1;
    }
    identity
}

/// The package family frozen into the signed Windows product runtime at build time.
pub fn windows_store_package_family() -> Option<&'static str> {
    let marker = std::hint::black_box(&BUILD_IDENTITY);
    let family = marker.strip_prefix(MARKER_PREFIX)?.strip_suffix(&[0])?;
    (!family.is_empty())
        .then(|| std::str::from_utf8(family).ok())
        .flatten()
}

/// Converts Store Name and Publisher to the canonical package family using Windows.
pub fn windows_package_family_from_identity(name: &str, publisher: &str) -> io::Result<String> {
    let mut name = wide_input(name)?;
    let mut publisher = wide_input(publisher)?;
    let id = PACKAGE_ID {
        name: name.as_mut_ptr(),
        publisher: publisher.as_mut_ptr(),
        ..Default::default()
    };
    string_query(|size, value| {
        // SAFETY: id and the terminated owned strings remain live across the call.
        // The query supplies a null sizing buffer or a buffer of the requested capacity.
        (unsafe { PackageFamilyNameFromId(&id, size, value) }) as u32
    })?
    .ok_or_else(invalid_identity)
}

/// The current process package must match the configured Store identity exactly.
pub fn windows_in_store_package() -> io::Result<bool> {
    let Some(approved) = windows_store_package_family() else {
        return Ok(false);
    };
    Ok(current_package_family()?.is_some_and(|family| family.eq_ignore_ascii_case(approved)))
}

/// A protected runtime belonging to the current Windows Store package.
pub fn windows_current_store_runtime(executable: &Path) -> io::Result<Option<PathBuf>> {
    if !windows_in_store_package()? {
        return Ok(None);
    }
    let package = string_query(|size, value| {
        // SAFETY: The query supplies a null sizing buffer or a writable buffer
        // of the advertised capacity; Windows does not retain either pointer.
        (unsafe { GetCurrentPackagePath(size, value) }) as u32
    })?
    .ok_or_else(invalid_identity)?;
    let runtime = Path::new(&package)
        .join("runtime")
        .join(env!("CARGO_PKG_VERSION"));
    let (runtime, _) = crate::resolve_plain_storage_directory(&runtime)?;
    let actual = std::fs::canonicalize(executable)?;
    if actual.parent() != Some(runtime.as_path()) {
        return Err(invalid_identity());
    }
    Ok(Some(runtime))
}

/// The packages of the configured Store family registered for the current user.
pub fn windows_store_registered_package_names() -> io::Result<Vec<String>> {
    let Some(family) = windows_store_package_family() else {
        return Ok(Vec::new());
    };
    registered_package_names(family)
}

pub(crate) fn registered_package_names(family: &str) -> io::Result<Vec<String>> {
    let family = wide_input(family)?;
    let mut count = 0;
    let mut length = 0;
    // SAFETY: family is terminated and count/length are query outputs. The
    // absent output arrays request the required allocation sizes only.
    let result = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            null_mut(),
            &mut length,
            null_mut(),
        )
    } as u32;
    if result == ERROR_SUCCESS && count == 0 {
        return Ok(Vec::new());
    }
    if result != ERROR_INSUFFICIENT_BUFFER {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    if !(1..=MAX_PACKAGE_NAMES).contains(&count) || !(1..=MAX_PACKAGE_QUERY).contains(&length) {
        return Err(invalid_identity());
    }
    let mut pointers = vec![null_mut(); count as usize];
    let mut names = vec![0u16; length as usize];
    // SAFETY: both output allocations have the queried capacities, and the
    // terminated family string and mutable counts live through the call.
    let result = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            pointers.as_mut_ptr(),
            &mut length,
            names.as_mut_ptr(),
        )
    } as u32;
    if result != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    if count as usize > pointers.len() || length as usize > names.len() {
        return Err(invalid_identity());
    }
    let names = &names[..length as usize];
    pointers[..count as usize]
        .iter()
        .map(|pointer| {
            let offset = pointer
                .addr()
                .checked_sub(names.as_ptr().addr())
                .filter(|offset| offset % size_of::<u16>() == 0)
                .map(|offset| offset / size_of::<u16>())
                .ok_or_else(invalid_identity)?;
            read_wide(names.get(offset..).ok_or_else(invalid_identity)?)
        })
        .collect()
}

/// The current registered package payload path for placement checks.
pub(crate) fn registered_store_runtime() -> io::Result<Option<PathBuf>> {
    let packages = windows_store_registered_package_names()?;
    let package = match packages.as_slice() {
        [] => return Ok(None),
        [package] => package,
        _ => return Err(invalid_identity()),
    };
    let directory = std::fs::read_dir(package_install_directory(package)?.join("runtime"))?;
    let mut runtime = None;
    for entry in directory {
        let entry = entry?;
        let name = entry.file_name();
        let version = name
            .to_str()
            .and_then(|name| name.parse::<semver::Version>().ok())
            .filter(|version| version.major == 4 && version.build.is_empty())
            .ok_or_else(invalid_identity)?;
        if Some(version.to_string().as_str()) != name.to_str()
            || runtime.is_some()
            || !entry.file_type()?.is_dir()
        {
            return Err(invalid_identity());
        }
        runtime = Some(crate::resolve_plain_storage_directory(&entry.path())?.0);
    }
    runtime.ok_or_else(invalid_identity).map(Some)
}

pub(crate) fn package_install_directory(package: &str) -> io::Result<PathBuf> {
    let package = wide_input(package)?;
    string_query(|size, value| {
        // SAFETY: package is terminated and the output is owned by the query.
        (unsafe { GetPackagePathByFullName(package.as_ptr(), size, value) }) as u32
    })?
    .map(PathBuf::from)
    .ok_or_else(invalid_identity)
}

/// Activates the package's desktop entry in Core startup mode under the caller's account.
pub fn windows_activate_store_core() -> io::Result<()> {
    let family = windows_store_package_family().ok_or_else(invalid_identity)?;
    if windows_store_registered_package_names()?.len() != 1 {
        return Err(invalid_identity());
    }
    let app = wide_input(&format!("{family}!Desktop"))?;
    let arguments = wide_input(WINDOWS_STORE_CORE_ARGUMENT)?;
    let _apartment = ComInitializationGuard::initialize()?;
    let mut manager = null_mut();
    // SAFETY: the class and interface are Windows SDK constants. A successful
    // call returns one owned COM reference in the writable manager pointer.
    let result = unsafe {
        CoCreateInstance(
            &ApplicationActivationManager,
            null_mut(),
            CLSCTX_LOCAL_SERVER,
            &IID_APPLICATION_ACTIVATION_MANAGER,
            &mut manager,
        )
    };
    if result < 0 || manager.is_null() {
        return Err(activation_error(result));
    }
    let mut process_id = 0;
    // SAFETY: manager owns a live interface of the exact requested IID. Windows
    // receives terminated strings and a writable process ID. Release balances
    // the owned reference before apartment shutdown, even on activation failure.
    let result = unsafe {
        let vtable = &**manager.cast::<*const ApplicationActivationManagerVtable>();
        let result = (vtable.activate_application)(
            manager,
            app.as_ptr(),
            arguments.as_ptr(),
            AO_NONE,
            &mut process_id,
        );
        (vtable.base.Release)(manager);
        result
    };
    if result < 0 {
        return Err(activation_error(result));
    }
    Ok(())
}

fn activation_error(result: HRESULT) -> io::Error {
    io::Error::other(format!(
        "Windows did not accept packaged Core activation ({result:#010x})"
    ))
}

fn current_package_family() -> io::Result<Option<String>> {
    string_query(|size, value| {
        // SAFETY: The query supplies the sizing or writable buffer required by the API.
        (unsafe { GetCurrentPackageFamilyName(size, value) }) as u32
    })
}

fn wide_input(value: &str) -> io::Result<Vec<u16>> {
    if value.is_empty() || value.contains('\0') || value.len() > 8_192 {
        return Err(invalid_identity());
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

fn string_query(mut query: impl FnMut(*mut u32, *mut u16) -> u32) -> io::Result<Option<String>> {
    let mut length = 0;
    match query(&mut length, null_mut()) {
        APPMODEL_ERROR_NO_PACKAGE => return Ok(None),
        ERROR_INSUFFICIENT_BUFFER if (1..=MAX_PACKAGE_QUERY).contains(&length) => {}
        ERROR_INSUFFICIENT_BUFFER => return Err(invalid_identity()),
        status => return Err(io::Error::from_raw_os_error(status as i32)),
    }
    let mut value = vec![0; length as usize];
    let status = query(&mut length, value.as_mut_ptr());
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let value = value.get(..length as usize).ok_or_else(invalid_identity)?;
    read_wide(value).map(Some)
}

fn read_wide(value: &[u16]) -> io::Result<String> {
    let end = value
        .iter()
        .position(|n| *n == 0)
        .ok_or_else(invalid_identity)?;
    let name = String::from_utf16(&value[..end]).map_err(|_| invalid_identity())?;
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(invalid_identity());
    }
    Ok(name)
}

fn invalid_identity() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Windows Store installation identity is invalid",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_derives_the_package_family_from_the_publisher() -> io::Result<()> {
        let family =
            windows_package_family_from_identity("ALCOMD.Test", "CN=ALCOMD Packaging Test")?;
        assert!(family.starts_with("ALCOMD.Test_"));
        assert_eq!(family.len(), "ALCOMD.Test_".len() + 13);
        assert_ne!(
            family,
            windows_package_family_from_identity("ALCOMD.Test", "CN=Different Publisher")?
        );
        assert!(
            windows_package_family_from_identity("bad\0input", "CN=ALCOMD Packaging Test").is_err()
        );
        assert_eq!(
            windows_store_package_family(),
            option_env!("ALCOMD_MSIX_PACKAGE_FAMILY")
        );
        Ok(())
    }
}
