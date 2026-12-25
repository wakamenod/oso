//! How the app looks around what oso draws: whether it is dark or light (ADR 0329), which is
//! the whole app's, as web pages follow the app's appearance and not their window's; and
//! whether the window shows what is behind it (ADR 0257). It also reads whether the person asked
//! the system for less motion (ADR 0299).
//!
//! Must not depend on: the handler, the view or the run loop's hooks; it sets what it is told.

use objc2_app_kit::{NSAppearance, NSApplication, NSColor, NSWindow, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSString};

/// Whether "Reduce motion" is on in the system's settings now.
pub(super) fn reduces_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Makes the app look dark or light, whatever the system's setting is.
pub(super) fn set_dark(mtm: MainThreadMarker, dark: bool) {
    let look = NSAppearance::appearanceNamed(&NSString::from_str(name(dark)));
    // Without one the app would follow the system again: it keeps the look it has.
    if look.is_some() {
        NSApplication::sharedApplication(mtm).setAppearance(look.as_deref());
    } else {
        log::warn!("macOS has no appearance named {}", name(dark));
    }
}

/// The name of AppKit's `NSAppearanceNameDarkAqua` or `NSAppearanceNameAqua`. Its constants
/// are statics of another library, which only `unsafe` code reads; a test asks macOS for both.
fn name(dark: bool) -> &'static str {
    if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    }
}

/// Makes the window show what is behind it, or opaque again. All three go together: a window
/// composites what is behind it only when it is not opaque and its background is clear, or the
/// frame paints grey under the layer. The layer's own opacity follows the surface's alpha mode.
pub(super) fn set_translucent(window: &NSWindow, translucent: bool) {
    window.setOpaque(!translucent);
    let color = if translucent {
        NSColor::clearColor()
    } else {
        NSColor::windowBackgroundColor()
    };
    window.setBackgroundColor(Some(&color));
    // The shadow follows the new alpha.
    window.invalidateShadow();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_has_both_appearances_by_these_names() {
        for dark in [true, false] {
            let name = NSString::from_str(name(dark));
            let look = NSAppearance::appearanceNamed(&name).expect("an appearance");
            assert_eq!(look.name(), name);
        }
    }
}
