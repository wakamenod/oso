//! A page's Edit menu items (ADR 0206, "Copy and paste on a page"): copy, cut, paste, select
//! all, undo and redo, done in the frame of the page that has its focus, as a browser's Edit
//! menu does them. oso has no Edit menu, which Chromium on macOS runs them through.
//!
//! Must not depend on: `crate`, the root, which only wires.
//!
//! - Each is the browser's command, not a script's, so it runs whatever a page's scripts may
//!   do with the clipboard (B4d); Chromium writes and reads the system's clipboard itself. As
//!   in a browser, copy and cut do nothing in a password field.

use std::ptr;

use super::Cef;
use crate::capi::cef_frame_t;
use crate::handlers::{PageId, give_back};

/// An item of a browser's Edit menu, done in a page by [`Cef::edit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

impl Cef {
    /// Does `edit` in `page`, in the frame that has its focus, or in its main frame if none
    /// has. Nothing happens if the page is not open.
    pub fn edit(&self, page: PageId, edit: Edit) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            let focused = unsafe { (*browser).get_focused_frame };
            // SAFETY: as above.
            let main = unsafe { (*browser).get_main_frame };
            // SAFETY: as above; CEF gives a frame with a reference, given back below.
            let frame = focused.map_or(ptr::null_mut(), |get| unsafe { get(browser) });
            let frame = if frame.is_null() {
                // SAFETY: as above.
                main.map_or(ptr::null_mut(), |get| unsafe { get(browser) })
            } else {
                frame
            };
            if frame.is_null() {
                return;
            }
            // SAFETY: a frame CEF gave, on the main thread.
            let act = unsafe { item(frame, edit) };
            if let Some(act) = act {
                // SAFETY: as above.
                unsafe { act(frame) };
            }
            // SAFETY: the frame's reference, used no more.
            unsafe { give_back(frame) };
        });
    }
}

/// The function of `frame` that does `edit`.
///
/// # Safety
///
/// `frame` is a live frame, on the main thread.
unsafe fn item(
    frame: *mut cef_frame_t,
    edit: Edit,
) -> Option<unsafe extern "C" fn(*mut cef_frame_t)> {
    // SAFETY: the caller's promise: a live frame, whose functions are read only.
    let frame = unsafe { &*frame };
    match edit {
        Edit::Copy => frame.copy,
        Edit::Cut => frame.cut,
        Edit::Paste => frame.paste,
        Edit::SelectAll => frame.select_all,
        Edit::Undo => frame.undo,
        Edit::Redo => frame.redo,
    }
}
