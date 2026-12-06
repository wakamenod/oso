//! Opening a file page (ADR 0206, "A listed file in a page: `W`"): a page with no script, made
//! at `about:blank`, registered with its allowed address by its new id, and only then sent
//! there, so that no load of its happens before the handlers know it as a file page.
//!
//! Must not depend on: `crate`, the root, which only wires.

use std::ffi::c_void;
use std::ptr::NonNull;

use super::Cef;
use crate::handlers::{PageId, files};

impl Cef {
    /// Opens a file page at `address`, a view CEF puts in `parent` (an `NSView *` of oso's
    /// window, which must outlive the page's close) at its top left, `width` x `height`
    /// points. Its main frame loads only `address`, its fragment aside, and `about:blank`,
    /// where its history starts; it runs no script, fetches nothing else, opens no window and
    /// downloads nothing. `None` if CEF made no page, if network prediction could not be turned
    /// off for the profile, or if `address` is not `file:///` and a
    /// path of ASCII letters, digits, `-`, `.`, `_`, `~`, `/` and `%` escapes, within 4096
    /// bytes. The caller decides which file a page may show, and makes every browser of a
    /// file page this way, again after it was closed.
    pub fn open_file_page(
        &self,
        parent: NonNull<c_void>,
        width: u32,
        height: u32,
        address: &str,
    ) -> Option<PageId> {
        let off = (self.hooks.prediction_off).load(std::sync::atomic::Ordering::Acquire);
        if !off || !files::may_open(address) {
            return None;
        }
        let page = self.make_page(
            parent,
            (width, height),
            "about:blank",
            self.client,
            None,
            false,
        )?;
        self.hooks.files.register(page, address.to_owned());
        self.load(page, address);
        Some(page)
    }
}
