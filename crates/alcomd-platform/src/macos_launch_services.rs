//! Launch Services desktop associations on macOS 11 and later.
#![allow(unsafe_code)]

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2_foundation::{NSString, NSURL};

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSRegisterURL(url: *const c_void, update: u8) -> i32;
    fn LSSetDefaultHandlerForURLScheme(scheme: *const c_void, id: *const c_void) -> i32;
    fn LSSetDefaultRoleHandlerForContentType(
        ty: *const c_void,
        roles: u32,
        id: *const c_void,
    ) -> i32;
    // Apple declares a borrowed CFStringRef, an UInt32 role mask, an optional
    // CFErrorRef out pointer, and an owned, nullable CFURLRef return value.
    // https://developer.apple.com/documentation/coreservices/1447734-lscopydefaultapplicationurlforco?language=objc
    fn LSCopyDefaultApplicationURLForContentType(
        content_type: *const c_void,
        roles: u32,
        error: *mut *mut c_void,
    ) -> *const c_void;
}

/// Publish the running bundle and request the selected scheme or document type.
pub fn macos_request_default(
    url: &NSURL,
    id: &NSString,
    target: &NSString,
    protocol: bool,
) -> std::io::Result<()> {
    let check = |status: i32| {
        if status == 0 {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "Launch Services OSStatus {status}"
            )))
        }
    };
    let target = std::ptr::from_ref(target).cast();
    let id = std::ptr::from_ref(id).cast();
    // SAFETY: NSURL and NSString are toll-free bridged to CFURL and CFString.
    // All references are borrowed for these synchronous calls. Boolean is UInt8.
    unsafe {
        check(LSRegisterURL(std::ptr::from_ref(url).cast(), 1))?;
        check(if protocol {
            LSSetDefaultHandlerForURLScheme(target, id)
        } else {
            LSSetDefaultRoleHandlerForContentType(target, u32::MAX, id)
        })
    }
}

/// Queries the default application for a content type on macOS 11, before AppKit exposed it.
pub fn macos_application_for_content_type(identifier: &NSString) -> Option<Retained<NSURL>> {
    const ALL_ROLES: u32 = u32::MAX;
    // SAFETY: The live NSString is toll-free bridged to CFString and is borrowed
    // for the call. Launch Services accepts a null error pointer; no error is
    // transferred. The returned CFURL is either null or a +1 reference toll-free
    // bridged to NSURL. Retained adopts that reference and releases it on drop.
    unsafe {
        let url = LSCopyDefaultApplicationURLForContentType(
            std::ptr::from_ref(identifier).cast(),
            ALL_ROLES,
            std::ptr::null_mut(),
        );
        Retained::from_raw(url.cast_mut().cast::<NSURL>())
    }
}
