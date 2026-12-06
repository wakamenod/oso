//! A place's preview in the window behind a list's float, as consult's jump previews (ADR 0233):
//! `C-.`, `M-g i` and `M-s l` draw the window's buffer at the selected row's place as the
//! selection moves, with a hollow cursor there, the place's line in hl-line's face and
//! `M-s l`'s matches in isearch's. Only drawing reads it: the window keeps its cursors, mark and
//! view, so `C-g` has nothing to put back.
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - The view is the window's own while it shows the place, else the place's line halfway down,
//!   as Emacs recentres a point that left the window.
//! - A buffer that may hold secrets, or one not judged yet, is never drawn: the window draws its
//!   own, where it is.
//! - While a search's first rows are on their way, the last place stays, so that each key does
//!   not show the window's own place for a moment.

use super::{StandIn, wrap_as};
use crate::buffer::BufferId;
use crate::editor::aids::line_band;
use crate::editor::{Editor, MatchCells};
use crate::frame::CellRect;
use crate::minibuffer::PromptId;
use crate::selection::SelectionSet;
use crate::window::{self, Recenter, Screen, Scroll, Window, WindowId};

impl Editor {
    /// Whether the innermost prompt lists places it shows behind its float: `C-.`'s marks,
    /// `M-g i`'s definitions or `M-s l`'s lines.
    fn lists_places(&self) -> bool {
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        let listed = self.place_list.as_ref().map(|list| list.prompt);
        self.previews_behind()
            && ((innermost.is_some() && listed == innermost) || self.searches_lines())
    }

    /// Brings the stand-in in step with the selected row's place, and gives whether the
    /// innermost prompt lists places, which no buffer's row is.
    pub(super) fn fit_place(&mut self) -> bool {
        if !self.lists_places() {
            return false;
        }
        let Some(prompt) = self.prompt().map(crate::minibuffer::Prompt::id) else {
            return false;
        };
        let wanted = (self.selected_place())
            .or_else(|| self.selected_line_place())
            .filter(|(id, _)| self.safe_behind(*id));
        let Some((id, at)) = wanted else {
            let kept = self.search_pending() && self.place_stand_in().is_some();
            if !kept {
                self.behind.stand_in = None;
            }
            return true;
        };
        if self.place_stand_in() == Some((id, at)) {
            return true;
        }
        let index = self.tree_index();
        self.behind.stand_in = self.make_place_stand_in(prompt, index, (id, at));
        true
    }

    /// The buffer and the place the stand-in shows, while it shows a place and still stands.
    fn place_stand_in(&self) -> Option<(BufferId, usize)> {
        let at = self.standing()?.at?;
        let (window, _, _) = self.stand_in()?;
        Some((window.buffer(), at))
    }

    /// A stand-in for the window at `index` that shows `id` at `at`: from the window's own view
    /// while it shows the place, else with the place's line halfway down.
    fn make_place_stand_in(
        &self,
        prompt: PromptId,
        index: usize,
        (id, at): (BufferId, usize),
    ) -> Option<StandIn> {
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let mut window = Window::new(real.id(), id);
        let regions = self.regions_for(&window, under);
        window.set_size(regions.text.view_size());
        let shown = self.buffer(id)?;
        let display = shown.display();
        let revision = shown.revision();
        wrap_as(&mut window, shown);
        let scroll = if real.buffer() == id {
            real.scroll()
        } else {
            Scroll { start: 0, left: 0 }
        };
        let mut selections = SelectionSet::new(at);
        crate::editor::follow::clip_selections(&mut selections, &display, &[], false, None);
        window.restore_positions(selections, scroll, &display);
        let rows = window.size().rows;
        window.realize(&display, at, rows);
        window.realize_view(&display);
        let (row, top) = (window.cursor_row(&display), window.top_row(&display));
        if row < top || row >= top.saturating_add(rows) {
            let middle = window::recenter_top(row, window.size(), Recenter::Middle);
            window.set_top(middle, &display);
        }
        crate::editor::view::follow_in(&mut window, &display, None);
        while window.realize_view(&display) {
            crate::editor::view::follow_in(&mut window, &display, None);
        }
        Some(StandIn {
            prompt,
            window,
            revision,
            regions,
            under,
            excerpt: false,
            at: Some(at),
        })
    }

    /// While the tiled window `id` shows a list's place behind its float (ADR 0233): the
    /// window, the buffer and the place.
    pub fn place_behind(&self) -> Option<(WindowId, BufferId, usize)> {
        let (id, at) = self.place_stand_in()?;
        let (window, _, _) = self.stand_in()?;
        Some((window.id(), id, at))
    }

    /// What the tiled window `id` draws behind its text while it shows a list's place behind
    /// the float, as `screen` shows it ([`Editor::drawn_screen_of`]): into `band`, the place's
    /// line, every row of it in view, in hl-line's face; into `matches`, `M-s l`'s matches in
    /// view, the place's as the current one (ADR 0233). Both are left empty otherwise.
    pub fn place_cells(
        &self,
        id: WindowId,
        screen: &Screen,
        band: &mut Vec<CellRect>,
        matches: &mut MatchCells,
    ) {
        band.clear();
        let shown = self
            .place_behind()
            .filter(|(window, _, _)| *window == id)
            .and_then(|(_, buffer, at)| Some((self.stand_in()?, buffer, at)));
        let Some(((window, buffer, regions), id, at)) = shown else {
            matches.preview_key = None;
            matches.current.clear();
            matches.others.clear();
            return;
        };
        let line = window.cursor_point(&buffer.display()).row;
        band.extend(line_band(line, regions.text, screen));
        self.line_matches_behind((regions.text, screen), (id, at), matches);
    }
}

#[cfg(test)]
mod tests;
