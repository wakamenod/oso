//! A browser area for each side (ADR 0253): each open space, spaces off, and no space (spaces
//! on with none in front), each with its own windows, pages, rows and whether it is hidden. The
//! frame holds the side in front's; the others wait here, and a space switch, `spaces-mode` and
//! a space's close swap them as the trees are swapped. A space adopted with none in front takes
//! the frame's area as it takes the frame's tree, with no swap: the side in front is now it.
//! One entered so ([`Spaces::enter`]) shows its own instead while the frame's is empty.
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! `BrowserArea` alone.
//!
//! - Each side's width is the host's, which keys it by [`AreaSide`] too.
//! - A side never in front has an empty area: a space entered for the first time shows none.
//! - A closed space's area is dropped: closing a space deletes its pages (ADR 0253, the
//!   author's), which the host closes.

use std::collections::HashMap;

use oso_core::buffer::BufferId;
use oso_core::editor::{AreaLayout, AreaPage, BrowserArea, Editor, Placed};

use super::{SpaceId, Spaces};

/// Whose a browser area, its width and its pages are (ADR 0253).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
///
/// Spaces off and no space sort first, so that where a list of sides is cut short, as the
/// width's file and the restart's are, a space's is what goes.
pub enum AreaSide {
    /// Spaces off (ADR 0194).
    Plain,
    /// Spaces on, with no space in front, as before the first.
    NoSpace,
    /// An open space.
    Space(SpaceId),
}

impl AreaSide {
    /// The side as the state and the width's file name it: the space's id, `plain` or `none`.
    pub fn key(&self) -> &str {
        match self {
            Self::Space(id) => id.as_str(),
            Self::Plain => "plain",
            Self::NoSpace => "none",
        }
    }

    /// The side `key` names, if it names one.
    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "plain" => Some(Self::Plain),
            "none" => Some(Self::NoSpace),
            _ => SpaceId::parse(key).map(Self::Space),
        }
    }
}

/// Whose windows are a hosted session's own: its space's, by its place among the spaces, or for a
/// session in no space those of spaces off (ADR 0194, ADR 0292).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Space(usize),
    Plain,
}

impl From<usize> for Own {
    fn from(at: usize) -> Self {
        Self::Space(at)
    }
}

/// The browser areas of the sides out of the frame.
#[derive(Debug, Default)]
pub(super) struct Areas {
    away: HashMap<AreaSide, BrowserArea>,
}

impl Spaces {
    /// The side in front: whose area, width and pages the frame shows.
    pub fn area_side(&self) -> AreaSide {
        if self.plain_in_front() {
            return AreaSide::Plain;
        }
        match self.current.and_then(|at| self.spaces.get(at)) {
            Some(space) => AreaSide::Space(space.stored.id.clone()),
            None => AreaSide::NoSpace,
        }
    }

    /// Whether `side` is the side in front, as [`Self::area_side`] would say, with no copy: the
    /// host asks after every event, for the sides' widths and their floating terminals
    /// (ADR 0297).
    pub fn is_area_side(&self, side: &AreaSide) -> bool {
        let current = || self.current.and_then(|at| self.spaces.get(at));
        match side {
            AreaSide::Plain => self.plain_in_front(),
            AreaSide::NoSpace => !self.plain_in_front() && current().is_none(),
            AreaSide::Space(id) => !self.is_off() && current().is_some_and(|s| s.stored.id == *id),
        }
    }

    /// Puts `to`'s area in the frame, and keeps the frame's as `from`'s. Nothing when both are
    /// empty, so that a switch between sides with no pages costs nothing.
    pub(super) fn swap_areas(&mut self, editor: &mut Editor, from: AreaSide, to: AreaSide) {
        if from == to {
            return;
        }
        let incoming = self.areas.away.remove(&to).unwrap_or_default();
        if incoming.layout().is_none() && editor.area_layout().is_none() {
            // The side left shows none: one kept for it from before is no longer its own.
            self.areas.away.remove(&from);
            return;
        }
        let outgoing = editor.swap_area(incoming);
        if outgoing.layout().is_some() {
            self.areas.away.insert(from, outgoing);
        } else {
            self.areas.away.remove(&from);
        }
    }

    /// `own`'s side while it is away: an open space with another side in front, spaces off among
    /// them, or the plain side with spaces on and its windows not in front, as a page its hosted session shows goes there (ADR 0253), and a file its `open`
    /// brings (ADR 0292). None when the page or file goes to the side in front.
    pub fn away_side(&self, own: impl Into<Own>) -> Option<AreaSide> {
        let Own::Space(at) = own.into() else {
            return (!self.plain_in_front()).then_some(AreaSide::Plain);
        };
        let space = self.spaces.get(at).filter(|space| space.is_open())?;
        let side = AreaSide::Space(space.stored.id.clone());
        (self.area_side() != side).then_some(side)
    }

    /// Shows page `buffer` in `side`'s area, out of the frame, as a page a hosted session shows
    /// goes to its space while another side is in front (ADR 0253): the frame stays as it is.
    /// Nothing for the side in front, whose area is the frame's.
    #[cfg_attr(
        not(any(
            test,
            all(feature = "browser", target_os = "macos", target_arch = "aarch64")
        )),
        expect(dead_code, reason = "only a build with the browser shows pages")
    )]
    pub fn place_page_away(
        &mut self,
        editor: &mut Editor,
        side: AreaSide,
        buffer: BufferId,
    ) -> Option<Placed> {
        if self.area_side() == side {
            return None;
        }
        let area = self.areas.away.entry(side).or_default();
        let placed = editor.place_page_away(area, buffer);
        if area.layout().is_none() {
            self.areas.away.retain(|_, area| area.layout().is_some());
        }
        placed
    }

    /// Gives the windows that showed page `killed`, which the person killed, in the areas out of
    /// the frame another of their side's pages, which `pages` gives (ADR 0234, amended
    /// 2026-12-28).
    #[cfg_attr(
        not(any(
            test,
            all(feature = "browser", target_os = "macos", target_arch = "aarch64")
        )),
        expect(dead_code, reason = "only a build with the browser shows pages")
    )]
    pub fn refill_areas(
        &mut self,
        editor: &Editor,
        killed: BufferId,
        pages: impl Fn(&AreaSide) -> Vec<AreaPage>,
    ) {
        for (side, area) in &mut self.areas.away {
            editor.refill_area(area, killed, &pages(side));
        }
    }

    /// Takes the windows that show page `buffer` out of `side`'s area, out of the frame, as a
    /// page taken from its list does (ADR 0253): the frame stays as it is.
    #[cfg_attr(
        not(any(
            test,
            all(feature = "browser", target_os = "macos", target_arch = "aarch64")
        )),
        expect(dead_code, reason = "only a build with the browser shows pages")
    )]
    pub fn close_page_windows_away(&mut self, editor: &Editor, side: &AreaSide, buffer: BufferId) {
        let Some(area) = self.areas.away.get_mut(side) else {
            return;
        };
        editor.close_page_windows_away(area, buffer);
        if area.layout().is_none() {
            self.areas.away.remove(side);
        }
    }

    /// Space `at`'s own area, kept out of the frame, as it is entered with none in front and
    /// takes the frame's tree: in the frame if the frame's is empty, else dropped and logged, as
    /// the frame's is the one it takes.
    pub(super) fn adopt_area(&mut self, editor: &mut Editor, at: usize) {
        let Some(id) = self.spaces.get(at).map(|space| space.stored.id.clone()) else {
            return;
        };
        let Some(own) = self.areas.away.remove(&AreaSide::Space(id)) else {
            return;
        };
        if editor.area_layout().is_none() {
            editor.swap_area(own);
        } else {
            log::info!("a space's own browser area gives way to the frame's, which it takes");
        }
    }

    /// The frame's area goes to no space, as a new space made with none in front leaves no
    /// space's tree: the new space starts with none.
    pub fn set_aside_area(&mut self, editor: &mut Editor) {
        if self.current.is_none() && !self.plain_in_front() {
            let side = AreaSide::NoSpace;
            let outgoing = editor.swap_area(BrowserArea::default());
            if outgoing.layout().is_some() {
                self.areas.away.insert(side, outgoing);
            }
        }
    }

    /// Drops space `id`'s area, out of the frame, as its close does.
    pub(super) fn drop_area(&mut self, id: &SpaceId) {
        self.areas.away.remove(&AreaSide::Space(id.clone()));
    }

    /// The areas of the sides out of the frame, as a restart hands them over.
    pub fn away_areas(&self) -> Vec<(AreaSide, AreaLayout)> {
        let mut away: Vec<(AreaSide, AreaLayout)> = (self.areas.away.iter())
            .filter_map(|(side, area)| Some((side.clone(), area.layout()?)))
            .collect();
        away.sort_by(|a, b| a.0.cmp(&b.0));
        away
    }

    /// Keeps `layout` as `side`'s area, out of the frame, as a restart hands it over: laid out
    /// in the frame's empty area and taken out again. A side in front here takes it too: a
    /// space adopted as the record was read gives way to the restart's front one
    /// ([`Self::adopt_instead`]), and its area is then its own. Nothing, logged, for a space
    /// recalled as closed, a side that has an area already, or while the frame's area has
    /// windows.
    pub fn keep_carried_area(&mut self, editor: &mut Editor, side: AreaSide, layout: &AreaLayout) {
        let closed = |id: &SpaceId| {
            self.recalled && !(self.spaces.iter()).any(|s| s.stored.id == *id && s.is_open())
        };
        if matches!(&side, AreaSide::Space(id) if closed(id))
            || self.areas.away.contains_key(&side)
            || editor.area_layout().is_some()
        {
            return log::info!("a browser area carried for a side is left out");
        }
        if editor.set_area_layout(layout).is_empty() {
            return;
        }
        let area = editor.swap_area(BrowserArea::default());
        if area.layout().is_some() {
            self.areas.away.insert(side, area);
        }
    }

    /// Forgets the areas of spaces that are not open, as recalled: a restart may hand over one
    /// whose space another instance closed meanwhile.
    pub(super) fn forget_closed_areas(&mut self) {
        let spaces = &self.spaces;
        let before = self.areas.away.len();
        self.areas.away.retain(|side, _| match side {
            AreaSide::Space(id) => spaces.iter().any(|s| s.stored.id == *id && s.is_open()),
            AreaSide::Plain | AreaSide::NoSpace => true,
        });
        let gone = before - self.areas.away.len();
        if gone > 0 {
            log::info!("{gone} browser areas of spaces closed meanwhile are left out");
        }
    }
}

#[cfg(test)]
#[path = "areas_tests.rs"]
mod tests;
