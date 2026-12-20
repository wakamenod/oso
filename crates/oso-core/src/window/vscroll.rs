//! Scrolling over rows of mixed heights (ADR 0246, PR 3): the rules of `window.rs` in pixels,
//! for a window whose rows have blocks or scaled lines among them (its tall rows), and `vscroll`, how far into a unit taller
//! than the window its top is.
//!
//! Must not depend on: `editor`, `command` or anything that draws.
//!
//! - A **unit** is a row of text and the block below it, if it is its line's last row: what an
//!   Emacs image line is here. It is **tall** when it takes more pixels than the rows of the
//!   window the person sees: all of them, or those above what its composer's float keeps
//!   (ADR 0308, as amended), as a unit the float covers the end of scrolls like one that is too
//!   tall.
//! - A view's top is a row of text and a `vscroll` into its unit, non-zero only in a tall unit,
//!   or one of a transcript's, and less than its pixels, so that the rows after it may show below
//!   its end.
//! - In a native session's transcript a view's top may rest inside any unit with a block, one
//!   that fits too, so that a picture goes out of view a row at a time (ADR 0246, "A picture
//!   that fits, as amended"). There a cursor on its row of text goes to the row after the block
//!   once that row is scrolled into, as from any row the view leaves.
//! - Every command makes a pixel the window's top should be at, and [`PxRows::resolve`] makes it
//!   a top: in a tall unit exactly there; else a unit's top, whole, as Emacs scrolls a line with
//!   `pixel-scroll` off, and a block the view would stop in goes past when the view moves down,
//!   and to its line when it moves up (ADR 0250).
//! - A buffer with no blocks and no scaled lines never comes here: the row rules count it as
//!   before.

use super::{CONTEXT_LINES, Recenter, Rows};
use crate::display_map::wrap_map::RowHeights;
use crate::motion::Edge;

/// Where a view starts: its top row, a row of text, and how many pixels below that row's top the
/// window's top is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TopPx {
    pub(crate) row: usize,
    pub(crate) vscroll: u32,
}

impl TopPx {
    /// The top at row `row`'s top.
    pub(crate) fn at(row: usize) -> Self {
        Self { row, vscroll: 0 }
    }
}

/// A window's rows in pixels, in a window of `rows` base rows.
#[derive(Clone, Copy)]
pub(crate) struct PxRows<'a> {
    rows: Rows<'a>,
    heights: RowHeights,
    /// The window's rows, as its size counts them: base rows.
    size: usize,
    /// How many of them the person sees; a unit that takes more is tall.
    seen: usize,
}

impl<'a> PxRows<'a> {
    /// `rows` weighed by `heights`, in a window `size` base rows tall, all of them seen.
    pub(crate) fn new(rows: Rows<'a>, heights: RowHeights, size: usize) -> Self {
        let size = size.max(1);
        Self {
            rows,
            heights,
            size,
            seen: size,
        }
    }

    /// These, with at most `seen` of the window's rows seen.
    pub(crate) fn seen(self, seen: usize) -> Self {
        Self {
            seen: seen.clamp(1, self.size),
            ..self
        }
    }

    /// A base row's pixels.
    fn base(&self) -> usize {
        self.heights.base() as usize
    }

    /// The window's pixels.
    pub(crate) fn window(&self) -> usize {
        self.size.saturating_mul(self.base())
    }

    /// Whether a unit of `px` pixels is tall.
    fn is_tall(&self, px: usize) -> bool {
        px > self.seen.saturating_mul(self.base())
    }

    /// Whether a view's top may rest inside the unit of row of text `row`, `px` pixels tall: a
    /// tall one, or in a transcript any with a block.
    fn holds_top(&self, row: usize, px: usize) -> bool {
        self.is_tall(px) || self.rows.blocks_scrolled_into() && self.rows.block_below(row) > 0
    }

    /// The first row of text that shows from `at`, which a cursor above goes to: the top's, or
    /// past a unit that fits and is scrolled into, the one after its block if that shows whole.
    fn first_text(&self, at: TopPx) -> usize {
        let (top, bottom) = self.unit(at.row);
        if at.vscroll == 0 || self.is_tall(bottom - top) {
            return at.row;
        }
        let after = at.row + 1 + self.rows.block_below(at.row);
        let whole = after < self.rows.count() && self.bottom(after) <= self.px(at) + self.window();
        if whole { after } else { at.row }
    }

    /// The top of row `y`; past the last, their bottom.
    pub(crate) fn top(&self, y: usize) -> usize {
        self.rows.top(y, self.heights)
    }

    /// Row `y`'s bottom.
    fn bottom(&self, y: usize) -> usize {
        self.top(y + 1)
    }

    /// The pixels of the unit of row of text `row`: from its top to where the row after its
    /// block, if any, starts.
    fn unit(&self, row: usize) -> (usize, usize) {
        let after = row + 1 + self.rows.block_below(row);
        (self.top(row), self.top(after))
    }

    /// `at` as it may show: its `vscroll` only in a unit that holds a top, and less than the
    /// unit's pixels.
    pub(crate) fn valid(&self, at: TopPx) -> TopPx {
        if at.vscroll == 0 {
            return at;
        }
        let (top, bottom) = self.unit(at.row);
        let px = bottom - top;
        let vscroll = match self.holds_top(at.row, px) {
            true => (at.vscroll as usize).min(px - 1),
            false => 0,
        };
        TopPx {
            row: at.row,
            vscroll: u32::try_from(vscroll).unwrap_or(u32::MAX),
        }
    }

    /// The pixel the window's top is at, with `at`'s `vscroll` as it may show.
    pub(crate) fn px(&self, at: TopPx) -> usize {
        self.top(at.row) + self.valid(at).vscroll as usize
    }

    /// The top that puts the window's top at pixel `target`, or near it: in a unit that holds a
    /// top there; else the top of the unit it is in, or of the next one when moving `down` and
    /// the target is past the unit's top, and there is one.
    pub(crate) fn resolve(&self, target: usize, down: bool) -> TopPx {
        let target = target.min(self.rows.px_count(self.heights).saturating_sub(1));
        let (y, _) = self.rows.at_px(target, self.heights);
        let row = self.rows.text_row(y, false);
        let (top, bottom) = self.unit(row);
        if self.holds_top(row, bottom - top) {
            let vscroll = u32::try_from(target - top).unwrap_or(u32::MAX);
            return TopPx { row, vscroll };
        }
        let after = row + 1 + self.rows.block_below(row);
        if target > top && down && after < self.rows.count() {
            TopPx::at(after)
        } else {
            TopPx::at(row)
        }
    }

    /// The first row any pixel of which shows from `at`, how many pixels of it are above the
    /// window's top, and how many rows show, the last perhaps in part.
    pub(crate) fn shown(&self, at: TopPx) -> (usize, u32, usize) {
        let px = self.px(at);
        let (first, above) = self.rows.at_px(px, self.heights);
        let (last, _) = self.rows.at_px(px + self.window() - 1, self.heights);
        (first, above, last - first + 1)
    }

    /// The top after `C-v` (`forward`) or `M-v`: a window less [`CONTEXT_LINES`] base rows,
    /// at least one, as the row rules' screen.
    ///
    /// # Errors
    ///
    /// [`Edge::End`] when the top would go past the last row's top, or is there, or cannot go
    /// down: a block below the last line is no top's; [`Edge::Start`] when the window's top is
    /// the first pixel.
    pub(crate) fn screen(&self, at: TopPx, forward: bool) -> Result<TopPx, Edge> {
        let page = self
            .window()
            .saturating_sub(CONTEXT_LINES * self.base())
            .max(self.base());
        let px = self.px(at);
        if forward {
            let last = self.top(self.rows.count() - 1);
            match px.checked_add(page) {
                Some(target) if px < last && target <= last => self.down_to(px, target),
                _ => Err(Edge::End),
            }
        } else if px == 0 {
            Err(Edge::Start)
        } else {
            Ok(self.resolve(px.saturating_sub(page), false))
        }
    }

    /// The top that puts the window's top at pixel `target` going down from pixel `px`, as
    /// [`PxRows::resolve`] makes it.
    ///
    /// # Errors
    ///
    /// [`Edge::End`] when that top is not below `px`: `target` is in the block below the last
    /// line, which a top never rests in and has no row after it to go to (ADR 0250).
    fn down_to(&self, px: usize, target: usize) -> Result<TopPx, Edge> {
        let next = self.resolve(target, true);
        match self.px(next) > px {
            true => Ok(next),
            false => Err(Edge::End),
        }
    }

    /// The top after scrolling by `lines` rows as the screen counts them, each its own height,
    /// toward the end if positive, as `C-u N C-v` and `scroll-up-line` do.
    ///
    /// # Errors
    ///
    /// As [`PxRows::screen`]: past the last row going down, at the first pixel going up.
    pub(crate) fn lines(&self, at: TopPx, lines: isize) -> Result<TopPx, Edge> {
        let px = self.px(at);
        let (first, into) = self.rows.at_px(px, self.heights);
        let count = lines.unsigned_abs();
        if lines >= 0 {
            let last = self.rows.count() - 1;
            return match first.checked_add(count) {
                Some(next) if next <= last && first < last => match count {
                    0 => Ok(self.valid(at)),
                    _ => self.down_to(px, self.top(next)),
                },
                _ => Err(Edge::End),
            };
        }
        if px == 0 {
            return Err(Edge::Start);
        }
        // From a row the top is inside, its own top is the first line up.
        let back = if into > 0 { count - 1 } else { count };
        Ok(self.resolve(self.top(first.saturating_sub(back)), false))
    }

    /// The top after the wheel moved the view by `rows` base rows (down toward the end if
    /// positive). It stops at the first pixel, and going down stops once the last row's bottom
    /// is at the window's bottom, though a view already past that stays.
    pub(crate) fn wheel(&self, at: TopPx, rows: isize) -> TopPx {
        let px = self.px(at);
        let by = rows.unsigned_abs().saturating_mul(self.base());
        if rows < 0 {
            return self.resolve(px.saturating_sub(by), false);
        }
        let bottom = self.end_at_bottom().max(px);
        self.resolve(px.saturating_add(by).min(bottom), true)
    }

    /// The pixel the window's top is at with the last row's bottom at its bottom, or 0.
    fn end_at_bottom(&self) -> usize {
        self.rows
            .px_count(self.heights)
            .saturating_sub(self.window())
    }

    /// The top pulled back by at most `added` base rows, no further than puts the last row's
    /// bottom at the window's bottom, for a window that got taller (`fill_below_last_row`).
    pub(crate) fn pull_back(&self, at: TopPx, added: usize) -> TopPx {
        let px = self.px(at);
        let by = added.saturating_mul(self.base());
        let target = px.saturating_sub(by).max(self.end_at_bottom().min(px));
        match target == px {
            true => self.valid(at),
            false => self.resolve(target, false),
        }
    }

    /// The top that puts row of text `row` where `target` says, as `C-l` does: its top a number
    /// of base rows below the window's top, or its bottom above the window's bottom; snapped
    /// toward the row, so that it shows.
    pub(crate) fn recenter(&self, row: usize, target: Recenter) -> TopPx {
        let (top, base) = (self.top(row), self.base());
        let px = match target {
            Recenter::Middle => top.saturating_sub(self.size / 2 * base),
            Recenter::Line(line) if line >= 0 => {
                let line = line.unsigned_abs().min(self.size - 1);
                top.saturating_sub(line * base)
            }
            Recenter::Line(line) => {
                let below = (line.unsigned_abs() - 1).saturating_mul(base);
                let bottom = self.bottom(row).saturating_add(below);
                bottom.saturating_sub(self.window()).min(top)
            }
        };
        self.resolve(px, true)
    }

    /// The top that shows row of text `row`, from `at`, by as few pixels as possible, or `None`
    /// if it shows: all of it, or it is the top's row with a `vscroll` into its tall unit, as
    /// point stays on an Emacs image line scrolled into. In a unit that fits, only where no row
    /// of text below it shows: else a cursor moved there, and the row is shown.
    pub(crate) fn follow(&self, at: TopPx, row: usize) -> Option<TopPx> {
        let at = self.valid(at);
        if at.vscroll > 0 && row == at.row {
            return (self.first_text(at) != row).then(|| TopPx::at(row));
        }
        let px = self.px(at);
        let (top, bottom) = (self.top(row), self.bottom(row));
        if top < px {
            Some(TopPx::at(row))
        } else if bottom > px + self.window() {
            let next = self.resolve(bottom - self.window(), true);
            (next != at).then_some(next)
        } else {
            None
        }
    }

    /// The row a cursor on row of text `row` goes to so that it stays in the view from `at`, or
    /// `None` if it shows: above, to the first that does; below, to the last row of text that
    /// shows whole, or the top's row if none does.
    pub(crate) fn in_view(&self, at: TopPx, row: usize) -> Option<usize> {
        let at = self.valid(at);
        let first = self.first_text(at);
        if at.vscroll > 0 && row == at.row {
            return (first != row).then_some(first);
        }
        let px = self.px(at);
        let end = px + self.window();
        if self.top(row) < px {
            return Some(first);
        }
        if self.bottom(row) <= end {
            return None;
        }
        let (mut last, _) = self.rows.at_px(end - 1, self.heights);
        if self.bottom(last) > end && last > at.row {
            last -= 1;
        }
        Some(self.rows.text_row(last, false).max(at.row))
    }
}

#[cfg(test)]
#[path = "vscroll_tests.rs"]
mod tests;
