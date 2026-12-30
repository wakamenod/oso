//! The browser area (ADR 0234): windows stacked at the frame's right, outside the tree of tiled
//! windows, as Emacs's side windows are, that show web pages only.
//!
//! Must not depend on: `command`, `keymap`, the host's window or the browser. The frame's
//! module lays it out; this keeps which windows it has, its share of the frame's columns, and
//! what the tree's commands do while one of its windows is selected.
//!
//! - **Its windows** are tiled windows, in [`Editor::windows`], but not in the tree, so
//!   [`Editor::tiling`], a space's tree and `C-x +` in the tree never see them. `C-x o`, a
//!   click and `windmove` reach them. They show page buffers only: showing another buffer
//!   from one shows it in the tree's window selected last, and selects that window.
//! - **The person splits them** as the tree's (2026-12-07): `C-x 2` and `C-x 3` split an
//!   area window inside the area ([`Editor::split_area_window`]), and `C-x 1` there makes it
//!   the area's only window ([`Editor::delete_other_area_windows`]), the tree left alone.
//! - **A new page** ([`Editor::place_page`]) goes in a new window below the others, across the
//!   area's width, its top rows shared evenly; with no room for one more, in the window used
//!   least recently. The selection stays.
//! - **Hidden**, its windows are kept out of the frame, as they were, until it shows again.
//!   `C-x 0` on its last window hides it, keeping that window.
//! - **Its width** is a share of the frame's columns ([`AreaShare`]), which the host remembers.
//! - **Each side** (each space, spaces off and no space; ADR 0253) keeps its own, and a restart
//!   carries them all (`modes`).

use super::super::Editor;
use super::CannotResize;
use crate::buffer::{Buffer, BufferId};
use crate::frame::{AREA_LEAST, AreaColumns, Splits, TooSmall, Way, WindowRegions};
use crate::window::{Window, WindowId};

/// The browser area's share of the frame's columns, in ten-thousandths (ADR 0234).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AreaShare(u16);

impl AreaShare {
    /// 2/5 of the frame, as the area starts.
    pub const DEFAULT: Self = Self(4_000);
    /// The most it may be, in ten-thousandths: 9/10 of the frame.
    pub const MOST: u16 = 9_000;

    /// A share of `ten_thousandths` of the frame's columns, from 1 to [`AreaShare::MOST`].
    pub fn new(ten_thousandths: u16) -> Option<Self> {
        (1..=Self::MOST)
            .contains(&ten_thousandths)
            .then_some(Self(ten_thousandths))
    }

    /// The share in ten-thousandths of the frame's columns.
    pub fn get(self) -> u16 {
        self.0
    }

    /// The share `columns` of a frame `frame` columns wide are, rounded, within
    /// [`AreaShare::new`]'s bounds.
    fn of(columns: usize, frame: usize) -> Self {
        let share = (columns * 10_000 + frame / 2) / frame.max(1);
        Self(
            u16::try_from(share)
                .unwrap_or(u16::MAX)
                .clamp(1, Self::MOST),
        )
    }
}

/// Where [`Editor::place_page`] put a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    /// In a new window, below the area's others or alone in it.
    New(WindowId),
    /// In the area's window used least recently, as there was no room for one more, in place
    /// of `replaced`.
    Reused {
        window: WindowId,
        replaced: BufferId,
    },
}

impl Placed {
    /// The window the page is in.
    pub fn window(self) -> WindowId {
        match self {
            Self::New(window) | Self::Reused { window, .. } => window,
        }
    }
}

/// The browser area's windows, shown or not.
struct Stack {
    splits: Splits,
    /// Its windows while it is hidden, out of the frame; none while it shows.
    kept: Vec<Window>,
    /// When each window was last selected or given a page, by [`Area::clock`].
    uses: Vec<(WindowId, u64)>,
    hidden: bool,
}

/// What the editor keeps of the browser area at the frame's right (ADR 0234).
pub(in crate::editor) struct Area {
    stack: Option<Stack>,
    share: AreaShare,
    /// Counts uses, for the window used least recently.
    clock: u64,
    /// The person's pages, as the host told them last (`area_pages`).
    pages: Vec<AreaPage>,
}

impl Default for Area {
    fn default() -> Self {
        Self {
            stack: None,
            share: AreaShare::DEFAULT,
            clock: 0,
            pages: Vec::new(),
        }
    }
}

impl Stack {
    /// The window used least recently, as Emacs's `get-lru-window` picks it.
    fn least_used(&self) -> Option<WindowId> {
        let used = |id: WindowId| {
            (self.uses.iter())
                .find_map(|(other, at)| (*other == id).then_some(*at))
                .unwrap_or(0)
        };
        self.splits.iter().min_by_key(|id| used(*id))
    }

    /// The window used most recently, but for `but`: selected or given a page last.
    fn most_used(&self, but: WindowId) -> Option<WindowId> {
        let used = |id: WindowId| {
            (self.uses.iter())
                .find_map(|(other, at)| (*other == id).then_some(*at))
                .unwrap_or(0)
        };
        (self.splits.iter())
            .filter(|id| *id != but)
            .max_by_key(|id| used(*id))
    }
}

impl Area {
    /// The stack while it shows.
    fn shown(&self) -> Option<&Stack> {
        self.stack.as_ref().filter(|stack| !stack.hidden)
    }

    /// What the frame lays out at its right, while the area shows.
    pub(in crate::editor) fn columns(&self) -> Option<AreaColumns<'_>> {
        self.shown().map(|stack| AreaColumns {
            splits: &stack.splits,
            share: self.share.get(),
        })
    }

    /// Counts a gutter of `columns` in the smallest a split of its windows leaves, as the
    /// tree's [`Splits::set_gutter`].
    pub(in crate::editor) fn set_gutter(&mut self, columns: usize) {
        if let Some(stack) = &mut self.stack {
            stack.splits.set_gutter(columns);
        }
    }

    /// A use now of `window`.
    fn bump(&mut self, window: WindowId) {
        self.clock += 1;
        let now = self.clock;
        if let Some(stack) = &mut self.stack {
            match stack.uses.iter_mut().find(|(id, _)| *id == window) {
                Some(use_) => use_.1 = now,
                None => stack.uses.push((window, now)),
            }
        }
    }
}

impl Editor {
    /// The browser area's share of the frame's columns.
    pub fn area_share(&self) -> AreaShare {
        self.area.share
    }

    /// Sets the browser area's share of the frame's columns, as the host remembered it, and
    /// lays the frame out again.
    pub fn set_area_share(&mut self, share: AreaShare) {
        if self.area.share != share {
            self.area.share = share;
            self.lay_out(self.frame.size());
        }
    }

    /// Whether the browser area shows.
    pub fn area_shown(&self) -> bool {
        self.area.shown().is_some()
    }

    /// Whether `id` is one of the browser area's windows, while it shows.
    pub fn in_area(&self, id: WindowId) -> bool {
        self.area
            .shown()
            .is_some_and(|stack| stack.splits.contains(id))
    }

    /// Whether the selected tiled window, or the one beneath the prompts, is the area's.
    pub fn area_selected(&self) -> bool {
        self.in_area(self.tiled_id())
    }

    /// The browser area's windows while it shows, top to bottom.
    pub fn area_windows(&self) -> Vec<WindowId> {
        (self.area.shown()).map_or_else(Vec::new, |stack| stack.splits.iter().collect())
    }

    /// Whether the browser area shows and the frame has room for it.
    pub fn area_has_cells(&self) -> bool {
        (self.area_windows().into_iter())
            .any(|id| (self.frame.regions(id)).is_some_and(WindowRegions::has_cells))
    }

    /// Shows the page buffer `buffer` in the browser area, showing the area first if it is
    /// hidden: in a new window below its others, the rows shared evenly, or, with no room for
    /// one more, in the window used least recently. The selection stays. Nothing for a buffer
    /// that is not a page's or does not exist. Ends isearch.
    pub fn place_page(&mut self, buffer: BufferId) -> Option<Placed> {
        if !self.buffer(buffer).is_some_and(Buffer::is_page) {
            return None;
        }
        self.isearch_exit();
        self.set_area_shown(true);
        let rows = self.frame.echo.row;
        let full = (self.area.stack.as_ref())
            .filter(|stack| !stack.splits.fits_below(rows))
            .and_then(Stack::least_used);
        let placed = if let Some(window) = full {
            let index = self.window_index(window)?;
            let replaced = self.windows[index].buffer();
            self.window_moves_on();
            self.window_shows(index, buffer);
            Placed::Reused { window, replaced }
        } else {
            let window = self.new_window(buffer);
            let id = window.id();
            match &mut self.area.stack {
                Some(stack) => stack.splits.push_below(id),
                None => {
                    self.area.stack = Some(Stack {
                        splits: Splits::new(id),
                        kept: Vec::new(),
                        uses: Vec::new(),
                        hidden: false,
                    });
                }
            }
            self.insert_outside_tree(window);
            Placed::New(id)
        };
        self.area.bump(placed.window());
        self.lay_out(self.frame.size());
        Some(placed)
    }

    /// Splits the selected window of the browser area in two inside the area, as `C-x 2` with
    /// [`Way::Down`] and `C-x 3` with [`Way::Across`] do there (ADR 0234, 2026-12-07): the
    /// new window below or at the right shows the same page, and is selected with `select`.
    /// The tree is left alone. Returns the new window's name. Ends isearch.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when either half would be smaller than a window may be, or no window of
    /// the area is selected. Nothing changes.
    pub fn split_area_window(&mut self, way: Way, select: bool) -> Result<WindowId, TooSmall> {
        if !self.area_selected() {
            return Err(TooSmall);
        }
        let at = self.tiled_index();
        let id = WindowId::new(self.next_window);
        self.set_split_gutter();
        let stack = self.area.stack.as_mut().ok_or(TooSmall)?;
        let mut splits = stack.splits.clone();
        splits.split(self.windows[at].id(), way, id, &self.frame)?;
        stack.splits = splits;
        self.isearch_exit();
        self.next_window += 1;
        self.add_split_off(at, id);
        self.area.bump(id);
        self.lay_out(self.frame.size());
        if select {
            self.select_window(id);
        }
        Ok(id)
    }

    /// Makes the selected window of the browser area its only window, as `C-x 1` does there
    /// (ADR 0234, 2026-12-07): the area's others go, and it takes the area's cells. The tree
    /// is left alone. Returns whether any went. Ends isearch.
    pub fn delete_other_area_windows(&mut self) -> bool {
        if !self.area_selected() {
            return false;
        }
        let keep = self.tiled_id();
        let others: Vec<WindowId> = (self.area_windows().into_iter())
            .filter(|id| *id != keep)
            .collect();
        let Some(stack) = &mut self.area.stack else {
            return false;
        };
        if others.is_empty() {
            return false;
        }
        stack.splits = stack.splits.only(keep);
        stack.uses.retain(|(id, _)| *id == keep);
        self.isearch_exit();
        for id in others {
            self.drop_window(id);
        }
        self.lay_out(self.frame.size());
        true
    }

    /// Shows or hides the browser area, as `window-toggle-side-windows` does: hidden, it keeps
    /// its windows as they were, and shows them again so. An area with no window stays
    /// hidden. Hiding it while one of its windows is selected selects the tree's window
    /// selected last. Returns whether it changed. Ends isearch.
    pub fn set_area_shown(&mut self, shown: bool) -> bool {
        let Some(hidden) = self.area.stack.as_ref().map(|stack| stack.hidden) else {
            return false;
        };
        if hidden != shown {
            return false;
        }
        let left = self.leaving();
        self.isearch_exit();
        if shown {
            let kept = (self.area.stack.as_mut()).map_or_else(Vec::new, |stack| {
                stack.hidden = false;
                std::mem::take(&mut stack.kept)
            });
            for window in kept {
                self.insert_outside_tree(window);
            }
        } else {
            self.window_moves_on();
            // The budget their wraps hold stays with the frame's windows.
            self.wrap_pool = self.gather_wrap_budget();
            let mut kept = Vec::new();
            for id in self.area_windows() {
                kept.extend(self.take_window(id));
            }
            if let Some(stack) = &mut self.area.stack {
                stack.kept = kept;
                stack.hidden = true;
            }
        }
        self.lay_out(self.frame.size());
        self.come_in(left);
        true
    }

    /// Deletes the selected window of the browser area, as `C-x 0` there does: the area's
    /// others take its rows, and the selection stays in the area, on the area's window
    /// selected most recently, or with none of them selected yet, the one used most recently
    /// (the author's choice, 2026-12-13). On its last window the area hides, keeping it, and
    /// the tree's window selected last is selected. Ends isearch.
    pub(in crate::editor) fn delete_area_window(&mut self) {
        let id = self.tiled_id();
        let Some(stack) = &self.area.stack else {
            return;
        };
        if stack.splits.iter().nth(1).is_none() {
            self.set_area_shown(false);
            return;
        }
        let next = (self.recent.iter())
            .copied()
            .find(|other| *other != id && stack.splits.contains(*other))
            .or_else(|| stack.most_used(id));
        self.isearch_exit();
        // Selected first, so that the window going hands the selection to no tree window.
        if let Some(next) = next {
            self.note_area_use(next);
            self.make_tiled(next);
        }
        if let Some(stack) = &mut self.area.stack {
            stack.splits.remove(id, &self.frame);
            stack.uses.retain(|(other, _)| *other != id);
        }
        self.drop_window(id);
        self.lay_out(self.frame.size());
    }

    /// Takes away the browser area's windows that show `buffer`, which is going, as a page
    /// buffer killed closes its windows there: the others take their rows, and an area left
    /// with none is gone. The kept windows of a hidden area forget their places in it.
    pub(in crate::editor) fn area_forget(&mut self, buffer: BufferId) {
        let Some(stack) = &mut self.area.stack else {
            return;
        };
        let showing: Vec<WindowId> = if stack.hidden {
            (stack.kept.iter())
                .filter(|window| window.buffer() == buffer)
                .map(Window::id)
                .collect()
        } else {
            (stack.splits.iter())
                .filter(|id| {
                    self.windows
                        .iter()
                        .any(|w| w.id() == *id && w.buffer() == buffer)
                })
                .collect()
        };
        for window in &mut stack.kept {
            window.places_mut().forget(buffer);
            window.jumps_mut().forget(buffer);
        }
        if showing.is_empty() {
            return;
        }
        let hidden = stack.hidden;
        if showing.len() == stack.splits.iter().count() {
            // Every window shows it: the area goes.
            self.area.stack = None;
        } else {
            for id in &showing {
                stack.splits.remove(*id, &self.frame);
                stack.uses.retain(|(other, _)| other != id);
                stack.kept.retain(|window| window.id() != *id);
            }
            stack.splits.balance();
        }
        if !hidden {
            showing.into_iter().for_each(|id| self.drop_window(id));
        }
        self.lay_out(self.frame.size());
    }

    /// Whether an edge follows `id` among the browser area's windows along `way`, as
    /// [`Editor::edge_areas`] asks.
    pub(in crate::editor) fn area_has_edge(&self, id: WindowId, way: Way) -> bool {
        (self.area.stack.as_ref()).is_some_and(|stack| stack.splits.has_edge(id, way))
    }

    /// Moves the edge after `id` among the browser area's windows along `way` by `cells`, as
    /// [`Editor::move_split`] does in the tree's (ADR 0298). Returns how many cells it moved.
    pub(in crate::editor) fn move_area_edge(
        &mut self,
        id: WindowId,
        way: Way,
        cells: isize,
    ) -> isize {
        self.set_split_gutter();
        let Some(stack) = &mut self.area.stack else {
            return 0;
        };
        stack.splits.move_edge(id, way, cells, &self.frame)
    }

    /// Makes the selected window of the browser area `cells` taller, or shorter when
    /// negative, among the area's own. With [`Way::Across`], as many columns wider or narrower
    /// among the area's columns while it is in one, as Emacs resizes a window inside its
    /// combination; else the area itself, which [`Editor::resize_area`] does.
    pub(in crate::editor) fn resize_area_window(
        &mut self,
        way: Way,
        cells: isize,
    ) -> Result<(), CannotResize> {
        let refused = if cells > 0 {
            CannotResize::Enlarge
        } else {
            CannotResize::Shrink
        };
        let id = self.tiled_id();
        let among = (self.area.stack.as_ref()).is_some_and(|stack| stack.splits.in_run(id, way));
        if way == Way::Across && !among {
            return self.resize_area(cells).map(|_| ());
        }
        self.set_split_gutter();
        let Some(stack) = &mut self.area.stack else {
            return Err(refused);
        };
        if stack.splits.resize(id, way, cells, &self.frame) == 0 {
            return Err(refused);
        }
        self.lay_out(self.frame.size());
        Ok(())
    }

    /// Gives the browser area's windows the same rows, as `C-x +` there does. Returns whether
    /// any window's cells changed.
    pub(in crate::editor) fn balance_area(&mut self) -> bool {
        let Some(stack) = &mut self.area.stack else {
            return false;
        };
        stack.splits.balance();
        let before = self.frame.clone();
        self.lay_out(self.frame.size());
        self.frame != before
    }

    /// Makes the browser area `columns` wider, or narrower when negative, its border with the
    /// tree moving, as `C-S-h` and `C-S-l` do there: at least [`AREA_LEAST`] columns, and no
    /// wider than leaves the tree the narrowest a split leaves, nor than [`AreaShare::MOST`] of
    /// the frame. With columns of its own, it keeps the narrowest a split leaves each.
    /// Returns its new share of the frame, for the host to remember.
    ///
    /// # Errors
    ///
    /// [`CannotResize`] when it moved nothing, as at a bound or while the area has no cells.
    pub fn resize_area(&mut self, columns: isize) -> Result<AreaShare, CannotResize> {
        let refused = if columns > 0 {
            CannotResize::Enlarge
        } else {
            CannotResize::Shrink
        };
        let outer = |id: WindowId| {
            (self.frame.regions(id))
                .filter(|regions| regions.has_cells())
                .map(WindowRegions::outer)
        };
        // From its left-most window's left edge to its right-most's right edge.
        let span = (self.area_windows().into_iter().filter_map(outer))
            .map(|rect| (rect.column, rect.column + rect.columns))
            .reduce(|(left, right), (l, r)| (left.min(l), right.max(r)));
        let Some((left, right)) = span else {
            return Err(refused);
        };
        let now = right - left;
        let least = (self.area.stack.as_ref())
            .map_or(0, |stack| stack.splits.least_across(&self.frame))
            .max(AREA_LEAST);
        let frame = self.frame.size().columns;
        let side = (self.side_window())
            .and_then(outer)
            .map_or(0, |side| side.columns);
        let room = frame.saturating_sub(side + 1 + self.splits.least_columns());
        let most = room.min(frame * usize::from(AreaShare::MOST) / 10_000);
        let wanted = now.saturating_add_signed(columns);
        let new = wanted.clamp(least.min(now), most.max(now));
        if new == now || columns == 0 {
            return Err(refused);
        }
        self.area.share = AreaShare::of(new, frame);
        self.lay_out(self.frame.size());
        Ok(self.area.share)
    }

    /// Trades the places of the browser area's windows `a` and `b` in it. Returns whether it
    /// did.
    pub(in crate::editor) fn swap_in_area(&mut self, a: WindowId, b: WindowId) -> bool {
        (self.area.stack.as_mut()).is_some_and(|stack| stack.splits.swap(a, b))
    }

    /// A use of `id` now, if it is the area's, for the window used least recently.
    pub(in crate::editor) fn note_area_use(&mut self, id: WindowId) {
        if self.in_area(id) {
            self.area.bump(id);
        }
    }

    /// Whether `buffer` goes to the browser area's window `id`, as [`Editor::show_in`] asks:
    /// a page's buffer does, any other goes to the tree.
    pub(in crate::editor) fn area_refuses(&self, id: WindowId, buffer: BufferId) -> bool {
        self.in_area(id) && !self.buffer(buffer).is_some_and(Buffer::is_page)
    }

    /// The index of the window [`Editor::show`] shows `buffer` in: the selected one of the
    /// browser area for a page's buffer, else the tree's, which it selects (ADR 0121).
    pub(in crate::editor) fn show_index(&mut self, buffer: BufferId) -> usize {
        if self.area_selected() && self.buffer(buffer).is_some_and(Buffer::is_page) {
            return self.tiled_index();
        }
        self.leave_side_at()
    }
}

#[path = "area_modes.rs"]
mod modes;
pub use modes::{AreaLayout, BrowserArea};

#[path = "area_pages.rs"]
mod pages;
pub use pages::AreaPage;

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
