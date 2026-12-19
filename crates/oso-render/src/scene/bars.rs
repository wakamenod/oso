//! The bar at the left of a message's rows in a native session's transcript (ADR 0327): 3 points
//! wide, in its mark's foreground, drawn in the place of the mark that its line starts with.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - A pane gives a message's bar as one of its fills, in a mark's face ([`MARKS`]), over the cells
//!   its line's start takes. No glyph that starts in them is drawn.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelRect};
use oso_platform::text::CellMetrics;

use super::Draws;
use crate::pane::Face;

/// The faces whose fills are bars: what the person's and another's message starts with.
const MARKS: [Face; 2] = [Face::SessionPromptMark, Face::SessionBriefMark];

/// How wide a bar is, in points.
const WIDTH: f32 = 3.0;

/// Whether a fill in `face` is a bar.
pub(super) fn is_bar(face: Face) -> bool {
    MARKS.contains(&face)
}

/// The frame's columns of `row` that the bars among `fills` take: none with no bar there.
pub(super) fn on(fills: &[(Face, &[CellRect])], row: i64) -> Range<i64> {
    let signed = |cells: usize| i64::try_from(cells).unwrap_or(i64::MAX);
    (fills.iter().filter(|(face, _)| is_bar(*face)))
        .flat_map(|(_, cells)| cells.iter())
        .find(|cells| (signed(cells.row)..signed(cells.row + cells.rows)).contains(&row))
        .map_or(0..0, |cells| {
            signed(cells.column)..signed(cells.column + cells.columns)
        })
}

impl Draws {
    /// Draws the bar of `face` at the left of `rect`, if it shows and there is room.
    pub(super) fn bar(&mut self, rect: Option<PixelRect>, face: Face, metrics: CellMetrics) {
        let wide = (WIDTH * metrics.point()).round().max(1.0);
        let bar = rect.map(|rect| PixelRect {
            width: wide.min(rect.width),
            ..rect
        });
        self.fill_color(bar, self.theme.foreground(face));
    }
}

#[cfg(test)]
mod tests;
