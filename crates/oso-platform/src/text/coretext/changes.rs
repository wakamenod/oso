//! Hearing that the installed fonts changed (ADR 0377): macOS tells every running program so
//! through CoreFoundation's local notification center, on its main run loop.
//!
//! Must not depend on: `control`, `oso-core` or the GPU, or what is done about a change.

use std::ffi::c_void;
use std::ptr;

use objc2_core_foundation::CFString;
use objc2_core_text::kCTFontManagerRegisteredFontsChangedNotification;

/// What a change calls.
type Tell = Box<dyn Fn() + Send + Sync>;

/// `CFNotificationCallback`.
type Callback = extern "C" fn(
    center: *const c_void,
    observer: *const c_void,
    name: *const c_void,
    object: *const c_void,
    information: *const c_void,
);

/// `CFNotificationSuspensionBehaviorDeliverImmediately`.
const DELIVER_IMMEDIATELY: isize = 4;

// CoreFoundation, which every macOS program links.
unsafe extern "C" {
    fn CFNotificationCenterGetLocalCenter() -> *const c_void;
    fn CFNotificationCenterAddObserver(
        center: *const c_void,
        observer: *const c_void,
        callback: Callback,
        name: *const CFString,
        object: *const c_void,
        suspension: isize,
    );
}

/// Calls `tell` at each change, for the life of the process.
pub(in crate::text) fn on_fonts_changed(tell: Tell) {
    // Never taken back, as nothing ends the wish to hear of a change.
    let observer: &'static Tell = Box::leak(Box::new(tell));
    // SAFETY: the constant is the framework's, valid for the life of the process.
    let name: &CFString = unsafe { kCTFontManagerRegisteredFontsChangedNotification };
    // SAFETY: it takes nothing, and gives the process's one center, never released.
    let center = unsafe { CFNotificationCenterGetLocalCenter() };
    if center.is_null() {
        return;
    }
    // SAFETY: `center` is live; `observer` points to a `Tell` that lives for good, and `changed`
    // reads it as one; `name` is a live string; a null object means a change from any.
    unsafe {
        CFNotificationCenterAddObserver(
            center,
            ptr::from_ref(observer).cast(),
            changed,
            name,
            ptr::null(),
            DELIVER_IMMEDIATELY,
        );
    }
}

/// The system says that the fonts changed.
extern "C" fn changed(
    _center: *const c_void,
    observer: *const c_void,
    _name: *const c_void,
    _object: *const c_void,
    _information: *const c_void,
) {
    // SAFETY: `observer` is the `Tell` that `on_fonts_changed` leaked and registered with this
    // function, valid for the life of the process, and it may be called from any thread.
    let tell = unsafe { &*observer.cast::<Tell>() };
    tell();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    unsafe extern "C" {
        fn CFNotificationCenterPostNotification(
            center: *const c_void,
            name: *const CFString,
            object: *const c_void,
            information: *const c_void,
            immediately: u8,
        );
    }

    #[test]
    fn a_change_posted_as_the_system_does_is_heard() {
        let heard = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&heard);
        on_fonts_changed(Box::new(move || {
            counts.fetch_add(1, Ordering::SeqCst);
        }));
        for expected in 1..=2 {
            // SAFETY: the center and the name are live, and no object or information is given;
            // the observers are called before it returns.
            unsafe {
                CFNotificationCenterPostNotification(
                    CFNotificationCenterGetLocalCenter(),
                    kCTFontManagerRegisteredFontsChangedNotification,
                    ptr::null(),
                    ptr::null(),
                    1,
                );
            }
            assert_eq!(heard.load(Ordering::SeqCst), expected);
        }
    }
}
