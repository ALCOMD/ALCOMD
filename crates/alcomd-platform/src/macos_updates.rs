//! Native Sparkle controller for the complete installed app bundle.

#![allow(unsafe_code)]

use std::cell::OnceCell;
use std::ptr;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{MainThreadMarker, msg_send};
use objc2_foundation::{NSBundle, NSString};

thread_local! {
    static UPDATER: OnceCell<Retained<AnyObject>> = const { OnceCell::new() };
}

/// Starts Sparkle's own preference-aware update cycle on the main thread. Dev
/// executables without the bundled framework have no updater.
pub fn start_macos_updates() {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    UPDATER.with(|updater| {
        if updater.get().is_some() {
            return;
        }
        if let Some(controller) = load_controller(main_thread) {
            let _ = updater.set(controller);
        }
    });
}

fn load_controller(_main_thread: MainThreadMarker) -> Option<Retained<AnyObject>> {
    let gui = std::env::current_exe().ok()?;
    crate::macos_installation_core(&gui).ok()??;
    let contents = gui.parent()?.parent()?;
    let framework = contents.join("Frameworks/Sparkle.framework");
    let framework = NSBundle::bundleWithPath(&NSString::from_str(framework.to_str()?))?;
    // SAFETY: Load only the reviewed framework at its sealed path in this app;
    // no path, name, or mach-O code is accepted from the update feed here.
    if !unsafe { framework.load() } {
        return None;
    }
    let updater = AnyClass::get(c"SPUStandardUpdaterController")?;
    // SAFETY: The bundled Sparkle 2 framework publishes this Cocoa initializer.
    // It is invoked on the main thread, with nil for both optional delegates.
    unsafe {
        let allocated: Allocated<AnyObject> = msg_send![updater, alloc];
        msg_send![allocated,
            initWithStartingUpdater: Bool::YES,
            updaterDelegate: ptr::null::<AnyObject>(),
            userDriverDelegate: ptr::null::<AnyObject>()
        ]
    }
}
