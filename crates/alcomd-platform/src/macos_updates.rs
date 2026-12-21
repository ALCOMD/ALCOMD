//! Native Sparkle source selection for complete app bundle updates.

#![allow(unsafe_code)]

use std::cell::{OnceCell, RefCell};
use std::ptr;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSBundle, NSString};

struct Controller {
    controller: Retained<AnyObject>,
    _delegate: Retained<AnyObject>,
}

struct Sources {
    official: String,
    mirror: String,
    prefer_mirror: bool,
    allow_backup: bool,
    backup: bool,
    selected_build: Option<String>,
}

thread_local! {
    static UPDATER: OnceCell<Controller> = const { OnceCell::new() };
    static SOURCES: RefCell<Option<Sources>> = const { RefCell::new(None) };
}

/// Starts or reconfigures the existing Sparkle updater on the Cocoa main thread.
pub fn start_macos_updates(
    official: String,
    mirror: String,
    prefer_mirror: bool,
    allow_backup: bool,
) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let changed = SOURCES.with(|cell| {
        let mut current = cell.borrow_mut();
        if current.as_ref().is_some_and(|s| {
            s.official == official
                && s.mirror == mirror
                && s.prefer_mirror == prefer_mirror
                && s.allow_backup == allow_backup
        }) {
            return false;
        }
        *current = Some(Sources {
            official,
            mirror,
            prefer_mirror,
            allow_backup,
            backup: false,
            selected_build: None,
        });
        true
    });
    UPDATER.with(|cell| {
        if let Some(existing) = cell.get() {
            if changed {
                // SAFETY: Existing Cocoa controller and updater, called from the main thread.
                unsafe {
                    let updater: Retained<AnyObject> = msg_send![&existing.controller, updater];
                    let _: () = msg_send![&updater, resetUpdateCycleAfterShortDelay];
                }
            }
        } else if let Some(controller) = load_controller(main_thread) {
            let _ = cell.set(controller);
        }
    });
}

/// Requests Sparkle's interactive check, only while its installed controller is available.
pub fn check_macos_updates() -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    UPDATER.with(|cell| {
        let Some(controller) = cell.get() else {
            return false;
        };
        // SAFETY: The retained SPUStandardUpdaterController owns this SPUUpdater.
        // Both documented selectors run on Cocoa's main thread.
        unsafe {
            let updater: Retained<AnyObject> = msg_send![&controller.controller, updater];
            let available: Bool = msg_send![&updater, canCheckForUpdates];
            if !available.as_bool() {
                return false;
            }
            let _: () = msg_send![&updater, checkForUpdates];
        }
        true
    })
}

fn load_controller(_main_thread: MainThreadMarker) -> Option<Controller> {
    let gui = std::env::current_exe().ok()?;
    crate::macos_installation_core(&gui).ok()??;
    let contents = gui.parent()?.parent()?;
    let framework = contents.join("Frameworks/Sparkle.framework");
    let framework = NSBundle::bundleWithPath(&NSString::from_str(framework.to_str()?))?;
    // SAFETY: Load only the reviewed framework at its sealed path in this app.
    if !unsafe { framework.load() } {
        return None;
    }
    let class = AnyClass::get(c"SPUStandardUpdaterController")?;
    let delegate_class = delegate_class()?;
    // SAFETY: Sparkle's documented initializer retains the controller on the main thread.
    // Keep our delegate alive separately because Sparkle holds it weakly.
    unsafe {
        let delegate: Retained<AnyObject> = msg_send![delegate_class, new];
        let allocated: Allocated<AnyObject> = msg_send![class, alloc];
        let controller: Option<Retained<AnyObject>> = msg_send![allocated,
            initWithStartingUpdater: Bool::YES,
            updaterDelegate: &*delegate,
            userDriverDelegate: ptr::null::<AnyObject>()
        ];
        Some(Controller {
            controller: controller?,
            _delegate: delegate,
        })
    }
}

fn delegate_class() -> Option<&'static AnyClass> {
    if let Some(class) = AnyClass::get(c"ALCOMDUpdateSourceDelegate") {
        return Some(class);
    }
    let mut builder =
        ClassBuilder::new(c"ALCOMDUpdateSourceDelegate", AnyClass::get(c"NSObject")?)?;
    // SAFETY: The function signatures implement the documented SPUUpdaterDelegate selectors.
    unsafe {
        builder.add_method(
            sel!(feedURLStringForUpdater:),
            feed as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSString,
        );
        builder.add_method(
            sel!(updater:shouldProceedWithUpdate:updateCheck:error:),
            approve
                as extern "C" fn(
                    *mut AnyObject,
                    Sel,
                    *mut AnyObject,
                    *mut AnyObject,
                    isize,
                    *mut *mut AnyObject,
                ) -> Bool,
        );
        builder.add_method(
            sel!(updater:didFinishUpdateCycleForUpdateCheck:error:),
            finished as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject, isize, *const AnyObject),
        );
    }
    Some(builder.register())
}

extern "C" fn feed(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> *mut NSString {
    SOURCES.with(|cell| {
        let sources = cell.borrow();
        let Some(sources) = sources.as_ref() else {
            return ptr::null_mut();
        };
        let url = if sources.prefer_mirror != sources.backup {
            &sources.mirror
        } else {
            &sources.official
        };
        Retained::autorelease_return(NSString::from_str(url))
    })
}

extern "C" fn approve(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    item: *mut AnyObject,
    _: isize,
    _: *mut *mut AnyObject,
) -> Bool {
    // SAFETY: Sparkle passes a live SUAppcastItem with the documented versionString getter.
    let build: Retained<NSString> = unsafe { msg_send![item, versionString] };
    SOURCES.with(|cell| {
        let mut sources = cell.borrow_mut();
        let Some(sources) = sources.as_mut() else {
            return Bool::NO;
        };
        let build = build.to_string();
        if sources.backup
            && sources
                .selected_build
                .as_ref()
                .is_some_and(|selected| selected != &build)
        {
            return Bool::NO;
        }
        sources.selected_build = Some(build);
        Bool::YES
    })
}

extern "C" fn finished(
    _: *mut AnyObject,
    _: Sel,
    updater: *mut AnyObject,
    kind: isize,
    error: *const AnyObject,
) {
    // SAFETY: The nullable NSError only needs to live for this delegate callback.
    let unavailable = unsafe { error.as_ref() }.is_some_and(source_unavailable);
    let retry = SOURCES.with(|cell| {
        let mut sources = cell.borrow_mut();
        let Some(sources) = sources.as_mut() else {
            return false;
        };
        if sources.allow_backup && !sources.backup && unavailable && matches!(kind, 0 | 1) {
            sources.backup = true;
            true
        } else {
            sources.backup = false;
            sources.selected_build = None;
            false
        }
    });
    if retry {
        let selector = if kind == 0 {
            sel!(checkForUpdates)
        } else {
            sel!(checkForUpdatesInBackground)
        };
        // SAFETY: Schedule the same check after Sparkle has finished the current main-loop callback.
        unsafe {
            let _: () = msg_send![updater, performSelector: selector,
                withObject: ptr::null::<AnyObject>(), afterDelay: 0.0_f64];
        }
    }
}

fn source_unavailable(error: &AnyObject) -> bool {
    // SAFETY: The callback passes NSError. Query only the domain, code and underlying NSError.
    let (code, domain): (isize, Retained<NSString>) =
        unsafe { (msg_send![error, code], msg_send![error, domain]) };
    if domain.to_string() == "NSURLErrorDomain" {
        return matches!(code, -1001 | -1005..=-1003 | -1009 | -1011 | -1008);
    }
    if !matches!(code, 1002 | 2001) {
        return false;
    }
    // SAFETY: NSError.userInfo is an NSDictionary. NSUnderlyingError, when present,
    // holds an NSError. Retained keeps both objects alive while we read code and domain.
    unsafe {
        let info: Retained<AnyObject> = msg_send![error, userInfo];
        let key = NSString::from_str("NSUnderlyingError");
        let underlying: Option<Retained<AnyObject>> = msg_send![&info, objectForKey: &*key];
        underlying.as_deref().is_some_and(|error| {
            let code: isize = msg_send![error, code];
            let domain: Retained<NSString> = msg_send![error, domain];
            domain.to_string() == "NSURLErrorDomain"
                && matches!(code, -1001 | -1005..=-1003 | -1009 | -1011 | -1008)
        })
    }
}
