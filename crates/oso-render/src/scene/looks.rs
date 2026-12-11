//! A terminal's copy's looks in a text pane (ADR 0268, step 2): its cells' backgrounds, behind
//! the theme's fills, its underlines and strikes over those fills and behind the glyphs, and its
//! text's colours, as a terminal's grid draws them (ADR 0120).
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - The region, isearch's matches and the flash draw over a look's background, and the text on
//!   them, as under the cursor box, keeps the theme's colours, so they read as they do anywhere.
//! - A glyph of a hidden look is not drawn; bold and italic are drawn regular, as in the grid.

use std::ops::Range;

use oso_core::frame::CellRect;
use oso_platform::text::CellMetrics;

use super::Draws;
use super::boxes::{line_width, through};
use super::highlight::RowCells;
use crate::cells::{Ink, ink};
use crate::pane::{GridCell, GridStyle, TextView};
use crate::text::Layout;

/// Fills the backgrounds of `view`'s looks, in `layout`.
pub(super) fn fill_look_backgrounds(draws: &mut Draws, view: &TextView<'_>, layout: &Layout) {
    for (cells, look) in view.looks {
        if let Some(bg) = ink(look, &draws.theme, &draws.decode).bg {
            draws.fill_color(layout.cells_px(Some(view.screen), *cells), bg);
        }
    }
}

/// Draws the underlines and strikes of `view`'s looks, in `layout`, a line as thick as the
/// pane's font's.
pub(super) fn draw_look_lines(
    draws: &mut Draws,
    view: &TextView<'_>,
    layout: &Layout,
    metrics: CellMetrics,
) {
    let line = line_width(metrics);
    for (cells, look) in view.looks {
        let style = look.style;
        let (single, double) = (GridStyle::UNDERLINE, GridStyle::DOUBLE_UNDERLINE);
        let under_once = style.contains(single) || style.contains(double);
        if !under_once && !style.contains(GridStyle::STRIKE) {
            continue;
        }
        let Some(rect) = layout.cells_px(Some(view.screen), *cells) else {
            continue;
        };
        let ink = ink(look, &draws.theme, &draws.decode);
        let under = |up: f32| oso_core::frame::PixelRect {
            y: rect.y + rect.height - up - line,
            height: line,
            ..rect
        };
        if under_once {
            draws.fill_color(Some(under(0.0)), ink.underline);
        }
        if style.contains(double) {
            draws.fill_color(Some(under(2.0 * line)), ink.underline);
        }
        if style.contains(GridStyle::STRIKE) {
            draws.fill_color(Some(through(rect, line)), ink.fg);
        }
    }
}

/// The looks of one frame row of a text pane, for its glyphs, asked in rising columns.
pub(super) struct Tint<'a> {
    looks: &'a [(CellRect, GridCell)],
    plain: RowCells<'a>,
    cursor: Option<Range<i64>>,
}

impl<'a> Tint<'a> {
    /// The looks of `view` on the frame's `row`, but in `plain`'s cells and the `cursor` box's.
    pub(super) fn on(
        view: &TextView<'a>,
        row: i64,
        plain: RowCells<'a>,
        cursor: Option<CellRect>,
    ) -> Option<Self> {
        let at = |cells: &CellRect| cells.row as i64;
        let start = view.looks.partition_point(|(cells, _)| at(cells) < row);
        let end = view.looks.partition_point(|(cells, _)| at(cells) <= row);
        let cursor = cursor
            .filter(|cells| cells.row as i64 == row)
            .map(|cells| cells.column as i64..(cells.column + cells.columns) as i64);
        (start < end).then(|| Tint {
            looks: &view.looks[start..end],
            plain,
            cursor,
        })
    }

    /// What a glyph in the frame's columns `cells` is drawn in: `None` to keep its face's
    /// colours, `Some(None)` to draw it not at all.
    pub(super) fn ink(&mut self, cells: &Range<i64>, draws: &Draws) -> Option<Option<Ink>> {
        let column = |cells: &CellRect| cells.column as i64..(cells.column + cells.columns) as i64;
        while let Some(((first, _), rest)) = self.looks.split_first()
            && column(first).end <= cells.start
        {
            self.looks = rest;
        }
        let (first, look) = self.looks.first()?;
        let on = column(first);
        let boxed = (self.cursor.as_ref())
            .is_some_and(|cursor| cursor.start < cells.end && cells.start < cursor.end);
        if on.start >= cells.end || boxed || self.plain.meets(cells) {
            return None;
        }
        if look.style.contains(GridStyle::HIDDEN) {
            return Some(None);
        }
        Some(Some(ink(look, &draws.theme, &draws.decode)))
    }
}

#[cfg(test)]
mod tests;
