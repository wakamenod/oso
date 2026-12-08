//! A page a hosted session shows the person while its space is away (ADR 0253, "A page a
//! session shows"): it goes to that space's area, out of the frame, owned by that space alone,
//! and loads at once in a hidden view, so that it is there when the person goes back.
//!
//! Must not depend on: CEF's own types beyond opening a browser; how a frame is drawn.
//!
//! - **Whose:** only `browser_show`'s page, asked or unasked, of a session oso hosts whose
//!   space is open and not in front, with spaces on. Any other page goes to the side in front,
//!   as before.
//! - **The front stays:** no window, selection or area in the frame changes; the echo area
//!   says the host and the space, never the page's title.
//! - **Loading:** its browser opens in a hidden view the size of the area's window in front,
//!   else of the selected window, and stays open past `[browser] hidden_pages` until the page
//!   is first shown, at most [`MOST_UNSEEN`] such pages, the newest: past them, the oldest are
//!   discarded as any hidden page is, to load again when shown.
//! - **Which hidden pages close** past `[browser] hidden_pages` ([`hidden_past`]): those hidden
//!   longest, for every page.

use std::time::Instant;

use super::super::App;
use super::Echo;
use super::Phase;
use super::pages::Page;
use super::pixels::points;
use crate::channel::Connection;
use crate::sessions::spaces::AreaSide;

/// The most pages a session opened away kept open past `[browser] hidden_pages` until seen.
pub(super) const MOST_UNSEEN: usize = 8;

impl App {
    /// The side `connection`'s page goes to instead of the side in front, and that space's
    /// place among the spaces: its hosted session's space, while spaces are on and it is open
    /// and not in front.
    pub(super) fn session_space_away(&self, connection: Connection) -> Option<(AreaSide, usize)> {
        let session = self.hosting.table().by_connection(connection)?;
        let at = self.space_of_session(session)?;
        Some((self.watch.spaces().away_side(at)?, at))
    }

    /// Opens `address` in a new page buffer of `side`'s, the space at `at`, placed in its area
    /// away, unseen, if it is an `http:` or `https:` address of at most 2 KiB that a page may
    /// open; the echo area says its host and the space. Whether a page buffer opened.
    pub(super) fn open_page_in_space(
        &mut self,
        address: String,
        side: AreaSide,
        at: usize,
    ) -> bool {
        let mut echo = Echo::Shown;
        if !self.left_for_a_page(&address, echo) {
            return false;
        }
        let host = super::names::host_of(&address).unwrap_or_else(|| "a page".into());
        let buffer = self.open_page_buffer(address, false);
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = (engine.pages.iter_mut()).find(|page| page.buffer == buffer) {
                page.owners = vec![side.clone()];
                page.unseen = true;
            }
        }
        let placed = (self.watch.spaces_mut()).place_page_away(&mut self.editor, side, buffer);
        let note = match placed {
            Some(oso_core::editor::Placed::Reused { replaced, .. }) => {
                let engine = self.browser.engine.borrow();
                if (engine.pages.iter()).any(|page| page.buffer == replaced && page.withheld) {
                    echo = Echo::Withheld;
                }
                drop(engine);
                let name = (self.editor.buffer(replaced)).map_or("", |buffer| buffer.name());
                format!(" in place of {name}: no room for another page")
            }
            Some(oso_core::editor::Placed::New(_)) | None => String::new(),
        };
        let space = super::names::one_line(&self.space_label(at));
        self.echo_as(echo, format!("Opened {host} in space {space}{note}"));
        self.request_redraw();
        true
    }

    /// After the pages are placed: a page opened away and shown since is seen; one not shown
    /// yet gets its browser, in a hidden view, once CEF runs.
    pub(super) fn open_unseen_pages(&mut self) {
        let size = {
            let engine = self.browser.engine.borrow();
            let mut waiting = false;
            for page in &engine.pages {
                waiting |= page.unseen && page.id.is_none() && page.window().is_none();
            }
            waiting.then(|| self.unseen_size())
        };
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        for page in &mut engine.pages {
            if page.window().is_some() {
                page.unseen = false;
            }
        }
        let (Some(frame), Some(view)) = (size, &self.view) else {
            return;
        };
        let (Some(cef), true, Phase::Running) = (&engine.cef, engine.ready, &engine.phase) else {
            return;
        };
        let scale = view.window.scale_factor();
        let mut opened = false;
        for page in &mut engine.pages {
            if !page.unseen || page.id.is_some() || page.gone || page.closing {
                continue;
            }
            let child = view.window.add_child_view();
            let [x, y, width, height] = frame;
            child.set_frame(x, y, width, height);
            child.set_hidden(true);
            let size = (points(width, scale), points(height, scale));
            let Some(id) = super::file_page::make_browser(cef, page, child.view_ptr(), size) else {
                // Shown later, it opens as any page.
                page.unseen = false;
                continue;
            };
            child.set_frame(x, y, width, height);
            cef.set_hidden(id, true);
            log::debug!("the browser's page {id:?} opens unseen, in its space's area away");
            page.id = Some(id);
            page.view = Some(child);
            page.hidden_since = Some(Instant::now());
            opened = true;
        }
        if opened {
            engine.nudge();
        }
    }

    /// The size, in pixels, of a hidden view for a page opened away: the area's first window
    /// in front, else the selected window, else an agent's page's size.
    fn unseen_size(&self) -> [u32; 4] {
        let area = self.editor.area_windows().into_iter().next();
        (area.into_iter())
            .chain(std::iter::once(self.editor.window().id()))
            .filter_map(|window| self.page_frame(window))
            .find(|[_, _, width, height]| *width > 0 && *height > 0)
            .unwrap_or(super::agent::SIZE)
    }
}

/// What [`hidden_past`] reads of a page.
#[derive(Clone, Copy)]
pub(super) struct Hidden {
    /// Its browser is open, and neither closing nor its buffer killed.
    pub(super) open: bool,
    /// A window shows its buffer.
    pub(super) shown: bool,
    /// Since when it is shown in no window.
    pub(super) since: Option<Instant>,
}

/// The indexes of the pages to close so that no more than `most` stay open in no window: those
/// hidden longest. A page a window shows is never one, whatever its `since` says, so a page
/// that opens again when shown is not closed again.
pub(super) fn hidden_past(pages: impl Iterator<Item = Hidden>, most: usize) -> Vec<usize> {
    let mut hidden: Vec<(Instant, usize)> = (pages.enumerate())
        .filter(|(_, page)| page.open && !page.shown)
        .filter_map(|(at, page)| Some((page.since?, at)))
        .collect();
    hidden.sort_unstable();
    let past = hidden.len().saturating_sub(most);
    hidden[..past].iter().map(|(_, at)| *at).collect()
}

/// For each page, whether it stays open past `[browser] hidden_pages`: an unseen one with a
/// browser, of the newest [`MOST_UNSEEN`] of them, by when it was hidden.
pub(super) fn kept_unseen(pages: &[Page]) -> Vec<bool> {
    kept_of(pages.iter().map(|page| {
        let open = page.unseen && page.id.is_some() && !page.closing && !page.gone;
        open.then_some(page.hidden_since).flatten()
    }))
}

/// [`kept_unseen`] over each page's time hidden, if it is an unseen one with a browser.
fn kept_of(since: impl Iterator<Item = Option<Instant>>) -> Vec<bool> {
    let since: Vec<Option<Instant>> = since.collect();
    let mut unseen: Vec<(Instant, usize)> = (since.iter().enumerate())
        .filter_map(|(at, since)| Some(((*since)?, at)))
        .collect();
    // The newest first.
    unseen.sort_unstable_by(|a, b| b.cmp(a));
    let mut kept = vec![false; since.len()];
    for (_, at) in unseen.into_iter().take(MOST_UNSEEN) {
        kept[at] = true;
    }
    kept
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;
