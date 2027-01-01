//! The editor's frame and its tiled windows' views: laying out the frame,
//! scrolling to follow the cursor and for the wheel, the cells its regions take, and the
//! anchor each family of floats is placed in (ADR 0040, ADR 0057, ADR 0058, ADR 0071,
//! ADR 0112, ADR 0315).
//!
//! Must not depend on: `command` or `keymap`, or the host's window; the rules for
//! scrolling are pure functions elsewhere, and this applies them to the state.

use super::Editor;
use crate::buffer::Buffer;
use crate::display_map::wrap_map::RowHeights;
use crate::display_map::{DisplayPoint, DisplaySnapshot, Preedit};
use crate::frame::{
    self, Cards, CellRect, FloatFamily, FrameLayout, FrameSize, LIST_COLUMNS, PROMPT_COLUMNS,
    PixelGrid, WindowLine, WindowRegions,
};
use crate::motion;
use crate::selection::{MarkActive, SelectionSet};
use crate::window::{self, OpenLines, Screen, Scroll, ViewSize, ViewTop, Window, WindowId};

#[cfg(test)]
mod anchor_tests;
mod anchors;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod line_tests;
mod scroll;
mod sideways;

impl Editor {
    /// Lays out a frame of `size` (ADR 0057), with the gutter line numbers need (ADR 0097).
    /// The windows take its text area, and
    /// the selected one then scrolls to show its primary cursor. Rows it gained
    /// also show the text above any empty space below the buffer's last row.
    /// Returns whether the view moved.
    pub fn set_frame_size(&mut self, size: FrameSize) -> bool {
        // A resize starts each wrap's budget (ADR 0103).
        self.refill_wraps();
        self.lay_out(size)
    }

    /// Puts each tiled window's status row at its top or its bottom (ADR 0300): `[ui]
    /// window_line`. The frame is laid out again, as on a resize. Returns whether the view moved.
    pub fn set_window_line(&mut self, line: WindowLine) -> bool {
        if self.frame.line() == line {
            return false;
        }
        self.frame.set_line(line);
        self.set_frame_size(self.frame.size())
    }

    /// Lays the tiled windows out as cards, with `cards`' pixel gaps and padding around them,
    /// each on a grid of its own (ADR 0298), or in cells on one grid while `None`, a divider
    /// between side by side windows. The frame is laid out again, as on a resize, if they
    /// changed. Returns whether the view moved.
    pub fn set_cards(&mut self, cards: Option<Cards>) -> bool {
        self.frame.set_cards(cards) && self.set_frame_size(self.frame.size())
    }

    /// Takes the surface's size in physical pixels, which cards are laid out on (ADR 0298): the
    /// frame is laid out again under cards, its size the cells they hold. Returns whether the
    /// view moved.
    pub fn set_surface(&mut self, width: u32, height: u32) -> bool {
        self.frame.set_surface(width, height);
        self.frame.cards().is_some() && self.set_frame_size(self.frame.size())
    }

    /// Takes where the frame's cells are on the surface, `grid`, from the host, which draws
    /// them: a window's rows are placed in its cell's height (ADR 0246). Cheap, so the host
    /// gives it with each frame. Where a cell's width or a scaled cell's changed, the windows
    /// wrap again, as a scaled line's row holds another count of its cells.
    pub fn set_pixel_grid(&mut self, grid: PixelGrid) {
        let before = self.cell_widths();
        self.frame.set_grid(grid);
        if self.cell_widths() != before {
            for index in 0..self.windows.len() {
                self.sync_wrap(index);
            }
        }
    }

    /// [`Editor::set_frame_size`] within what is left of the wraps' budget, for a gutter that
    /// gained a digit in a command, or a window tree that changed, which a frame laid out again
    /// does not start anew. Each tiled window takes its own text area, with its own gutter
    /// (ADR 0112), and the selected one never loses its cells.
    pub(super) fn lay_out(&mut self, size: FrameSize) -> bool {
        let count = self.tiled_count();
        let gutters = self.gutters(count);
        let numbered = self.aids.line_numbers;
        // The floor is the numbers' alone: the sign column comes and goes with a server.
        for (window, &(_, _, numbers)) in self.windows[..count].iter_mut().zip(&gutters) {
            window.set_gutter_floor(numbered.then_some((window.buffer(), numbers)));
        }
        self.lay_out_with(size, &gutters);
        // A centred transcript's margin follows the width its window was just given (ADR 0327,
        // "The text's place, as amended"): laid out once more where it changed.
        let again = self.gutters(count);
        if again != gutters {
            self.lay_out_with(size, &again);
        }
        // Docked windows take their rows from the windows they are docked in (ADR 0170).
        self.lay_out_docks();
        // The names of a table's columns that stayed over its text stay (ADR 0384).
        self.lay_out_names();
        // The selected window always has cells: the side window gives them up first.
        if !self
            .frame
            .regions(self.tiled_id())
            .is_some_and(WindowRegions::has_cells)
        {
            self.leave_side();
        }
        let tiled = self.tiled_index();
        let mut added = Vec::with_capacity(count);
        for window in &mut self.windows[..count] {
            let regions = self.frame.regions(window.id());
            // A hidden docked window keeps its size and view for when it shows again (ADR 0170).
            if regions.is_none() && window.docked().is_some() {
                added.push(0);
                continue;
            }
            let view = regions.map_or(ViewSize::new(1, 1), |regions| regions.text.view_size());
            added.push(view.rows.saturating_sub(window.size().rows));
            window.set_size(view);
            let room = self.sessions.docks.room_of(window.id());
            window.set_seen(view.rows.saturating_sub(room));
        }
        // A prompt's window takes where its answer goes, and the window beneath it
        // follows its own cursor too, as the frame changed under both.
        self.relayout_prompt();
        // A buffer float's place follows the frame (ADR 0193).
        self.relayout_buffer_float();
        let beneath = tiled != self.selected && self.follow_window(tiled);
        // Not the command's end: a review's panes and files pane no window shows stay until it
        // (ADR 0122), so that no window goes while this walks them, as a gutter that changed
        // width in a command lays the frame out (ADR 0199).
        let mut followed = self.follow_cursor_in_command();
        // The frame changed under every window, so each follows its own cursor.
        for index in 0..count {
            let hidden_dock = self.windows[index].docked().is_some()
                && self.frame.regions(self.windows[index].id()).is_none();
            if index != tiled && !hidden_dock {
                followed |= self.follow_window(index);
            }
        }
        if tiled == self.selected {
            self.pass_wrap_budget(tiled);
        }
        // As the composer's float came, went or changed (ADR 0308).
        let mut filled = self.place_ends();
        for (index, added) in added.into_iter().enumerate() {
            // One that follows its transcript's end under a float keeps its rows (ADR 0308).
            if self.end_room(index) == 0 {
                filled |= self.fill_below_last_row(index, added);
            }
        }
        followed || filled || beneath
    }

    /// Each of the first `count` windows' gutter as it is now, and its line numbers' columns.
    fn gutters(&self, count: usize) -> Vec<(WindowId, usize, usize)> {
        (self.windows[..count].iter())
            .map(|window| {
                let numbers = self.number_columns(window);
                (window.id(), self.gutter_columns(window), numbers)
            })
            .collect()
    }

    /// Lays the frame's tiled area out in `size`, each window with its gutter in `gutters`.
    fn lay_out_with(&mut self, size: FrameSize, gutters: &[(WindowId, usize, usize)]) {
        let keep = self.tree_id();
        let tree = (&self.splits, self.side_columns(), self.area.columns());
        frame::layout_into(&mut self.frame, size, tree, keep, |id| {
            gutters
                .iter()
                .find_map(|&(other, gutter, _)| (other == id).then_some(gutter))
                .unwrap_or(0)
        });
    }

    /// Pulls the top row of the window at `index` back by at most `added` rows, and no
    /// further than puts the last row at the bottom, the wheel's limit
    /// ([`window::wheel`]). A short window moved the top row to the cursor, and
    /// only this moves it back. A view past the end otherwise stays, as the wheel
    /// leaves it (ADR 0040), and it moves no more than the window grew, so it
    /// stays steady while an edge is dragged. The primary cursor stays in view: it
    /// is on or below the old top, and when the top moves, the view still reaches
    /// the last row. Other cursors keep their places, so this does not use
    /// [`Window::set_top`]. Returns whether the view moved.
    fn fill_below_last_row(&mut self, index: usize, added: usize) -> bool {
        let heights = self.row_heights();
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        if window.rows(&display).has_tall_rows() {
            let at = window.top_px(&display, heights);
            let next = window.px_rows(&display, heights).pull_back(at, added);
            return window.set_view_px(next, &display);
        }
        let top = window.top_row(&display);
        let bottom = window
            .row_count(&display)
            .saturating_sub(window.size().rows);
        let row = top.saturating_sub(added).max(bottom.min(top));
        if row == top {
            return false;
        }
        let left = window.scroll().left;
        window.set_view_top(ViewTop { row, left }, &display)
    }

    /// Lays out the frame whose text area is `size` while line numbers are off, for tests
    /// that think in text rows. Returns whether the view moved.
    pub fn set_view_size(&mut self, size: ViewSize) -> bool {
        self.set_frame_size(FrameSize::holding(size))
    }

    /// The view row at the top of the selected window.
    pub fn top_row(&self) -> usize {
        let (window, buffer) = self.current();
        window.top_row(&buffer.drawn())
    }

    /// The frame's regions.
    pub fn frame(&self) -> &FrameLayout {
        &self.frame
    }

    /// The rectangle a float of `family` is placed in, its anchor (ADR 0315). An ask's, a list's
    /// and a completion's is the editing area beside the side window, whichever window is selected,
    /// all of the editing area where that is too narrow, and then the tiled area
    /// ([`Self::ask_anchor`]); a view's, the same area, or all of the editing area
    /// ([`Self::view_anchor`]); a picture's, the editing area beside the side window ([`Self::picture_anchor`], ADR 0325). A
    /// request's is the window it is about, the selected one or the one beneath it, where it has
    /// room for the float: with its docks and footer, and from a docked one its host, so from a
    /// session's composer too (ADR 0310). A tell's is the buffer float's inner cells while it
    /// shows and holds the keys, and otherwise a request's window's text, above a composer that
    /// floats over it ([`Self::tell_anchor`], ADR 0301); a card's as a tell's.
    pub fn float_anchor(&self, family: FloatFamily) -> CellRect {
        match family {
            FloatFamily::Ask => self.ask_anchor(PROMPT_COLUMNS),
            FloatFamily::List | FloatFamily::Completion => self.ask_anchor(LIST_COLUMNS),
            FloatFamily::Request => self.request_anchor(),
            FloatFamily::View => self.view_anchor(),
            FloatFamily::Picture => self.picture_anchor(),
            FloatFamily::Tell | FloatFamily::Card => {
                (self.buffer_float_layout()).map_or_else(|| self.tell_anchor(), |float| float.inner)
            }
        }
    }

    /// `window`'s regions, if it is a tiled window (ADR 0112).
    pub fn regions(&self, window: WindowId) -> Option<&WindowRegions> {
        self.frame.regions(window)
    }

    /// The regions of the selected tiled window, or of the one beneath the prompts: none
    /// while it has no room in the frame.
    pub fn tiled_regions(&self) -> WindowRegions {
        let regions = self.regions(self.tiled().0.id());
        debug_assert!(regions.is_some(), "the tiled window is in the layout");
        regions.copied().unwrap_or(WindowRegions::EMPTY)
    }

    /// Hides the selected window's regions and keeps its marks, as `C-g` does, first
    /// in the chain of what it cancels (ADR 0030, ADR 0071). Returns whether a region
    /// was shown, so that a caller can stop there and ask for a frame.
    pub fn deactivate_mark(&mut self) -> bool {
        let selections = &mut self.windows[self.selected].selections;
        selections.set_mark_active(MarkActive::Inactive).is_active()
    }

    /// The window `id` in the tree, the buffer it shows and its regions, if it has them; or the
    /// buffer float's window while it shows a terminal's copy, which is drawn as one (ADR 0268),
    /// or text to read (ADR 0193).
    pub(super) fn window_in_tree(&self, id: WindowId) -> Option<(&Window, &Buffer, WindowRegions)> {
        let regions = (self.regions(id).copied()).or_else(|| self.text_float_regions(id))?;
        let window = self.window_by_id(id)?;
        Some((window, self.shown(window), regions))
    }

    /// As [`Editor::window_in_tree`], for what only the selected window draws: the region, the
    /// current line's band, the flash and isearch's matches (ADR 0112). `None` for any other
    /// window. Beneath a prompt the window it came from keeps them, as Emacs keeps them in the
    /// minibuffer's selected window, though its cursor is hollow and its modeline inactive
    /// (ADR 0072, ADR 0097). The float's window, while keys act in the terminal's copy or the
    /// text to read it shows, has them too (ADR 0268, ADR 0193).
    pub(super) fn selected_in_tree(
        &self,
        id: WindowId,
    ) -> Option<(&Window, &Buffer, WindowRegions)> {
        self.window_in_tree(id)
            .filter(|_| id == self.keys_window_id())
    }

    /// The window keys and text commands act in: the selected tiled window, or the one beneath
    /// the prompts, or the buffer float's while keys act in the terminal's copy or the
    /// text to read it shows (ADR 0268, ADR 0193).
    pub(super) fn keys_window_id(&self) -> WindowId {
        self.windows[self.keys_window_index()].id()
    }

    /// The index of [`Editor::keys_window_id`]'s window.
    pub(super) fn keys_window_index(&self) -> usize {
        self.text_float_keys().unwrap_or_else(|| self.tiled_index())
    }

    /// The cells of the text area of the window `id` that its regions take, as `screen` shows
    /// it ([`Editor::screen_of`]), into `out`, which is emptied first, and none while they are
    /// hidden (ADR 0071). Only the selected window has them, also beneath a prompt
    /// (ADR 0112), and the buffer float's while it is selected, as
    /// [`Editor::buffer_float_screen`] gives its rows (ADR 0269). A preedit pushes them as it
    /// pushes the text.
    pub fn region_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let shown = (self.selected_in_tree(id)).or_else(|| self.float_region_window(id));
        let Some((window, buffer, regions)) = shown else {
            return;
        };
        if !window.selections.mark_active().is_active() {
            return;
        }
        frame::region_cells(
            regions.text,
            screen,
            &buffer.drawn(),
            &window.selections,
            out,
        );
    }

    /// The cells of the text area of the window `id` that the boxes of its cursors other than
    /// the primary take, as `screen` shows it ([`Editor::screen_of`]), into `out`, which is
    /// emptied first (ADR 0091). A preedit pushes them as it pushes the text.
    pub fn other_cursor_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        let Some((window, buffer, regions)) = self.window_in_tree(id) else {
            out.clear();
            return;
        };
        frame::other_cursor_cells(
            regions.text,
            screen,
            &buffer.drawn(),
            &window.selections,
            out,
        );
    }

    /// The cells of the innermost prompt's answer that its regions take, as `screen` shows it
    /// ([`Editor::prompt_screen`]), into `out`, which is emptied first, and none while they are
    /// hidden or no prompt is open (ADR 0076). A preedit there pushes them as it pushes the
    /// text.
    pub fn prompt_region_cells(&self, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let (Some(_), Some(layout)) = (self.prompt(), self.prompt_layout()) else {
            return;
        };
        let window = &self.windows[self.selected];
        if !window.selections.mark_active().is_active() {
            return;
        }
        let display = self.shown(window).drawn();
        frame::region_cells(layout.input, screen, &display, &window.selections, out);
    }

    /// Scrolls the selected window by the fewest rows and columns that show
    /// its primary cursor (`scroll-conservatively` 101). The host calls it
    /// after every command. With a preedit, it shows the preedit's start up to the
    /// cursor box, or the box alone if both do not fit (ADR 0069). Returns whether
    /// a view moved.
    ///
    /// Each other tiled window that an edit moved, its cursor out of view or its top past the
    /// end of the text, then follows its own primary cursor too (ADR 0112), sharing what the
    /// selected window left of the command's wrap budget. Not while a prompt is open: the
    /// wheel scrolls the window beneath it and leaves its cursors (ADR 0072); they follow once
    /// it closes.
    ///
    /// Then, with no prompt open, a review's pane selected moves its cursors off filler rows,
    /// and the panes of a review no window shows are dropped, as the host puts them in only as
    /// it switches an area to them (ADR 0122, step 11); and the other window of a pair follows.
    pub fn follow_cursor(&mut self) -> bool {
        self.follow_windows(true)
    }

    /// As [`Editor::follow_cursor`], within a command: the panes and files panes no window
    /// shows stay until it ends.
    fn follow_cursor_in_command(&mut self) -> bool {
        self.follow_windows(false)
    }

    fn follow_windows(&mut self, command_end: bool) -> bool {
        // A table's cursor is where its fields are lined up to (ADR 0384).
        self.line_up_tables();
        // So does the preview's wrap, which a command may have moved (ADR 0100), and a
        // description's (ADR 0138).
        self.fit_preview();
        // And `C-x b`'s stand-in behind its float (ADR 0232).
        self.fit_behind();
        self.fit_hover();
        // A buffer float follows its end, and is selected again once nothing hides it (ADR 0193).
        self.fit_buffer_float();
        let mut moved = self.follow_window(self.selected);
        if self.prompts.is_empty() && !self.moved_windows.is_empty() {
            // By position, so the list keeps its room from command to command.
            for at in 0..self.moved_windows.len() {
                let id = self.moved_windows[at];
                if let Some(index) = self.window_index(id).filter(|&i| i != self.selected) {
                    moved |= self.follow_window(index);
                }
            }
            self.moved_windows.clear();
            // What is left goes back to the selected window, for what the command does next.
            self.pass_wrap_budget(self.selected);
        }
        if self.prompts.is_empty() {
            // Off a pane's filler rows first, and the panes no window shows go (ADR 0122).
            if command_end {
                self.sync_review_panes();
                // The hunk the cursor is on now (ADR 0201).
                self.track_review_hunk();
            }
            // The other window of its pair goes where it is (ADR 0122).
            moved |= self.follow_pair();
            self.pass_wrap_budget(self.selected);
        }
        moved
    }

    /// Scrolls the window at `index` as [`Editor::follow_cursor`] does the selected one.
    /// A preedit counts only in the selected window, where it shows.
    /// Its wrap is brought in step first: on or off as its buffer is, at its width.
    /// It takes what is left of the command's wrap budget (ADR 0112).
    /// While it follows a transcript's end under the composer's float, it shows its last row
    /// above the float (ADR 0308), and otherwise its cursor on a row above the float (ADR 0308,
    /// as amended).
    ///
    /// Once a table's view goes past the names of its columns they stay over it, which takes a row of it,
    /// and so the cursor is followed again (ADR 0384).
    pub(super) fn follow_window(&mut self, index: usize) -> bool {
        let mut moved = self.follow_window_once(index);
        // Twice at most: a view a row shorter never goes back to the names by being followed.
        for _ in 0..2 {
            if !self.keep_names(index) {
                break;
            }
            moved |= self.follow_window_once(index);
        }
        moved
    }

    fn follow_window_once(&mut self, index: usize) -> bool {
        self.sync_wrap(index);
        let room = self.end_room(index).max(self.float_rows(index));
        // The window is borrowed from the whole editor, so the preedit steps out.
        let (preedit, preview) = self.preedit_out(index);
        let heights = self.row_heights();
        let answer = index == self.selected && !self.prompts.is_empty();
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        let before = (window.scroll(), window.vscroll());
        // The rows above the float, as the window's for this.
        let size = window.size();
        window.set_size(ViewSize::new(size.rows.saturating_sub(room), size.columns));
        // The cursor's row, then the rows in view once there, wrapped if provisional
        // (ADR 0103); a top they moved is found again, while the budget lasts.
        window.realize(&display, window.selections.primary().cursor, 0);
        // What is composed in an open field does not push the text beside it (ADR 0384).
        let field = window.rows(&display).open().map(OpenLines::columns);
        let shown = (preedit.as_ref().or(preview.as_ref())).filter(|_| field.is_none());
        if answer {
            sideways::back_to_the_end(window, &display, shown);
        }
        follow_in(window, (&display, heights), shown);
        while window.realize_view(&display) {
            follow_in(window, (&display, heights), shown);
        }
        window.set_size(size);
        if let Some(field) = field {
            // Sideways it goes by the field and not by the cursor's column in the row, where the field is cut:
            // as little as shows all of its width, if the window has room for it.
            let scroll = window.scroll();
            let least = field.end.saturating_sub(size.columns).min(field.start);
            let left = (before.0.left).clamp(least, field.start.max(least));
            window.set_scroll(Scroll { left, ..scroll });
        }
        let moved = (window.scroll(), window.vscroll()) != before;
        if preedit.is_some() {
            self.preedit = preedit;
        }
        moved
    }

    /// Puts back the selected window's cursors and view, saved together as a
    /// state handoff does, then scrolls as little as shows its primary cursor.
    pub fn restore_positions(&mut self, selections: SelectionSet, scroll: Scroll) {
        // The tiled window, also beneath a prompt, whose own window shows only its buffer.
        self.restore_positions_in(self.tiled_id(), selections, scroll);
    }

    /// [`Editor::restore_positions`] for the tiled window `id`, selected or not, as a restart
    /// puts back each window's (ADR 0112), or for the buffer float's while it shows a terminal's
    /// copy or text to read (ADR 0268). Does nothing for any other window.
    pub fn restore_positions_in(&mut self, id: WindowId, selections: SelectionSet, scroll: Scroll) {
        let text_float = self.text_float() == Some(id);
        let Some(index) = (self.window_index(id)).filter(|&i| i < self.tiled_count() || text_float)
        else {
            return;
        };
        // Against the gutter the text loaded so far needs (ADR 0097).
        self.fit_gutter();
        self.sync_wrap(index);
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        window.restore_positions(selections, scroll, &display);
        self.follow_window(index);
    }

    /// The tiled window `id`, selected or not, to change, and the buffer it shows, as
    /// `end-of-buffer-other-window` moves the next one's cursors (ADR 0190). It follows its
    /// primary cursor after the command, as a window an edit moved does ([`Editor::follow_cursor`]).
    /// `None` for a window that is not tiled.
    pub fn window_mut_of(&mut self, id: WindowId) -> Option<(&mut Window, &Buffer)> {
        let index = self.tiled_window_index(id)?;
        if index != self.selected && !self.moved_windows.contains(&id) {
            self.moved_windows.push(id);
        }
        Some(self.window_mut(index))
    }
}

/// Scrolls `window` by the fewest rows and columns that show its primary cursor, its box
/// pushed by `preedit` (ADR 0069). While wrapped, rows are view rows and the left column 0; a
/// window too narrow to wrap scrolls sideways as one that does not wrap (ADR 0104). Where its
/// rows have blocks or scaled lines among them, `heights` weighs them, and the view moves by
/// the fewest pixels; sideways, a scaled line's row holds fewer of its wider cells (ADR 0246).
pub(super) fn follow_in(
    window: &mut Window,
    (display, heights): (&DisplaySnapshot, RowHeights),
    preedit: Option<&Preedit>,
) {
    let point = window.cursor_point(display);
    let (cursor, cells) = motion::cursor_box(display, point, preedit);
    // A preview shorter than the text it is drawn over has its box before the cursor's place.
    let start = cursor.column.min(point.column);
    let span = cursor.column.max(point.column) - start + cells;
    let rows = window.rows(display);
    let blocks = rows.has_tall_rows();
    let mut size = window.size();
    if display.line_scaled(point.row) {
        size.columns = heights.columns(size.columns).scaled.max(1);
    }
    let (point, cells) = if rows.wrapped() {
        // While composing, the caret's row as the preedit wraps (ADR 0104).
        let row = preedit
            .and_then(|preedit| window.caret_row(display, preedit))
            .unwrap_or_else(|| window.cursor_row(display));
        (DisplayPoint::new(row, 0), 1)
    } else {
        // Unwrapped, a view row is a line, but where blocks' rows come between (ADR 0250), or those of an
        // open field (ADR 0384).
        let row = match blocks || rows.open().is_some() {
            true => window.cursor_row(display),
            false => point.row,
        };
        if span <= size.columns {
            (DisplayPoint::new(row, start), span)
        } else {
            (DisplayPoint::new(row, cursor.column), cells)
        }
    };
    let top = ViewTop {
        row: window.top_row(display),
        left: window.scroll().left,
    };
    if blocks {
        // Sideways by columns, as rows of one height; up and down by pixels.
        let across = DisplayPoint::new(top.row, point.column);
        let left = window::follow(top, size, across, cells).left;
        if left != top.left {
            window.set_scroll(Scroll {
                left,
                ..window.scroll()
            });
        }
        scroll::follow_px(window, display, heights, point.row);
        return;
    }
    let next = window::follow(top, size, point, cells);
    if next != top {
        window.set_view_top(next, display);
    }
}
