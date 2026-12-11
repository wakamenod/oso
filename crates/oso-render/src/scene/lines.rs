//! Panes of rows that are no buffer's (ADR 0061): their layout, and their rows, some of whose
//! marks are drawn as images (ADR 0231).
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use oso_core::window::Screen;
use oso_platform::text::{CellMetrics, TextSystem};

use super::bands::fill_bands;
use super::{Covered, Draws, GlyphSource, between};
use crate::pane::{Layer, Pane, Span};
use crate::rows::Rows;
use crate::text::Layout;

/// Rows of spans, and the marks among them drawn as images: each its row and its span's index,
/// in order, as [`MarkedLines::marks`](crate::MarkedLines::marks) names them.
pub(super) type Marked<'l, 'a> = (&'l [&'l [Span<'a>]], &'l [(usize, usize)]);

/// Draws `pane`'s rows that are no buffer's in its `unscrolled` layout: a modeline's or an echo
/// area's keeps the band above it; other panes keep what their `bands` say.
pub(super) fn draw_line_pane<G: GlyphSource>(
    draws: &mut Draws,
    (pane, unscrolled, metrics): (&Pane<'_>, &Layout, CellMetrics),
    lines: Marked<'_, '_>,
    (rows, system, glyphs): (&mut Rows, &mut dyn TextSystem, &mut G),
) {
    // A window's gutter shows as many rows as its screen (ADR 0246).
    let shown = (pane.rows.screen()).map_or(pane.region.rows, |screen| {
        screen.in_view(pane.region.rows).len()
    });
    let layout = if pane.layer == Layer::TILED && pane.region.rows == 1 {
        unscrolled.with_band_above()
    } else {
        unscrolled.with_bands(pane.bands)
    };
    let layout = between(layout, pane.rules, metrics);
    // A window's gutter, where its screen places its rows (ADR 0246).
    let on = (&layout, pane.rows.screen());
    draw_lines(draws, lines, on, shown, rows, system, glyphs);
}

/// Draws rows that are no buffer's, from the region's top row, with the marks `lines` names
/// drawn as images, each where `screen` places its row of the same index if given, at the base
/// size (ADR 0246).
pub(super) fn draw_lines<G: GlyphSource>(
    draws: &mut Draws,
    (lines, marks): Marked<'_, '_>,
    (layout, screen): (&Layout, Option<&Screen>),
    shown: usize,
    rows: &mut Rows,
    system: &mut dyn TextSystem,
    glyphs: &mut G,
) {
    rows.begin_lines();
    let end = layout.columns().end;
    for (row, spans) in lines.iter().enumerate().take(shown) {
        // This row's marks.
        let from = marks.partition_point(|&(at, _)| at < row);
        let to = from + marks[from..].partition_point(|&(at, _)| at == row);
        let shaped = rows.line(row, (spans, &marks[from..to]), end, system);
        let layout = &layout.on_index(screen, row);
        fill_bands(draws, layout, row, shaped);
        let looks = (None, Covered::NONE, None, None);
        if !draws.row((layout, row), shaped, looks, system, glyphs) {
            break;
        }
    }
    let shown = lines.len().min(shown);
    rows.evict(shown, 0..=shown.saturating_mul(2), None);
}

#[cfg(test)]
mod tests;
