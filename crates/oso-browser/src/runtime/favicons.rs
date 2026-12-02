//! A page's icon fetched (ADR 0206, "The list of pages"): oso picks one of the addresses the
//! page named, and CEF fetches it as the page would and decodes it in the page's renderer; the
//! handlers read what it gives (`handlers::favicons`).
//!
//! Must not depend on: `crate`, the root, which only wires.

use super::Cef;
use crate::handlers::PageId;
use crate::handlers::favicons::ASKED_SIZE;
use crate::strings::CefText;

impl Cef {
    /// Asks CEF for `page`'s icon at `address`, one the page named, brought down to 32 points
    /// a side; `Event::Favicon` tells what came. Only the last asked of a page is told, and
    /// nothing if the page is not open.
    pub fn download_favicon(&self, page: PageId, address: &str) {
        {
            let mut pages = self.hooks.pages();
            let open: Vec<PageId> = pages.open.iter().map(|(open, _)| *open).collect();
            pages
                .favicons
                .retain(|(asked, _)| *asked != page && open.contains(asked));
            if !open.contains(&page) {
                return;
            }
            pages.favicons.push((page, address.to_owned()));
        }
        let text = CefText::new(address);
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
