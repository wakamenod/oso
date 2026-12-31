//! How oso comes on the screen: the app in the Dock and in front, its window, and its sign for the
//! person's attention. A dev build can show less: `OSO_DEV_NO_ACTIVATE` leaves the keyboard to the
//! app in front, and `OSO_DEV_NO_WINDOW` shows nothing at all, for the end-to-end run beside the one
//! with real windows (ADR 0381).
//!
//! Must not depend on: the view, the run loop's hooks or what the handler is.

use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSRequestUserAttentionType, NSWindow,
};

use super::State;
#[cfg(feature = "dev")]
use super::{Delivery, Event};

/// Whether this dev build was started to show no window (`OSO_DEV_NO_WINDOW`, ADR 0381). A program
/// oso starts is not given the variable, and the instance an `oso-restart` starts is.
#[cfg(feature = "dev")]
pub fn no_window_asked() -> bool {
    std::env::var_os("OSO_DEV_NO_WINDOW").is_some()
}

/// Whether oso takes the keyboard as it starts and shows its window: always, but in a dev build
/// started with `OSO_DEV_NO_ACTIVATE` set, which neither activates nor makes its window key, and
/// so leaves the keyboard to the app in front, for checks that run beside the person's own apps.
fn takes_focus() -> bool {
    #[cfg(feature = "dev")]
    if std::env::var_os("OSO_DEV_NO_ACTIVATE").is_some() {
        return false;
    }
    true
}

impl State {
    /// The app has launched: it goes in the Dock, and in front.
    pub(super) fn show_app(&self) {
        let app = NSApplication::sharedApplication(self.mtm);
        #[cfg(feature = "dev")]
        if self.no_window {
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            return;
        }
        // Only once launched, as winit does: set before, the window comes up later.
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        // Launched from a terminal, an unbundled app is not in front unless it asks.
        if takes_focus() {
            #[expect(
                deprecated,
                reason = "`activate` does not bring an unbundled app forward"
            )]
            app.activateIgnoringOtherApps(true);
        }
    }

    /// Shows `window`, with the keyboard.
    pub(super) fn show_window(&'static self, window: &NSWindow) {
        #[cfg(feature = "dev")]
        if self.no_window {
            // The handler hears what a window that came in front tells it.
            self.deliver(Delivery::Window(Event::Focused));
            return;
        }
        if takes_focus() {
            window.makeKeyAndOrderFront(None);
        } else {
            window.orderFront(None);
        }
    }

    /// Asks for the person's attention, without taking the keyboard from another app.
    pub(super) fn ask_for_attention(&self) {
        #[cfg(feature = "dev")]
        if self.no_window {
            return;
        }
        // The request's number cancels it, which nothing does: it ends by itself once the app is
        // in front.
        let _ = NSApplication::sharedApplication(self.mtm)
            .requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
    }
}
