//! The open pages' icons (ADR 0206, "The list of pages", as amended by ADR 0253, "Icons"):
//! when a person's page names the addresses of its icon, oso asks CEF for the first, then the
//! next while one fails, and keeps the picture CEF read on the page and as its host's
//! (`hosts`), for the lists to draw; on a plate where it would not read on their background
//! (`plate`), drawn again when the theme changes.
//!
//! Must not depend on: how the lists are drawn; the icon goes on the page and its host.
//!
//! - An agent's page fetches no icon: what it loads is the agent's list's, not the person's;
//!   so it adds none to its host either.
//! - Only an `http:`, `https:` or `data:` address is fetched, as a page would.
//! - At most [`MOST_ICONS`] pages keep an icon, each at most 64 pixels a side: 2 MiB in all.
//! - A list's row shows its page's own icon, else its host's, else its parent host's
//!   (`hosts::lookups`), else its host's letter.
//! - The hosts' icons go over a restart (`carry`) and, for the hosts a saved page or a
//!   bookmark names, into `browser/icons`, written by `browser/pages`' thread.

use std::sync::Arc;

use oso_browser::{Event, Favicon, PageId};
use oso_render::PaneImage;

use super::super::App;
use super::pages::Page;

mod carry;
pub(super) mod hosts;
mod plate;

use hosts::{Handed, Icon, Kept, host_key, lookups};
use plate::Backdrop;

/// The most pages that keep an icon.
const MOST_ICONS: usize = 128;
/// The pictures' ids of icons: a buffer's id with the top bit set, apart from its snapshot's.
const ICON_IDS: u64 = 1 << 63;

/// A page's icon.
#[derive(Default)]
pub(super) struct PageIcon {
    /// The icon and its picture, once one came.
    kept: Option<Kept>,
    /// The picture's last version, so that a new one is told apart.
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
            (None, _) => found.icon.forget(),
            (Some(_), None) => {}
        }
    }

    /// The icon `page` was last asked for came, or failed: then the next address is asked.
    fn page_favicon(&mut self, page: PageId, icon: Option<Favicon>) {
        self.take_favicon(page, icon);
        self.request_redraw();
    }

    /// Keeps `icon` on `page` and as its host's, or asks for the next address.
    fn take_favicon(&mut self, page: PageId, icon: Option<Favicon>) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let kept = (engine.pages.iter())
            .filter(|kept| kept.icon.kept.is_some() && kept.id != Some(page))
            .count();
        let Some(found) = (engine.pages.iter_mut()).find(|found| found.id == Some(page)) else {
            return;
        };
        if found.agent.is_some() {
            return;
        }
        if let Some(icon) = icon {
            found.icon.addresses.clear();
            let icon = Icon {
                width: icon.width,
                height: icon.height,
                pixels: Arc::from(icon.pixels),
            };
            let hosts = &mut self.browser.saved.icons;
            if let Some(host) = host_key(found.carried().0) {
                hosts.put(host, icon.clone());
            }
            if kept >= MOST_ICONS {
                return;
            }
            found.icon.forget();
            found.icon.version += 1;
            let (id, backdrop) = (ICON_IDS | found.buffer.get(), hosts.backdrop());
            let backdrop = backdrop.map(|(_, backdrop)| backdrop);
            found.icon.kept = Some(Kept::new(icon, id, found.icon.version, backdrop));
        } else {
            if !found.icon.addresses.is_empty() {
                found.icon.addresses.remove(0);
            }
            match (found.icon.addresses.first(), &engine.cef) {
                (Some(next), Some(cef)) => cef.download_favicon(page, next),
                (None, _) => found.icon.forget(),
                (Some(_), None) => {}
            }
        }
    }

    /// The picture `page`'s row shows: its own icon, else its host's or a parent host's.
    pub(super) fn row_icon(&self, page: &Page) -> Option<PaneImage> {
        if let Some(kept) = &page.icon.kept {
            return Some(kept.drawn().clone());
        }
        self.address_icon(page.carried().0)
    }

    /// The picture a row of `address` shows: its host's or a parent host's icon.
    pub(super) fn address_icon(&self, address: &str) -> Option<PaneImage> {
        let icons = &self.browser.saved.icons;
        icons.find(&host_key(address)?).cloned()
    }

    /// After each event: takes the icons `browser/icons` gave back, draws the icons again if
    /// the theme changed, and hands the file's thread what it keeps if that changed.
    pub(super) fn sync_icons(&mut self) {
        let read =
            (self.browser.saved.icons.read.as_ref()).map(std::sync::mpsc::Receiver::try_recv);
        match read {
            Some(Ok(read)) => {
                self.browser.saved.icons.read = None;
                for entry in read.into_iter().rev() {
                    self.browser.saved.icons.put_back(
                        entry.host,
                        given_back(entry.width, entry.height, entry.rgba),
                    );
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.browser.saved.icons.read = None;
            }
            _ => {}
        }
        self.follow_theme();
        self.hand_icons();
    }

    /// Draws each icon again for the theme drawn in, if it is not the one they were drawn for.
    fn follow_theme(&mut self) {
        // The theme `load-theme`'s prompt selects too (ADR 0291).
        let index = self.editor.drawn_theme();
        if (self.browser.saved.icons.backdrop()).is_some_and(|(drawn, _)| drawn == index) {
            return;
        }
        let Some(theme) = oso_render::theme::themes().get(index).copied() else {
            return;
        };
        let backdrop = Backdrop {
            background: theme.float_background(),
            dark: theme.kind() == oso_render::theme::Kind::Dark,
        };
        self.browser.saved.icons.set_backdrop(index, backdrop);
        for page in &mut self.browser.engine.borrow_mut().pages {
            if let Some(kept) = &mut page.icon.kept {
                kept.redraw(backdrop);
            }
        }
    }

    /// Hands the file's thread the hosts it keeps, those the saved pages and the bookmarks
    /// name, and their icons, once both files are read and if one of them or the icons
    /// changed since the last hand-over.
    fn hand_icons(&mut self) {
        if !self.browser.saved.writes() {
            return;
        }
        let Some(bookmarks) = self.browser.bookmarks.read_changes() else {
            return;
        };
        let icons = &self.browser.saved.icons;
        let key = (self.browser.saved.generation, bookmarks, icons.changes());
        if icons.handed == Some(key) {
            return;
        }
        let Some(pages) = self.saved_addresses() else {
            return;
        };
        let bookmarks = self.browser.bookmarks.addresses();
        let addresses = pages.iter().map(String::as_str).chain(bookmarks);
        let mut seen = std::collections::HashSet::new();
        let needed: Vec<String> = (addresses.filter_map(host_key))
            .flat_map(|key| lookups(&key).collect::<Vec<_>>())
            .filter(|host| seen.insert(host.clone()))
            .collect();
        let icons = self.browser.saved.icons.icons_of(&needed);
        self.browser.saved.icons.handed = Some(key);
        self.browser.saved.send_icons(Handed { needed, icons });
    }
}

impl PageIcon {
    /// Drops the icon, keeping its picture's last version.
    fn forget(&mut self) {
        if let Some(kept) = self.kept.take() {
            self.version = self.version.max(kept.drawn().version);
        }
    }
}

/// An icon a file or a restart gave back.
fn given_back(width: u32, height: u32, rgba: Vec<u8>) -> Icon {
    Icon {
        width,
        height,
        pixels: Arc::from(rgba),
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
