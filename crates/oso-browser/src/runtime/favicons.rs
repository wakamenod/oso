//! A page's icon fetched (ADR 0206, "The list of pages"): oso picks one of the addresses the
//! page named, and CEF fetches it as the page would and decodes it in the page's renderer; the
//! handlers read what it gives (`handlers::favicons`).
//!
//! Must not depend on: `crate`, the root, which only wires.

use std::time::Instant;

use super::Cef;
use crate::handlers::favicons::{ASKED_SIZE, marked};
use crate::handlers::{Event, PageId};
use crate::strings::CefText;

impl Cef {
    /// Asks CEF for `page`'s icon at `address`, one the page named, brought down to 32 points
    /// a side; `Event::Favicon` tells what came. Only the last asked of a page is told, and
    /// nothing if the page is not open. It is read from the HTTP cache only, after Chromium's
    /// own request for it (`handlers::favicons`): an icon the cache does not keep is told as
    /// none.
    pub fn download_favicon(&self, page: PageId, address: &str) {
        {
            let mut pages = self.hooks.pages();
            if !pages.open.iter().any(|(open, _)| *open == page) {
                return;
            }
            pages.favicons.ask(page, address);
        }
        self.ask_icon(page, address);
    }

    /// The downloads that waited for Chromium's own requests: asked of the cache again, or,
    /// when the wait ran out, told as none. Called after each of CEF's calls.
    pub(super) fn icons_due(&self) {
        let (again, out) = {
            let mut pages = self.hooks.pages();
            if pages.favicons.idle() {
                return;
            }
            pages.favicons.due(Instant::now())
        };
        for (page, address) in again {
            self.ask_icon(page, &address);
        }
        for page in out {
            (self.hooks.events)(Event::Favicon { page, icon: None });
        }
    }

    /// Asks CEF to download `page`'s icon at `address`, marked as oso's.
    fn ask_icon(&self, page: PageId, address: &str) {
        let text = CefText::new(&marked(address));
        self.with_host(page, |host| {
            // SAFETY: a valid host, on the main thread.
            if let Some(download_image) = unsafe { (*host).download_image } {
                // SAFETY: as above; CEF copies the address, which lives over the call, and the
                // callback lives for good.
                unsafe { download_image(host, &text.as_cef(), 1, ASKED_SIZE, 0, self.favicon) };
            }
        });
    }
}
