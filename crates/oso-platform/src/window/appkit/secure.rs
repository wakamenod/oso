//! Secure event input from HIToolbox (Carbon), which keeps keystrokes for the app with the
//! keyboard focus, as a password field has it (ADR 0073), and `State`'s calls of it, which go
//! through `gate::SecureInput` so that every enable has its disable.
//!
//! Must not depend on: the view, the delegates or the run loop's hooks.

use objc2_app_kit::NSApplication;
use objc2_foundation::MainThreadMarker;

use super::{State, gate};

// HIToolbox is part of the Carbon framework, which AppKit loads already. No crate binds these.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
    #[cfg(any(feature = "dev", feature = "browser"))]
    fn IsSecureEventInputEnabled() -> u8;
}

/// Enables secure input for this process. `false` if the system refused.
pub(super) fn enable(_mtm: MainThreadMarker) -> bool {
    // SAFETY: a Carbon call with no arguments, made on the main thread, which the marker
    // proves, and paired with `disable` by `gate::SecureInput`.
    unsafe { EnableSecureEventInput() == 0 }
}

/// Releases one enable of secure input. `false` if the system refused.
pub(super) fn disable(_mtm: MainThreadMarker) -> bool {
    // SAFETY: as for `enable`; called only for an enable this process holds.
    unsafe { DisableSecureEventInput() == 0 }
}

/// Whether any process has secure input on: the system's flag, not oso's own. For the dev
/// socket's check, and for whether a web page's view types in a password field (ADR 0206, B3a).
#[cfg(any(feature = "dev", feature = "browser"))]
pub(super) fn any_enabled(_mtm: MainThreadMarker) -> bool {
    // SAFETY: a Carbon call with no arguments, which only reads, on the main thread.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

impl State {
    /// Changes what secure input depends on, then makes the calls that asks for. The state
    /// each call hopes for is stored before it, so that a notice coming during one reads it as
    /// it will be.
    pub(super) fn update_secure(&self, change: impl FnOnce(&mut gate::SecureInput)) {
        let mut secure = self.secure.get();
        change(&mut secure);
        let mtm = self.mtm;
        secure.settle(|step, hoped| {
            self.secure.set(hoped);
            let accepted = match step {
                gate::SecureStep::Enable => enable(mtm),
                gate::SecureStep::Disable => disable(mtm),
            };
            if !accepted {
                log::warn!("the system refused a change of secure input; asking again later");
            }
            accepted
        });
        self.secure.set(secure);
    }

    /// Reads whether oso is the active app and its window has the keyboard from AppKit, so that
    /// a notice missed cannot leave secure input wrong.
    pub(super) fn read_focus_for_secure_input(&self) {
        let active = NSApplication::sharedApplication(self.mtm).isActive();
        let key = self
            .window
            .get()
            .is_some_and(|(window, _, _)| window.isKeyWindow());
        self.update_secure(|secure| {
            secure.set_active(active);
            secure.set_key(key);
        });
    }
}
