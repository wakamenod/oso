//! A file page (ADR 0206, "A listed file in a page: `W`"): the page buffer for a file dired's
//! `W` checked, shown where a new page goes, withheld as a page from a secret is.
//!
//! Must not depend on: dired or the file system; `W` checked the file and wrote its address.
//!
//! - Its buffer is named `*web*`, never after the file, and withheld from agents, as every page
//!   buffer is; it is never in the history, and what the echo area says of it is withheld.
//! - Its `file` mark holds the allowed address: `pages` makes each of its browsers with
//!   `Cef::open_file_page`, and a restart carries it not (`carried`).

use std::ffi::c_void;
use std::ptr::NonNull;

use oso_browser::{Cef, PageId};

use super::super::App;
use super::Echo;
use super::pages::Page;

/// Makes `page`'s browser in `parent`, `size` points wide and high: a file page's its own way,
/// each time, the first and after a discard; any other at its address.
pub(super) fn make_browser(
    cef: &Cef,
    page: &Page,
    parent: NonNull<c_void>,
    (width, height): (u32, u32),
) -> Option<PageId> {
    match &page.file {
        Some(file) => cef.open_file_page(parent, width, height, file),
        None => cef.open(parent, width, height, page.address()),
    }
}

impl App {
    /// Opens `address`, a `file:` address `W` wrote for a file it checked, in a new file page
    /// shown where a new page goes, the selection staying.
    pub(in crate::app) fn open_file_page(&mut self, address: String) {
        let Some(window) = self.window_for_new_page() else {
            return;
        };
        let buffer = self.open_page_buffer(address.clone(), true);
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = (engine.pages.iter_mut()).find(|page| page.buffer == buffer) {
                page.file = Some(address);
            }
        }
        self.editor.show_in(window, buffer);
        self.echo_as(
            Echo::Withheld,
            "Opening the file in a page with no script".into(),
        );
        self.request_redraw();
    }
}
