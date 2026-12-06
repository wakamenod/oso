//! The open pages' icons (ADR 0206, "The list of pages"): when a person's page names the
//! addresses of its icon, oso asks CEF for the first, then the next while one fails, and keeps
//! the picture CEF read, in memory only, for the list of pages to draw.
//!
//! Must not depend on: how the list is drawn; the icon goes on the page.
//!
//! - An agent's page fetches no icon: what it loads is the agent's list's, not the person's.
//! - Only an `http:`, `https:` or `data:` address is fetched, as a page would.
//! - At most [`MOST_ICONS`] pages keep an icon, each at most 64 pixels a side: 2 MiB in all.

use std::sync::Arc;

use oso_browser::{Event, Favicon, PageId};
use oso_render::PaneImage;

use super::super::App;

/// The most pages that keep an icon.
const MOST_ICONS: usize = 128;
/// The pictures' ids of icons: a buffer's id with the top bit set, apart from its snapshot's.
const ICON_IDS: u64 = 1 << 63;

/// A page's icon.
#[derive(Default)]
pub(super) struct PageIcon {
    /// The picture, once one came.
    pub(super) image: Option<PaneImage>,
    /// How many came, for the picture's version.
    version: u64,
    /// The addresses still to try, the one asked for first.
    addresses: Vec<String>,
}

impl App {
    /// What CEF told of a page's icon.
    pub(super) fn favicon_told(&mut self, event: Event) {
        match event {
            Event::FaviconAddresses { page, addresses } => {
                self.page_favicon_addresses(page, addresses);
            }
            Event::Favicon { page, icon } => self.page_favicon(page, icon),
            _ => {}
        }
    }

    /// `page` named `addresses` for its icon: the first fetched, unless it is an agent's.
    fn page_favicon_addresses(&mut self, page: PageId, addresses: Vec<String>) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let Some(found) = (engine.pages.iter_mut()).find(|found| found.id == Some(page)) else {
            return;
        };
        if found.agent.is_some() {
            return;
        }
        found.icon.addresses = addresses.into_iter().filter(|at| fetched(at)).collect();
        match (found.icon.addresses.first(), &engine.cef) {
            (Some(first), Some(cef)) => cef.download_favicon(page, first),
            (None, _) => found.icon.image = None,
            (Some(_), None) => {}
        }
    }

    /// The icon `page` was last asked for came, or failed: then the next address is asked.
    fn page_favicon(&mut self, page: PageId, icon: Option<Favicon>) {
        self.take_favicon(page, icon);
        self.request_redraw();
    }

    /// Keeps `icon` on `page`, or asks for the next address.
    fn take_favicon(&self, page: PageId, icon: Option<Favicon>) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let kept = (engine.pages.iter())
            .filter(|kept| kept.icon.image.is_some() && kept.id != Some(page))
            .count();
        let Some(found) = (engine.pages.iter_mut()).find(|found| found.id == Some(page)) else {
            return;
        };
        if found.agent.is_some() {
            return;
        }
        if let Some(icon) = icon {
            found.icon.addresses.clear();
            if kept >= MOST_ICONS {
                return;
            }
            found.icon.version += 1;
            found.icon.image = Some(PaneImage {
                id: ICON_IDS | found.buffer.get(),
                version: found.icon.version,
                keep: false,
                width: icon.width,
                height: icon.height,
                pixels: Arc::from(icon.pixels),
            });
        } else {
            if !found.icon.addresses.is_empty() {
                found.icon.addresses.remove(0);
            }
            match (found.icon.addresses.first(), &engine.cef) {
                (Some(next), Some(cef)) => cef.download_favicon(page, next),
                (None, _) => found.icon.image = None,
                (Some(_), None) => {}
            }
        }
    }
}

/// Whether oso fetches an icon at `address`: over `http:` or `https:`, or a `data:` one.
fn fetched(address: &str) -> bool {
    let scheme = address.split_once(':').map_or("", |(scheme, _)| scheme);
    ["http", "https", "data"]
        .iter()
        .any(|fetched| scheme.eq_ignore_ascii_case(fetched))
}

#[cfg(test)]
mod tests {
    use super::fetched;

    #[test]
    fn only_web_and_data_addresses_are_fetched() {
        assert!(fetched("https://example.com/favicon.ico"));
        assert!(fetched("HTTP://127.0.0.1:8767/icon.png"));
        assert!(fetched("data:image/png;base64,AAAA"));
        assert!(!fetched("file:///etc/passwd"));
        assert!(!fetched("chrome://favicon/"));
        assert!(!fetched("javascript:alert(1)"));
        assert!(!fetched("favicon.ico"));
    }
}
