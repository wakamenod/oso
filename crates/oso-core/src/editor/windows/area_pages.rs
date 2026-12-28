//! The person's web pages as the host tells them (ADR 0234, amended 2026-12-28): which the side
//! in front has, for `C-x b` in the browser area to list, and which page an area's window shows
//! once the person killed the one it showed.
//!
//! Must not depend on: `command`, `keymap`, the host's window or the browser; whose a page is
//! and whether it was opened are the host's to say.
//!
//! - A window whose page the person killed shows the page it showed before, the latest that its
//!   side still has and no other window of its area shows; else its side's page used last,
//!   opened since oso started, that none of them shows; else it closes, as for any other kill.
//! - No two windows come to show one page so. The selected window chooses first, then the
//!   area's others in their order.

use super::BrowserArea;
use crate::buffer::{Buffer, BufferId};
use crate::editor::{BrowserRequest, Editor};
use crate::window::{Window, WindowId};

/// A page of the person's, as the host tells the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaPage {
    /// Its buffer.
    pub buffer: BufferId,
    /// The name of the space that has it, or of spaces off or no space, on one line; none when
    /// the side in front has it.
    pub elsewhere: Option<String>,
    /// It was opened since oso started: a page saved before a quit loads only when the person
    /// picks it (ADR 0253), so no kill brings it up.
    pub opened: bool,
}

/// A window of an area as a killed page's leaves it: its page, and those it showed before, the
/// latest first.
struct Showing {
    window: WindowId,
    page: BufferId,
    before: Vec<BufferId>,
}

impl Showing {
    fn of(window: &Window) -> Self {
        Self {
            window: window.id(),
            page: window.buffer(),
            before: window.places().map(|(id, _)| id).collect(),
        }
    }
}

impl Editor {
    /// Tells the editor the person's pages, each once: no agent's own, nor the calendar's.
    /// A switch of sides forgets them, as it changes whose they are, until they are told again.
    pub fn set_area_pages(&mut self, pages: Vec<AreaPage>) {
        self.area.pages = pages;
    }

    /// The person's pages, as [`Editor::set_area_pages`] told them last.
    pub fn area_pages(&self) -> &[AreaPage] {
        &self.area.pages
    }

    /// Gives each window of the frame's area that shows page `going`, which the person kills,
    /// the page it shows next, and asks the host to do so in the other sides' areas
    /// ([`Editor::refill_area`]). A window with none is left, for the kill to close.
    pub(in crate::editor) fn refill_for_kill(&mut self, going: BufferId) {
        if !self.buffer(going).is_some_and(Buffer::is_page) {
            return;
        }
        self.request_browser(BrowserRequest::PageKilled(going));
        let Some(stack) = &self.area.stack else {
            return;
        };
        let hidden = stack.hidden;
        let mut showing: Vec<Showing> = (stack.splits.iter())
            .filter_map(|id| {
                if hidden {
                    stack.kept.iter().find(|window| window.id() == id)
                } else {
                    self.window_by_id(id)
                }
            })
            .map(Showing::of)
            .collect();
        let selected = self.tiled_id();
        showing.sort_by_key(|showing| showing.window != selected);
        let chosen = self.pages_after(going, &showing, &self.area.pages);
        if hidden {
            if let Some(stack) = &mut self.area.stack {
                show_kept(&mut stack.kept, &chosen);
            }
            return;
        }
        if chosen.is_empty() {
            return;
        }
        self.window_moves_on();
        for (window, page) in chosen {
            if let Some(index) = self.window_index(window) {
                self.window_shows_unrecorded(index, page);
            }
        }
    }

    /// Gives each window of `area`, a side's out of the frame, that shows page `killed`, which
    /// the person killed, the page it shows next, of `pages`, that side's. A window with none is
    /// left, to go when the area comes back in ([`Editor::swap_area`]).
    pub fn refill_area(&self, area: &mut BrowserArea, killed: BufferId, pages: &[AreaPage]) {
        let Some(stack) = &mut area.stack else {
            return;
        };
        let showing: Vec<Showing> = (stack.splits.iter())
            .filter_map(|id| stack.kept.iter().find(|window| window.id() == id))
            .map(Showing::of)
            .collect();
        let chosen = self.pages_after(killed, &showing, pages);
        show_kept(&mut stack.kept, &chosen);
        for window in &mut stack.kept {
            window.places_mut().forget(killed);
            window.jumps_mut().forget(killed);
        }
    }

    /// The page each window of `area` that shows `going` shows next, of those of `pages` that
    /// their side has: the windows choose in the order given.
    fn pages_after(
        &self,
        going: BufferId,
        area: &[Showing],
        pages: &[AreaPage],
    ) -> Vec<(WindowId, BufferId)> {
        if !area.iter().any(|showing| showing.page == going) {
            return Vec::new();
        }
        let has = |id: BufferId, opened: bool| {
            id != going
                && self.buffer(id).is_some_and(Buffer::is_page)
                && (pages.iter()).any(|page| {
                    page.buffer == id && page.elsewhere.is_none() && (page.opened || !opened)
                })
        };
        let recent = self.buffers_by_recency();
        let mut shown: Vec<BufferId> = area.iter().map(|showing| showing.page).collect();
        let mut chosen = Vec::new();
        for showing in area.iter().filter(|showing| showing.page == going) {
            let next = (showing.before.iter().copied())
                .find(|id| !shown.contains(id) && has(*id, false))
                .or_else(|| {
                    (recent.iter().copied()).find(|id| !shown.contains(id) && has(*id, true))
                });
            if let Some(next) = next {
                shown.push(next);
                chosen.push((showing.window, next));
            }
        }
        chosen
    }
}

/// Shows in each of `chosen`'s windows, among `kept`, windows out of the frame, its page.
fn show_kept(kept: &mut [Window], chosen: &[(WindowId, BufferId)]) {
    for (id, page) in chosen {
        if let Some(window) = kept.iter_mut().find(|window| window.id() == *id) {
            // Its place there goes: a page's buffer is a few lines, shown from their start.
            let _ = window.show(*page);
        }
    }
}

#[cfg(test)]
#[path = "area_pages_tests.rs"]
mod tests;
