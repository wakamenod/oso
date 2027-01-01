//! Where a window's view starts: moving its top, alone or with the cursors the view leaves
//! behind, and putting back a saved view (ADR 0040, ADR 0103). A top is never a block's row
//! (ADR 0250).
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use super::{PxRows, Rows, Scroll, TopPx, ViewTop, Window, follow, row_in_view};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::RowHeights;
use crate::motion;
use crate::selection::SelectionSet;

impl Window {
    /// Moves the view and leaves every cursor where it is, for following the
    /// cursor, for the sideways wheel and for a window that gets taller. Anything
    /// else that moves the view on its own uses [`Window::set_top`].
    pub(crate) fn set_scroll(&mut self, scroll: Scroll) {
        self.scroll = scroll;
    }

    /// Shows `top` as rows count them, its row's start at the top, and leaves every cursor
    /// where it is. A top on a block's row goes to the row of text after the block if the view
    /// moves down, and else to the block's line (ADR 0250). Returns whether the view moved.
    pub(crate) fn set_view_top(&mut self, top: ViewTop, display: &DisplaySnapshot) -> bool {
        let rows = self.rows(display);
        let was = rows.row_of(self.scroll.start);
        let row = match rows.has_blocks() {
            true => rows.text_row(top.row, top.row > was),
            false => top.row,
        };
        let row = rows.top_from(row, was);
        let scroll = Scroll {
            start: rows.start(row),
            left: if rows.wrapped() { 0 } else { top.left },
        };
        let moved = scroll != self.scroll || self.vscroll() > 0;
        self.scroll = scroll;
        self.vscroll = None;
        moved
    }

    /// Puts back cursors and a view that were saved together. The top stays within the
    /// buffer, which may have changed since. The cursor may end up out of view, and rows
    /// there may be provisional, so the editor follows it afterwards, which wraps them.
    pub(crate) fn restore_positions(
        &mut self,
        selections: SelectionSet,
        scroll: Scroll,
        display: &DisplaySnapshot,
    ) {
        self.selections = selections;
        self.vscroll = None;
        self.scroll = Scroll {
            start: scroll.start.min(display.len()),
            left: match &self.wrap {
                Some(wrap) if !wrap.is_unwrapped() => 0,
                _ => scroll.left,
            },
        };
    }

    /// Shows view rows from `top` on, or from the last row if that is past it, and
    /// moves every cursor the view left behind to the start of the nearest row in
    /// view, as Emacs does after `C-v`, `M-v` and the mouse wheel. The view follows
    /// the primary cursor sideways if it moved, so that it stays in view with
    /// `left` above 0. A cursor that did not move stays as it is, since the sideways
    /// wheel may have left it out of view on purpose. Returns whether the view moved.
    pub fn set_top(&mut self, top: usize, display: &DisplaySnapshot) -> bool {
        let rows = Rows::new(
            display,
            self.wrap.as_ref().map(|wrap| (wrap, self.wrap_revision)),
        )
        .with_open(self.open_field.lines.as_ref());
        let row_count = rows.count();
        let was = rows.row_of(self.scroll.start);
        // Never on a block's row, which holds no text (ADR 0250).
        let top = rows.text_row(top.min(row_count.saturating_sub(1)), top > was);
        let top = rows.top_from(top, was);
        if top == was && self.vscroll() == 0 {
            return false;
        }
        self.scroll.start = rows.start(top);
        self.vscroll = None;
        let size = self.size;
        let primary = self.selections.primary().cursor;
        self.selections.update(|selection| {
            let row = rows.row_of(selection.cursor);
            if let Some(row) = row_in_view(row, top, size, row_count) {
                // A block's row in view goes to its line's, which is in view too.
                selection.move_to(rows.start(rows.text_row(row, false)));
            }
            Ok::<(), ()>(())
        });
        if self.selections.primary().cursor != primary && !rows.wrapped() {
            let point = self.cursor_point(display);
            let cells = motion::cursor_cells(display, point);
            let next = follow(self.view_top(display), size, point, cells);
            self.scroll.left = next.left;
        }
        true
    }
}

/// The view in pixels (ADR 0246, PR 3), for a window whose rows have blocks among them.
impl Window {
    /// How many pixels below its top row's top its view starts, in a unit of rows taller than
    /// the rows of it the person sees (ADR 0246); 0 for any other top.
    pub fn vscroll(&self) -> u32 {
        match self.vscroll {
            Some((start, px)) if start == self.scroll.start => px,
            _ => 0,
        }
    }

    /// Its rows over `display` weighed by `heights`, in its window's pixels.
    pub(crate) fn px_rows<'a>(
        &'a self,
        display: &'a DisplaySnapshot,
        heights: RowHeights,
    ) -> PxRows<'a> {
        PxRows::new(self.rows(display), heights, self.size.rows).seen(self.seen)
    }

    /// Where its view starts, its `vscroll` as it may show.
    pub(crate) fn top_px(&self, display: &DisplaySnapshot, heights: RowHeights) -> TopPx {
        let top = TopPx {
            row: self.top_row(display),
            vscroll: self.vscroll(),
        };
        self.px_rows(display, heights).valid(top)
    }

    /// The first row any pixel of which shows, and how many show: the window's size of rows
    /// from its top, or, where its rows have blocks among them, as many as its pixels hold.
    pub(crate) fn shown_rows(
        &self,
        display: &DisplaySnapshot,
        heights: RowHeights,
    ) -> (usize, usize) {
        let rows = self.rows(display);
        if !rows.has_tall_rows() {
            return (rows.row_of(self.scroll.start), self.size.rows);
        }
        let (first, _, count) = self
            .px_rows(display, heights)
            .shown(self.top_px(display, heights));
        (first, count)
    }

    /// How many of its rows, a block's among them, are past the first `rows` rows of its size, by
    /// the pixels those take: one they show in part is past them.
    pub(crate) fn rows_past(
        &self,
        display: &DisplaySnapshot,
        heights: RowHeights,
        rows: usize,
    ) -> usize {
        let all = self.rows(display);
        let past = if all.has_tall_rows() {
            let px = self.px_rows(display, heights);
            let end = px.px(self.top_px(display, heights)) + rows * heights.base() as usize;
            if end >= all.px_count(heights) {
                return 0;
            }
            all.at_px(end, heights).0
        } else {
            all.row_of(self.scroll.start) + rows
        };
        all.count().saturating_sub(past)
    }

    /// Shows from `at` and leaves every cursor where it is. Returns whether the view moved.
    pub(crate) fn set_view_px(&mut self, at: TopPx, display: &DisplaySnapshot) -> bool {
        let before = (self.scroll, self.vscroll());
        let rows = self.rows(display);
        let row = rows.top_from(at.row, rows.row_of(self.scroll.start));
        self.scroll.start = rows.start(row);
        self.vscroll = (at.vscroll > 0).then_some((self.scroll.start, at.vscroll));
        (self.scroll, self.vscroll()) != before
    }

    /// Shows from `at`, and moves every cursor the view left behind to the nearest row of text
    /// in view, as [`Window::set_top`] does by rows. Returns whether the view moved.
    pub(crate) fn set_top_px(
        &mut self,
        at: TopPx,
        display: &DisplaySnapshot,
        heights: RowHeights,
    ) -> bool {
        if !self.set_view_px(at, display) {
            return false;
        }
        let rows = Rows::new(
            display,
            self.wrap.as_ref().map(|wrap| (wrap, self.wrap_revision)),
        )
        .with_open(self.open_field.lines.as_ref());
        let px = PxRows::new(rows, heights, self.size.rows).seen(self.seen);
        let primary = self.selections.primary().cursor;
        self.selections.update(|selection| {
            if let Some(row) = px.in_view(at, rows.row_of(selection.cursor)) {
                selection.move_to(rows.start(row));
            }
            Ok::<(), ()>(())
        });
        if self.selections.primary().cursor != primary && !rows.wrapped() {
            let point = self.cursor_point(display);
            let cells = motion::cursor_cells(display, point);
            let next = follow(self.view_top(display), self.size, point, cells);
            self.scroll.left = next.left;
        }
        true
    }
}
