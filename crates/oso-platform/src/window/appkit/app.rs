//! oso's `NSApplication` subclass, in builds with the `browser` feature (ADR 0206). It is what
//! an embedded Chromium asks of the app, `CrAppProtocol`, `CrAppControlProtocol` and
//! `CefAppProtocol`: whether it is inside `sendEvent:`. It also gets the first look at each
//! event, which gives oso the keys it keeps while a child view has the keyboard.
//!
//! Must not depend on: the view, the run loop's hooks or the delegates. The first look goes
//! through the state.
//!
//! - The subclass is the app's class because `run` asks it for the shared application before
//!   anything else does. oso never calls `NSApplicationMain`, so an `Info.plist`'s
//!   `NSPrincipalClass` does not decide the class, in a bundle or a bare binary.
//! - The three protocols are registered by name before the class takes them. A framework
//!   loaded later that declares them gets these, as the runtime keeps one protocol per name.

use std::cell::{Cell, OnceCell};
use std::ffi::CStr;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyProtocol, Bool, ProtocolBuilder};
use objc2::{ClassType, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSResponder};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol};

use super::State;

/// The protocols, each with the one it extends, as Chromium's `base/apple` and CEF's
/// `cef_application_mac.h` declare them.
const CR_APP: &CStr = c"CrAppProtocol";
const CR_APP_CONTROL: &CStr = c"CrAppControlProtocol";
const CEF_APP: &CStr = c"CefAppProtocol";

pub(super) struct Ivars {
    /// Whether `sendEvent:` is running, as `isHandlingSendEvent` answers.
    handling: Cell<bool>,
    /// The window layer's state, once `run` has made it.
    state: OnceCell<&'static State>,
}

define_class!(
    // SAFETY:
    // - NSApplication may be subclassed, as Chromium's and CEF's apps do, and is used on the
    //   main thread only.
    // - `OsoApplication` does not implement `Drop`.
    #[unsafe(super(NSApplication, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OsoApplication"]
    #[ivars = Ivars]
    pub(super) struct OsoApplication;

    // SAFETY: `init` and `sendEvent:` override NSApplication's with the signatures AppKit
    // declares; the other two are `CrAppProtocol`'s and `CrAppControlProtocol`'s, with theirs.
    impl OsoApplication {
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Option<Retained<Self>> {
            let this = this.set_ivars(Ivars {
                handling: Cell::new(false),
                state: OnceCell::new(),
            });
            // SAFETY: NSApplication's designated initializer, with this signature.
            unsafe { msg_send![super(this), init] }
        }

        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> Bool {
            Bool::new(self.ivars().handling.get())
        }

        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling.set(handling.as_bool());
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let _sending = Sending::new(&self.ivars().handling);
            if let Some(state) = self.ivars().state.get()
                && state.takes_first(event)
            {
                return;
            }
            // SAFETY: NSApplication's own `sendEvent:`, which takes an `NSEvent *`.
            unsafe { msg_send![super(self), sendEvent: event] }
        }
    }
);

/// Marks `sendEvent:` as running until dropped, then puts back what was there, as a nested
/// `sendEvent:` must not clear the outer one's mark.
struct Sending<'a> {
    flag: &'a Cell<bool>,
    was: bool,
}

impl<'a> Sending<'a> {
    fn new(flag: &'a Cell<bool>) -> Self {
        Self {
            flag,
            was: flag.replace(true),
        }
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        self.flag.set(self.was);
    }
}

/// The subclass, conforming to the three protocols. Made on the main thread, in `run`; a
/// second call adopts nothing twice, as the runtime skips a protocol a class conforms to.
fn class() -> &'static AnyClass {
    let class = OsoApplication::class();
    let cr_app = protocol(CR_APP, None, |builder| {
        builder.add_method_description::<(), Bool>(sel!(isHandlingSendEvent), true);
    });
    let cr_app_control = protocol(CR_APP_CONTROL, Some(cr_app), |builder| {
        builder.add_method_description::<(Bool,), ()>(sel!(setHandlingSendEvent:), true);
    });
    let cef_app = protocol(CEF_APP, Some(cr_app_control), |_| {});
    for protocol in [cr_app, cr_app_control, cef_app] {
        if class.conforms_to(protocol) {
            continue;
        }
        // SAFETY: both pointers are valid and registered, and the class has the methods each
        // protocol requires. Adopting a protocol after the class is registered is allowed.
        unsafe { objc2::ffi::class_addProtocol(std::ptr::from_ref(class).cast_mut(), protocol) };
    }
    class
}

/// The protocol named `name`, registered with `methods` and extending `parent` unless one of
/// that name is there already.
fn protocol(
    name: &CStr,
    parent: Option<&AnyProtocol>,
    methods: impl FnOnce(&mut ProtocolBuilder),
) -> &'static AnyProtocol {
    if let Some(known) = AnyProtocol::get(name) {
        return known;
    }
    let mut builder = ProtocolBuilder::new(name).expect("a protocol can be made");
    if let Some(parent) = parent {
        builder.add_protocol(parent);
    }
    methods(&mut builder);
    builder.register()
}

/// The shared application, made of oso's subclass. Made elsewhere first, it is a plain
/// `NSApplication`, and an embedded browser would refuse it, which is logged.
pub(super) fn shared(_main_thread: MainThreadMarker) -> Retained<NSApplication> {
    let class = class();
    // SAFETY: `+sharedApplication` takes nothing and returns `NSApp`, made of the receiving
    // class if there is none yet; the receiver is a subclass of NSApplication.
    let app: Retained<NSApplication> = unsafe { msg_send![class, sharedApplication] };
    if !app.isKindOfClass(class) {
        log::error!("the app was made before the window layer ran: a browser cannot start");
    }
    app
}

/// Gives the app the state its first look at each event goes through.
pub(super) fn attach(app: &NSApplication, state: &'static State) {
    if let Some(app) = app.downcast_ref::<OsoApplication>() {
        let _ = app.ivars().state.set(state);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use objc2::runtime::AnyProtocol;
    use objc2::sel;

    use super::{CEF_APP, CR_APP, CR_APP_CONTROL, Sending, class};

    #[test]
    fn the_class_conforms_to_what_cef_asks_of_the_app() {
        let class = class();
        for name in [CR_APP, CR_APP_CONTROL, CEF_APP] {
            let protocol = AnyProtocol::get(name).expect("registered");
            assert!(class.conforms_to(protocol), "{name:?}");
        }
        let cef_app = AnyProtocol::get(CEF_APP).expect("registered");
        let cr_app = AnyProtocol::get(CR_APP).expect("registered");
        assert!(
            cef_app.conforms_to(cr_app),
            "CefAppProtocol extends CrAppProtocol"
        );
        for selector in [
            sel!(isHandlingSendEvent),
            sel!(setHandlingSendEvent:),
            sel!(sendEvent:),
        ] {
            assert!(class.responds_to(selector), "{selector}");
        }
        assert!(
            class
                .superclass()
                .is_some_and(|parent| parent.name() == c"NSApplication")
        );
        // A second call adopts nothing twice and gives the same class.
        assert!(std::ptr::eq(class, super::class()));
    }

    #[test]
    fn sending_marks_until_dropped_and_puts_back_the_outer_mark() {
        let flag = Cell::new(false);
        {
            let _outer = Sending::new(&flag);
            assert!(flag.get());
            {
                let _inner = Sending::new(&flag);
                assert!(flag.get());
            }
            assert!(flag.get(), "the inner send leaves the outer one marked");
            flag.set(false);
        }
        assert!(!flag.get());
        flag.set(true);
        drop(Sending::new(&flag));
        assert!(flag.get(), "a send that starts marked ends marked");
    }
}
