//! The window with no title bar to see (ADR 0196): a titled window, so that it keeps its
//! rounded corners, its shadow and its edges to resize by, whose content fills it to the top
//! edge, with no title shown and no buttons. The strip the title bar had does not move the
//! window; Command-drag does (`pointer::moves_window`).
//!
//! Must not depend on: the delegates, the view or the run loop's hooks; it makes the window
//! and nothing else.

use objc2::rc::Retained;
use objc2::{MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSResponder, NSView, NSWindow, NSWindowButton, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSRect};

/// A titled window, as AppKit draws the frame only for one, with its content under the title
/// bar. Closable and Miniaturizable stay, as emacs-plus's `undecorated-round` keeps them, so
/// that the system's own window commands keep working.
const STYLE: NSWindowStyleMask = NSWindowStyleMask(
    NSWindowStyleMask::Titled.0
        | NSWindowStyleMask::Closable.0
        | NSWindowStyleMask::Miniaturizable.0
        | NSWindowStyleMask::Resizable.0
        | NSWindowStyleMask::FullSizeContentView.0,
);

/// The buttons the title bar would show: close, minimize and zoom.
const BUTTONS: [NSWindowButton; 3] = [
    NSWindowButton::CloseButton,
    NSWindowButton::MiniaturizeButton,
    NSWindowButton::ZoomButton,
];

define_class!(
    // SAFETY:
    // - NSWindow can be subclassed; it is used on the main thread only.
    // - `OsoWindow` has no ivars and does not implement `Drop`.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OsoWindow"]
    pub(super) struct OsoWindow;

    // SAFETY: the method overrides NSWindow's property with the type AppKit declares for it.
    impl OsoWindow {
        /// The whole window, title bar's strip included. AppKit gives the window server the
        /// part of the window outside this as the region that moves the window, which would
        /// take the drags of the top rows' text; Ghostty does the same.
        #[unsafe(method(contentLayoutRect))]
        fn content_layout_rect(&self) -> NSRect {
            // SAFETY: NSWindow's own `contentLayoutRect`, which takes nothing and returns an
            // NSRect.
            let mut rect: NSRect = unsafe { msg_send![super(self), contentLayoutRect] };
            let height = self.frame().size.height;
            rect.origin.y = 0.0;
            rect.size.height = height;
            rect
        }
    }
);

/// Makes the window, with its content `frame` in points, its title bar out of sight and its
/// title `title`, which Mission Control and the accessibility tree still read.
pub(super) fn new_window(
    mtm: MainThreadMarker,
    frame: NSRect,
    title: &objc2_foundation::NSString,
) -> Retained<NSWindow> {
    let this = OsoWindow::alloc(mtm).set_ivars(());
    // SAFETY: NSWindow's designated initializer, with the types it declares. The window is
    // not released when closed (below), as one made outside a window controller must not be.
    let window: Retained<OsoWindow> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: frame,
            styleMask: STYLE,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    let window = Retained::into_super(window);
    // SAFETY: the state keeps the window for the rest of the process.
    unsafe { window.setReleasedWhenClosed(false) };
    // The title first: from macOS 15 on, setting it shows the title again (Ghostty's note).
    window.setTitle(title);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    for button in BUTTONS {
        // SAFETY: `standardWindowButton:` takes an NSWindowButton and returns the window's
        // own button, an NSButton and so an NSView, or nil.
        let view: Option<Retained<NSView>> =
            unsafe { msg_send![&window, standardWindowButton: button] };
        if let Some(view) = view {
            view.setHidden(true);
        }
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the window keeps, and what it gives the title bar's strip to.
    #[test]
    fn the_window_is_titled_and_its_content_fills_it() {
        for kept in [
            NSWindowStyleMask::Titled,
            NSWindowStyleMask::Closable,
            NSWindowStyleMask::Miniaturizable,
            NSWindowStyleMask::Resizable,
            NSWindowStyleMask::FullSizeContentView,
        ] {
            assert!(STYLE.contains(kept), "{kept:?}");
        }
    }
}
