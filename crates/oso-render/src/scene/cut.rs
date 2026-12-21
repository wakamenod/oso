//! The marks of a text pane's row whose line is cut by its window's edges (ADR 0104, as
//! amended): `›` in the last cell of a row its line goes on past, and `‹` in the first cell of a
//! row whose text is all to the left of a window moved sideways, both in the wrap mark's face.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - No column is kept for a mark: it stands over the cell's character, which the row leaves
//!   out, and a wide character half under it with it. Where the cursor box is on that cell, its
//!   character shows and no mark does.
//! - A row is cut when its last grapheme ends past the edge. The row is shaped past the edge
//!   already, so that is one comparison. In a window moved sideways, a row with nothing in view
//!   and nothing shaped, as an empty line, asks its display line its width.
//! - A wrapped row draws `↩` and is never cut. A scaled line (ADR 0246) draws no mark, nor does
//!   a terminal, which is no text pane.
//! - A mark is only drawn: copying, search and what an agent reads of the screen see the text.

use std::ops::Range;

use oso_core::display_map::DisplaySnapshot;
use oso_core::frame::CellRect;
use oso_core::window::{Screen, ScreenRow};
use oso_platform::text::TextSystem;

use super::{Covered, Draws, GlyphSource, bars};
use crate::grid::PlacedGlyph;
use crate::pane::{Face, TextView};
use crate::rows::ShapedRow;
use crate::text::Layout;

/// The mark of a row its line goes on past, on the right.
pub(super) const ON: char = '\u{203a}';

/// The mark of a row whose text is all to the left of the window.
pub(super) const BACK: char = '\u{2039}';

/// A row's mark: its key, and the pane's column it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cut {
    pub(super) key: char,
    pub(super) column: usize,
}

impl Cut {
    /// The frame's columns it covers, in a pane from frame column `first`.
    pub(super) fn cells(self, first: usize) -> Range<i64> {
        let column = i64::try_from(first.saturating_add(self.column)).unwrap_or(i64::MAX);
        column..column.saturating_add(1)
    }
}

/// What a row knows of where it is: its screen row, the window's screen and display, and
/// whether it draws the wrap mark.
pub(super) type RowAt<'a> = (&'a ScreenRow, &'a Screen, &'a DisplaySnapshot, bool);

/// What covers the glyphs of the row `at` in `view`, on frame row `frame_row` of its pane's cells
/// `region`, with the cursor box `cursor`: its labels, a message's bar (ADR 0327) and its mark,
/// if its line is cut; and the mark.
pub(super) fn covered_and_cut<'a>(
    view: &TextView<'a>,
    at: RowAt<'_>,
    shaped: &ShapedRow,
    (region, frame_row): (CellRect, i64),
    cursor: Option<CellRect>,
) -> (Covered<'a>, Option<Cut>) {
    let bar = bars::on(view.fills, frame_row);
    let cut = cut_of(at, shaped, (region, frame_row), (cursor, &bar));
    let cells = cut.map_or(0..0, |cut| cut.cells(region.column));
    let covered = Covered::on(view.labels, frame_row).and(bar).and_cut(cells);
    (covered, cut)
}

/// The mark `row` draws in `region`, its pane's cells on frame row `frame_row`, if its line is
/// cut, unless the cursor box `cursor` or a message's bar `bar` is on the mark's cell.
fn cut_of(
    (row, screen, display, marked): RowAt<'_>,
    shaped: &ShapedRow,
    (region, frame_row): (CellRect, i64),
    (cursor, bar): (Option<CellRect>, &Range<i64>),
) -> Option<Cut> {
    if row.scaled || marked || region.columns == 0 {
        return None;
    }
    // The column of its line past its text shaped, which goes on past the window's edge and
    // may start left of the window's first column.
    let end = (shaped.graphemes().last())
        .map(|last| (shaped.base + last.column).saturating_add(last.cells as usize));
    let cut = if end.is_some_and(|end| end > screen.shown_end(row)) {
        Cut {
            key: ON,
            column: region.columns - 1,
        }
    } else if screen.left() > 0
        && end.is_none_or(|end| end <= screen.drawn(row).start)
        && (end.is_some() || display.row_cells(row.line) > row.column)
    {
        Cut {
            key: BACK,
            column: 0,
        }
    } else {
        return None;
    };
    let cells = cut.cells(region.column);
    let on = |columns: Range<i64>| columns.start < cells.end && cells.start < columns.end;
    let cursor = cursor.filter(|cursor| i64::try_from(cursor.row).ok() == Some(frame_row));
    let under_cursor = cursor.is_some_and(|cursor| {
        let column = i64::try_from(cursor.column).unwrap_or(i64::MAX);
        on(column..column.saturating_add(i64::try_from(cursor.columns).unwrap_or(i64::MAX)))
    });
    (!under_cursor && !on(bar.clone())).then_some(cut)
}

/// Draws `cut`, if any, on the row `at`, the `index`th shown in `layout`, in the wrap mark's
/// face, dimmed with its window.
pub(super) fn draw_cut<G: GlyphSource>(
    draws: &mut Draws,
    (layout, at, index): (&Layout, RowAt<'_>, usize),
    cut: Option<Cut>,
    system: &mut dyn TextSystem,
    glyphs: &mut G,
) {
    let Some(cut) = cut else {
        return;
    };
    let Some(placed) = draws.keys.get(system, cut.key) else {
        return;
    };
    // From the pane's left column, wherever the view is moved sideways.
    let on_row = layout.on_screen_row(at.1, at.0).with_left(0);
    for at in placed {
        if !draws.room_for_quad() {
            return;
        }
        let glyph = PlacedGlyph {
            column: cut.column,
            face: Face::WrapMark,
            ..draws.keys.glyph(at)
        };
        let Some(entry) = glyphs.get(system, glyph.key) else {
            continue;
        };
        if let Some(quad) = on_row.quad(index, &glyph, &entry, &draws.theme) {
            draws.push_quad(quad, Face::WrapMark);
        }
    }
}
