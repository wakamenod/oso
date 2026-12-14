//! The tiled windows of the frame (ADR 0112): splitting, deleting, selecting and resizing
//! them, the one the wheel scrolls at a cell, the order they were selected in, and the buffer a
//! window shows.
//!
//! Must not depend on: `command`, `keymap` or the host's window. The tree's rules are pure
//! functions of the tree and the cells, in the frame's module; this applies them to the
//! windows and lays the frame out again after each change.
//!
//! Tiled windows come first in [`Editor::windows`], in the order they were made, then a buffer
//! float's (ADR 0193) and the prompts' after them, so a split puts its new window just before
//! those.

use std::fmt;

use super::{Editor, FIRST_WINDOW};
use crate::buffer::BufferId;
use crate::frame::{
    self, BadTiling, FrameLayout, FrameSize, Part, Percent, Side, Splits, Tiling, TooSmall, Way,
};
use crate::window::{ViewSize, Window, WindowId};

mod area;
mod beside;
mod display;
mod edge;
mod pop_up;
mod quit_restore;
mod swap;
mod winner;

pub(super) use area::Area;
pub use area::{AreaLayout, AreaShare, BrowserArea, Placed};
pub use pop_up::PopUp;
pub(super) use winner::Layouts;
pub use winner::NoLayout;

/// `delete-window` refused: the window is the only one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoleWindow;

impl fmt::Display for SoleWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Attempt to delete the sole window")
    }
}

impl std::error::Error for SoleWindow {}

/// `windmove-*` found no window on that side of the selected one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoWindow(pub Side);

impl fmt::Display for NoWindow {
    /// As Emacs's `windmove` says it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = match self.0 {
            Side::Left => "left",
            Side::Right => "right",
            Side::Up => "up",
            Side::Down => "down",
        };
        write!(f, "No window {side} from selected window")
    }
}

impl std::error::Error for NoWindow {}

/// A resize moved nothing: no window on that side could give or take a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CannotResize {
    Enlarge,
    Shrink,
}

impl fmt::Display for CannotResize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Enlarge => "Cannot enlarge the window",
            Self::Shrink => "Cannot shrink the window",
        })
    }
}

impl std::error::Error for CannotResize {}

/// The frame of an editor's first window, before the host gives its size.
pub(super) fn first_frame() -> FrameLayout {
    frame::layout(
        FrameSize::holding(ViewSize::default()),
        &Splits::new(FIRST_WINDOW),
        FIRST_WINDOW,
        |_| 0,
    )
}

impl Editor {
    /// Every window.
    pub fn windows(&self) -> impl ExactSizeIterator<Item = &Window> {
        self.windows.iter()
    }

    /// The window named `id`, if there is one.
    pub fn window_by_id(&self, id: WindowId) -> Option<&Window> {
        self.windows.iter().find(|window| window.id() == id)
    }

    /// A new window showing `buffer`, with a name no window had before.
    pub(super) fn new_window(&mut self, buffer: BufferId) -> Window {
        let id = WindowId::new(self.next_window);
        self.next_window += 1;
        Window::new(id, buffer)
    }

    /// The position of the selected window in [`Editor::windows`].
    pub fn selected_window(&self) -> usize {
        self.selected
    }

    /// The position of the window named `id` in [`Editor::windows`].
    pub(super) fn window_index(&self, id: WindowId) -> Option<usize> {
        self.windows.iter().position(|window| window.id() == id)
    }

    /// Tells the tree, and the browser area's windows, the gutter their smallest window
    /// counts: the narrowest while line numbers are on, whatever any buffer's line count
    /// (ADR 0112).
    pub(super) fn set_split_gutter(&mut self) {
        let gutter = if self.aids.line_numbers {
            super::gutter::NARROWEST
        } else {
            0
        };
        self.splits.set_gutter(gutter);
        self.area.set_gutter(gutter);
    }

    /// The index of the selected tiled window, or of the one beneath a buffer float and the
    /// prompts.
    pub(super) fn tiled_index(&self) -> usize {
        // Beneath a buffer float, and any prompt over it (ADR 0193).
        if let Some(index) =
            (self.buffer_float.as_ref()).and_then(|float| self.window_index(float.beneath()))
        {
            return index;
        }
        let index = match self.prompts.first() {
            Some(prompt) => self.window_index(prompt.beneath).unwrap_or(0),
            None => self.selected,
        };
        // Never the float's own window; the first window is always tiled.
        if self.buffer_float.is_some() && self.buffer_float_index() == Some(index) {
            return 0;
        }
        index
    }

    /// How many windows are tiled: those before a buffer float's and the prompts'.
    pub(super) fn tiled_count(&self) -> usize {
        self.windows.len() - self.prompts.len() - usize::from(self.buffer_float.is_some())
    }

    /// The selected tiled window's name, or the name of the one beneath the prompts.
    pub(super) fn tiled_id(&self) -> WindowId {
        self.windows[self.tiled_index()].id()
    }

    /// Splits the selected tiled window in two, stacked with [`Way::Down`] or side by side
    /// with [`Way::Across`], the new window below or at the right. It shows what the window
    /// does, with the primary cursor alone ([`Window::split_off`](crate::window::Window)).
    /// The original stays selected, or with `select` the new one is. Returns the new
    /// window's name. Ends isearch.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when either half would be smaller than a window may be. Nothing changes.
    ///
    /// While the side window is selected, the tree's window selected last splits, and is
    /// selected (ADR 0121).
    pub fn split_window(&mut self, way: Way, select: bool) -> Result<WindowId, TooSmall> {
        let at = self.tree_index();
        let id = WindowId::new(self.next_window);
        self.set_split_gutter();
        let mut splits = self.splits.clone();
        splits.split(self.windows[at].id(), way, id, &self.frame)?;
        self.take_split(splits, at, id, select);
        Ok(id)
    }

    /// Takes `splits`, which hold the new window `id` split off the window at `at`, and makes
    /// that window, selected if `select`. Ends isearch.
    fn take_split(&mut self, splits: Splits, at: usize, id: WindowId, select: bool) {
        self.isearch_exit();
        self.splits = splits;
        self.next_window += 1;
        self.leave_side();
        self.add_split_off(at, id);
        self.lay_out(self.frame.size());
        if select {
            self.select_window(id);
        }
    }

    /// Splits the whole tiled area, below every window of the tree and across its width, the
    /// new window taking `share` of its rows, a modeline included, or fewer as the windows
    /// above keep their smallest, and selects it (ADR 0202). Deleted, its rows go back to the
    /// windows above in proportion. It shows what the selected window does, as
    /// [`Editor::split_window`]'s does. Returns the new window's name. Ends isearch.
    ///
    /// # Errors
    ///
    /// [`TooSmall`] when the new window would be smaller than a window may be. Nothing changes.
    pub fn split_frame_below(&mut self, share: Percent) -> Result<WindowId, TooSmall> {
        let at = self.tree_index();
        let id = WindowId::new(self.next_window);
        self.set_split_gutter();
        let mut splits = self.splits.clone();
        splits.split_below_all(id, share, &self.frame)?;
        self.take_split(splits, at, id, true);
        Ok(id)
    }

    /// A copy of the window at `at`, with the primary cursor alone, named `id`, after the
    /// other tiled windows, which the tree holds already. It is selected the least recently.
    pub(super) fn add_split_off(&mut self, at: usize, id: WindowId) {
        let mut window = self.windows[at].split_off(id);
        // Its wrap spends from the command's one budget, not one of its own (ADR 0112).
        if let Some(wrap) = window.wrap_map_mut() {
            wrap.take_budget();
        }
        let count = self.tiled_count();
        self.windows.insert(count, window);
        if self.selected >= count {
            self.selected += 1;
        }
        self.recent.push(id);
    }

    /// Deletes the selected tiled window, and selects the window selected most recently before
    /// it. Its cells go to its neighbour, as [`Splits::remove`] says. A window of a pair goes
    /// with the other, and a pair that is the whole frame stays (ADR 0122), as does a pair
    /// beneath an open prompt, so that what the prompt acts on keeps its window. Ends isearch.
    ///
    /// # Errors
    ///
    /// [`SoleWindow`] for the only window, a pair that is the whole frame, or a pair beneath an
    /// open prompt. Nothing changes.
    ///
    /// In the side window, it hides the side window (ADR 0121); in the browser area, it deletes
    /// the area's window, selecting another of the area's, and hides the area on its last
    /// (ADR 0234).
    pub fn delete_window(&mut self) -> Result<(), SoleWindow> {
        if self.side_selected() {
            self.hide_side_window();
            return Ok(());
        }
        if self.area_selected() {
            self.delete_area_window();
            return Ok(());
        }
        // In a docked window, its host goes; its docks go where the host is shown next, or
        // hide (ADR 0170).
        let id = self.tree_id();
        let mut splits = self.splits.clone();
        if self.pair_beneath_prompt(id) || !splits.remove(id, &self.frame) {
            return Err(SoleWindow);
        }
        self.leave_side();
        self.isearch_exit();
        let other = self.splits.pair_of(id);
        self.splits = splits;
        self.drop_window(id);
        if let Some(other) = other {
            self.drop_window(other);
        }
        self.lay_out(self.frame.size());
        Ok(())
    }

    /// Deletes every tiled window but the selected one, which takes the whole tiled area, with
    /// the other window of its pair if it is in one (ADR 0122). Does nothing with one window.
    /// Ends isearch. Returns whether it deleted any.
    ///
    /// The side window stays (ADR 0121). While it is selected, the tree's window selected last
    /// is the one kept, and is selected.
    pub fn delete_other_windows(&mut self) -> bool {
        let keep = self.tree_id();
        self.leave_side();
        let pair = self.splits.pair_of(keep);
        let others: Vec<WindowId> = self
            .splits
            .iter()
            .filter(|id| *id != keep && Some(*id) != pair)
            .collect();
        if others.is_empty() {
            return false;
        }
        self.isearch_exit();
        self.splits = self.splits.only(keep);
        for id in others {
            self.drop_window(id);
        }
        self.lay_out(self.frame.size());
        true
    }

    /// Adds `window`, which the tree does not hold, after the tiled windows: the side window
    /// (ADR 0121) or a docked one (ADR 0170). It wraps, the gutter fits, and a buffer that may
    /// hold secrets it shows is noted. Returns its index.
    pub(super) fn insert_outside_tree(&mut self, window: crate::window::Window) -> usize {
        let at = self.tiled_count();
        self.windows.insert(at, window);
        // The prompts' windows come after it, the selected among them.
        if self.selected >= at {
            self.selected += 1;
        }
        self.sync_wrap(at);
        self.fit_gutter();
        self.note_secret_shown();
        at
    }

    /// Takes the window `id` out of the editor, once the tree no longer holds it, and selects
    /// the window selected most recently instead of it if it was selected: never the side
    /// window, which only a click, `windmove` or its own command selects (ADR 0121), nor the
    /// browser area's (ADR 0234).
    pub(super) fn drop_window(&mut self, id: WindowId) {
        // A layout that names it brings it back (ADR 0280).
        if let Some(window) = self.take_window(id) {
            self.layouts.keep(window);
        }
    }

    /// [`Editor::drop_window`], which gives the window back.
    pub(super) fn take_window(&mut self, id: WindowId) -> Option<Window> {
        let index = self.window_index(id)?;
        // A buffer that may hold secrets goes off the screen with it (ADR 0063).
        if self.shown(&self.windows[index]).is_secret() {
            self.note_secret_shown();
            self.window_moves_on();
        }
        let was_tiled = self.tiled_index() == index;
        let window = self.windows.remove(index);
        self.recent.retain(|other| *other != id);
        self.forget_pair(id);
        if self.selected > index {
            self.selected -= 1;
        }
        let side = self.side_window();
        let next =
            (self.recent.iter()).find(|other| Some(**other) != side && !self.in_area(**other));
        if was_tiled && let Some(&next) = next {
            self.make_tiled(next);
        }
        Some(window)
    }

    /// Makes the window `id` the selected tiled window, or the one beneath the prompts while
    /// one is open, and the most recently selected.
    pub(super) fn make_tiled(&mut self, id: WindowId) {
        let Some(index) = self.window_index(id) else {
            return;
        };
        // Beneath a buffer float, it stays selected, and the prompts over it close onto it
        // (ADR 0193).
        let float = self.buffer_float.as_mut().map(|float| {
            float.set_beneath(id);
            float.window()
        });
        match self.prompts.first_mut() {
            Some(outermost) if Some(outermost.beneath) == float => {}
            Some(outermost) => outermost.beneath = id,
            None if float.is_some_and(|float| self.windows[self.selected].id() == float) => {}
            None => self.selected = index,
        }
        self.recent.retain(|other| *other != id);
        self.recent.insert(0, id);
        // As Emacs's `select-window` records its buffer in `buffer-list` (ADR 0171).
        self.raise_selected(index);
    }

    /// The tiled window the wheel scrolls with the pointer on the frame's cell at `cell`, a
    /// row and a column ([`PixelGrid::cell_at`]): the one whose text, gutter or modeline
    /// holds it, as Emacs's `mouse-wheel-follow-mouse` has it (ADR 0112). Over a divider, the
    /// echo area or past the frame, and with no cell, the selected tiled window, or the one
    /// beneath the prompts. No float is tiled, so over one it is the window under it: the host
    /// scrolls a buffer float or a description itself (ADR 0138, ADR 0193).
    pub fn wheel_window(&self, cell: Option<(usize, usize)>) -> WindowId {
        cell.and_then(|(row, column)| self.frame.hit(row, column))
            .filter(|hit| hit.part != Part::Divider)
            .map_or_else(|| self.tiled_id(), |hit| hit.window)
    }

    /// The index of the tiled window `id`, if it is one.
    pub(super) fn tiled_window_index(&self, id: WindowId) -> Option<usize> {
        self.window_index(id).filter(|_| self.is_tiled_id(id))
    }

    /// Selects the tiled window `id`, the side window too (ADR 0121). Does nothing for a
    /// window that is not tiled, or that is selected already, or for the side window while
    /// the frame has no room for it. Ends isearch, which runs in the selected window only.
    pub fn select_window(&mut self, id: WindowId) {
        if id == self.tiled_id() || !self.is_tiled_id(id) {
            return;
        }
        let side_hidden = (self.side_window() == Some(id) || self.in_area(id))
            && !self
                .frame
                .regions(id)
                .is_some_and(crate::frame::WindowRegions::has_cells);
        if side_hidden {
            return;
        }
        self.isearch_exit();
        let hidden = !self
            .frame
            .regions(id)
            .is_some_and(crate::frame::WindowRegions::has_cells);
        self.note_area_use(id);
        self.make_tiled(id);
        // The selected window always has cells, so a frame too small for every window lays
        // out again around it; and a session's docks go to the window selected last that
        // shows it (ADR 0170).
        if hidden || self.docks_elsewhere(id) {
            self.lay_out(self.frame.size());
        }
    }

    /// Selects the window `count` after the selected one in the tree's order, wrapping
    /// around, or before it if negative, as `C-x o` does. Windows the frame has no room for
    /// are skipped, and so is the side window, as Emacs's `no-other-window` has it (ADR 0121):
    /// from it, the tree's window selected last is selected.
    pub fn other_window(&mut self, count: isize) {
        if let Some(id) = self.window_after(count) {
            self.select_window(id);
        }
    }

    /// The window `C-x o` would select, which `scroll-other-window` scrolls (ADR 0190): none
    /// while the selected one is the only window with room in the frame.
    pub fn next_window(&self) -> Option<WindowId> {
        self.window_after(1).filter(|&id| id != self.tiled_id())
    }

    /// The window [`Editor::other_window`] selects for `count`, if any.
    fn window_after(&self, count: isize) -> Option<WindowId> {
        if self.side_selected() {
            return Some(self.tree_id());
        }
        let me = self.tiled_id();
        let side = self.side_window();
        let shown = |(id, regions): &&(WindowId, crate::frame::WindowRegions)| {
            regions.has_cells() && Some(*id) != side
        };
        let windows = self.frame.windows();
        let len = windows.iter().filter(shown).count();
        let at = windows.iter().filter(shown).position(|(id, _)| *id == me)?;
        let signed = isize::try_from(len).ok()?;
        let step = usize::try_from(count.rem_euclid(signed.max(1))).unwrap_or(0);
        let next = (at + step) % len.max(1);
        windows.iter().filter(shown).nth(next).map(|(id, _)| *id)
    }

    /// Selects the window that touches the selected one on `side`, at the row or column of
    /// its primary cursor, as Emacs's `windmove-left` and the others do.
    ///
    /// # Errors
    ///
    /// [`NoWindow`] with none there. Nothing changes.
    pub fn windmove(&mut self, side: Side) -> Result<(), NoWindow> {
        let other = self.window_toward(side)?;
        self.select_window(other);
        Ok(())
    }

    /// The window [`Editor::windmove`] selects for `side`.
    fn window_toward(&self, side: Side) -> Result<WindowId, NoWindow> {
        let id = self.tiled_id();
        let text = self.regions(id).ok_or(NoWindow(side))?.text;
        let (window, buffer) = self.tiled();
        let display = buffer.display();
        let column = window.cursor_point(&display).column;
        // The cursor's cell, or the text area's first while it is out of view.
        let (row, column) = window
            .cursor_place((&display, self.row_heights()), None)
            .map_or((0, 0), |(row, origin, lead)| {
                (row, lead + column.saturating_sub(origin))
            });
        let cell = match side {
            Side::Left | Side::Right => text.row + row.min(text.rows.saturating_sub(1)),
            Side::Up | Side::Down => text.column + column.min(text.columns.saturating_sub(1)),
        };
        self.frame.neighbour(id, side, cell).ok_or(NoWindow(side))
    }

    /// Makes the selected tiled window `cells` rows taller with [`Way::Down`], or columns wider
    /// with [`Way::Across`], or smaller when negative, taking them from its neighbours that
    /// way, nearest first, as [`Splits::resize`] does. A window that can give or take only
    /// some of them moves that many. Zero does nothing.
    ///
    /// # Errors
    ///
    /// [`CannotResize`] when nothing moved. Nothing changes.
    ///
    /// While the side window is selected, the tree's window selected last resizes, and is
    /// selected (ADR 0121). In the browser area, the area's window resizes among the area's,
    /// and the area itself across (ADR 0234).
    pub fn resize_window(&mut self, way: Way, cells: isize) -> Result<(), CannotResize> {
        if cells == 0 {
            return Ok(());
        }
        if self.area_selected() {
            return self.resize_area_window(way, cells);
        }
        let id = self.tree_id();
        self.set_split_gutter();
        if self.splits.resize(id, way, cells, &self.frame) == 0 {
            return Err(if cells > 0 {
                CannotResize::Enlarge
            } else {
                CannotResize::Shrink
            });
        }
        self.leave_side();
        self.lay_out(self.frame.size());
        Ok(())
    }

    /// The tiled windows' tree as data, with each child's weight, its windows in the tree's
    /// order, as a restart hands it over (ADR 0112).
    pub fn tiling(&self) -> Tiling {
        self.splits.tiling()
    }

    /// Lays a frame of one window out as `tiling` says, as a restart takes it over: the window
    /// is the first in the tree's order, and each other one is split off it, showing its buffer
    /// with its primary cursor, for the caller to show what it shows. Returns the windows in the
    /// tree's order.
    ///
    /// # Errors
    ///
    /// [`BadTiling`] with more than one window or a prompt open, or a tiling the tree cannot
    /// keep. Nothing changes.
    pub fn set_tiling(&mut self, tiling: &Tiling) -> Result<Vec<WindowId>, BadTiling> {
        if !self.prompts.is_empty() || self.splits.iter().nth(1).is_some() {
            return Err(BadTiling::Split);
        }
        let first = self.tree_id();
        let mut next = self.next_window;
        let (splits, ids) = Splits::from_tiling(tiling, first, &mut next)?;
        self.isearch_exit();
        self.next_window = next;
        self.splits = splits;
        let at = self.tree_index();
        for id in ids.iter().skip(1) {
            self.add_split_off(at, *id);
        }
        self.lay_out(self.frame.size());
        Ok(ids)
    }

    /// Gives every child of every run of the tree the same weight, as `C-x +` does, or each of
    /// the browser area's windows the same rows while one of them is selected (ADR 0234).
    /// Returns whether any window's cells changed.
    pub fn balance_windows(&mut self) -> bool {
        if self.area_selected() {
            return self.balance_area();
        }
        self.splits.balance();
        let before = self.frame.clone();
        self.lay_out(self.frame.size());
        self.frame != before
    }
}

impl Editor {
    /// The buffer `window` shows.
    #[expect(
        clippy::expect_used,
        reason = "every window shows a buffer that exists: kill_buffer moves windows off a buffer before it goes"
    )]
    pub fn shown(&self, window: &Window) -> &crate::buffer::Buffer {
        self.buffer(window.buffer())
            .expect("every window shows a buffer that exists")
    }
}

#[cfg(test)]
mod buffer_tests;
#[cfg(test)]
mod pop_up_tests;
#[cfg(test)]
mod swap_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wheel_tests;
