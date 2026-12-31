//! Whose each page is (ADR 0253, "Whose a page and an area are"): a person's page belongs to
//! sides, each open space, spaces off and no space, not to windows. The side in front owns what
//! the person opens; a page's new window goes with its opener's side; a space's close takes it
//! from every page's owners, and a page left with none closes.
//!
//! Must not depend on: CEF or the threads; the pages' owners and the editor only.
//!
//! - An agent's page (B6a) is no side's: it is listed in the space of the session it belongs
//!   to, looked up when asked, so that it follows a session moved to another space (ADR 0151),
//!   and in no space's once that session is gone or archived. Its connection ends it.
//! - Spaces off's and no space's pages are never closed by a close: only a space closes.

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::editor::AreaPage;

use super::super::App;
use super::names::one_line;
use super::pages::Page;
use crate::sessions::spaces::{AreaSide, SpaceId};

impl App {
    /// The side in front, which owns what the person opens now.
    pub(super) fn front_side(&self) -> AreaSide {
        self.watch.spaces().area_side()
    }

    /// The owners of a new window of page `opener`'s (B4e-2): the side in front if it owns the
    /// opener, else the opener's first owner, else the side in front.
    pub(super) fn popup_owners(&self, opener: PageId) -> Vec<AreaSide> {
        let front = self.front_side();
        let engine = self.browser.engine.borrow();
        let owners = (engine.pages.iter())
            .find(|page| page.id == Some(opener) && !page.gone)
            .map_or(&[][..], |page| page.owners.as_slice());
        popup_owners_of(owners, front)
    }

    /// The side whose list shows agent page `page`: its session's space, while that session is
    /// hosted here and its space open; spaces off for one in no space.
    pub(super) fn agent_page_side(&self, page: &Page) -> Option<AreaSide> {
        let connection = page.agent?;
        let session = self.hosting.table().by_connection(connection)?;
        if session.space.is_none() {
            return Some(AreaSide::Plain);
        }
        let at = self.space_of_session(session)?;
        let space = self
            .watch
            .spaces()
            .get(at)
            .filter(|space| space.is_open())?;
        Some(AreaSide::Space(space.id().clone()))
    }

    /// Whether `side`'s list shows `page`: a person's page `side` owns, or an agent's of the
    /// side.
    pub(super) fn side_lists(&self, page: &Page, side: &AreaSide) -> bool {
        if page.agent.is_some() {
            return self.agent_page_side(page).as_ref() == Some(side);
        }
        page.owners.contains(side)
    }

    /// The places among `sides` of those whose lists show `page`, in order.
    pub(super) fn sides_listing<'a>(
        &self,
        page: &'a Page,
        sides: &'a [AreaSide],
    ) -> impl Iterator<Item = usize> + use<'a> {
        let own = self.agent_page_side(page);
        (sides.iter().enumerate())
            .filter(move |(_, side)| match page.agent {
                Some(_) => own.as_ref() == Some(*side),
                None => page.owners.contains(side),
            })
            .map(|(at, _)| at)
    }

    /// `side` owns page `buffer` too, as `RET` on another side's page in the list of every
    /// page does. Nothing for an agent's page.
    pub(super) fn own_page(&self, buffer: BufferId, side: AreaSide) {
        let mut engine = self.browser.engine.borrow_mut();
        if let Some(page) = (engine.pages.iter_mut())
            .find(|page| page.buffer == buffer && !page.gone && page.agent.is_none())
            && !page.owners.contains(&side)
        {
            page.owners.push(side);
        }
    }

    /// Last after each event, as a switch of spaces makes the editor forget them: tells the
    /// editor the person's pages, and which space has each, for `C-x b` in the browser area and a
    /// kill there (ADR 0234, amended 2026-12-28). None is copied while they are as told last.
    pub(in crate::app) fn tell_area_pages(&mut self) {
        let sides: Vec<(AreaSide, Option<String>)> = (self.sides_in_order().into_iter())
            .enumerate()
            .map(|(at, side)| {
                let name = (at > 0).then(|| one_line(&self.side_name(&side)));
                (side, name)
            })
            .collect();
        let told = {
            let engine = self.browser.engine.borrow();
            let now = || pages_by_side(&engine.pages, &sides);
            let same = now().eq((self.editor.area_pages().iter())
                .map(|page| (page.buffer, page.elsewhere.as_deref(), page.opened)));
            (!same).then(|| {
                now()
                    .map(|(buffer, elsewhere, opened)| AreaPage {
                        buffer,
                        elsewhere: elsewhere.map(str::to_owned),
                        opened,
                    })
                    .collect()
            })
        };
        if let Some(pages) = told {
            self.editor.set_area_pages(pages);
        }
    }

    /// The person killed page `killed`: the windows that showed it in the areas out of the
    /// frame show another page of their side's (ADR 0234, amended 2026-12-28).
    pub(super) fn refill_away_areas(&mut self, killed: BufferId) {
        let engine = self.browser.engine.borrow();
        self.watch
            .spaces_mut()
            .refill_areas(&self.editor, killed, |side| {
                pages_by_side(&engine.pages, &[(side.clone(), None)])
                    .map(|(buffer, _, opened)| AreaPage {
                        buffer,
                        elsewhere: None,
                        opened,
                    })
                    .collect()
            });
    }

    /// Takes page `buffer` from `side`'s list, as `k` there does: its windows in `side`'s area
    /// close, in the frame or out of it, and once no side owns it, it closes, as a kill of its
    /// buffer does. An agent's page closes.
    pub(super) fn disown_page(&mut self, buffer: BufferId, side: &AreaSide) {
        let left = {
            let mut engine = self.browser.engine.borrow_mut();
            let Some(page) = (engine.pages.iter_mut()).find(|page| page.buffer == buffer) else {
                return;
            };
            page.owners.retain(|owner| owner != side);
            page.agent.is_none() && !page.owners.is_empty()
        };
        if !left {
            self.editor.kill_buffer(buffer);
        } else if self.watch.spaces().is_area_side(side) {
            self.editor.close_page_windows(buffer);
        } else {
            let spaces = self.watch.spaces_mut();
            spaces.close_page_windows_away(&self.editor, side, buffer);
        }
    }

    /// Takes space `id` from every page's owners, as its close does (ADR 0253): each person's
    /// page it alone owned closes, as a kill of its buffer does, open, hidden or discarded.
    /// How many closed.
    pub(in crate::app) fn close_space_pages(&mut self, id: &SpaceId) -> usize {
        let alone = {
            let mut engine = self.browser.engine.borrow_mut();
            without_side(&mut engine.pages, &AreaSide::Space(id.clone()))
        };
        for buffer in &alone {
            self.editor.kill_buffer(*buffer);
        }
        // Its pages leave `browser/pages` at once (ADR 0253).
        self.save_pages_now();
        alone.len()
    }

    /// Owns each person's page that no side owns by the side in front, as a restart from an
    /// instance that kept no owners leaves them.
    pub(in crate::app) fn own_unowned_pages(&self) {
        let front = self.front_side();
        let mut engine = self.browser.engine.borrow_mut();
        for page in engine.pages.iter_mut() {
            // The calendar's page is no side's (ADR 0253).
            if page.agent.is_none()
                && page.file.is_none()
                && page.owners.is_empty()
                && !page.calendar
            {
                page.owners.push(front.clone());
            }
        }
    }
}

/// The person's pages of `pages` that one of `sides` has, each once, with the name beside the
/// first that has it, and whether it was opened since oso started: no agent's own page, nor the
/// calendar's, which no side has.
fn pages_by_side<'a>(
    pages: &'a [Page],
    sides: &'a [(AreaSide, Option<String>)],
) -> impl Iterator<Item = (BufferId, Option<&'a str>, bool)> {
    (pages.iter())
        .filter(|page| !page.gone && page.agent.is_none() && !page.calendar)
        .filter_map(|page| {
            let (_, name) = (sides.iter()).find(|(side, _)| page.owners.contains(side))?;
            Some((page.buffer, name.as_deref(), was_opened(page)))
        })
}

/// Whether `page` was opened since oso started, though closed since while hidden: one saved before
/// a quit is not, until it is shown (ADR 0253).
fn was_opened(page: &Page) -> bool {
    page.id.is_some() || page.discarded || page.ended.is_some()
}

/// The owners of a new window of a page that `owners` own, with `front` in front: `front` if
/// it owns the opener or none does, else the opener's first.
fn popup_owners_of(owners: &[AreaSide], front: AreaSide) -> Vec<AreaSide> {
    match owners.first() {
        Some(first) if !owners.contains(&front) => vec![first.clone()],
        _ => vec![front],
    }
}

/// Takes `side` from the owners of each of `pages`: the buffers of the person's pages it alone
/// owned, which close.
fn without_side(pages: &mut [Page], side: &AreaSide) -> Vec<BufferId> {
    let mut alone = Vec::new();
    for page in pages.iter_mut().filter(|page| !page.gone) {
        let before = page.owners.len();
        page.owners.retain(|owner| owner != side);
        if page.owners.len() < before && page.owners.is_empty() && page.agent.is_none() {
            alone.push(page.buffer);
        }
    }
    alone
}

#[cfg(test)]
#[path = "owners_tests.rs"]
mod tests;
