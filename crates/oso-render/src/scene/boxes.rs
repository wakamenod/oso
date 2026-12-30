//! The cursor boxes, outlines and thin lines a pane draws: the primary cursor's box, or a hollow
//! one's sides, the other cursors' outlines (ADR 0091), those of a snippet's stops (ADR 0379), a
//! masked prompt's cursor cell, the divider between side by side windows (ADR 0112), a strike's
//! line and the line under a link; and the panes that are shapes alone: a divider, an edge, a
//! pill, signs, icons or a rule.
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelRect};
use oso_core::window::Screen;
use oso_platform::text::CellMetrics;

use super::highlight::RowCells;
use super::image_pane::draw_icons;
use super::marks::{draw_dots, draw_signs};
use super::rules::draw_rule;
use super::text_pane::cursor_cells;
use super::{Draws, panel};
use crate::pane::{Face, Masked, Pane, PaneContent, TextView};
use crate::shape::MAX_ROUNDED;
use crate::text::Layout;

/// The line between side by side windows: one pixel, on a whole pixel, down the middle of
/// `region`'s column (ADR 0112).
pub(super) fn draw_divider(draws: &mut Draws, layout: &Layout, region: CellRect) {
    if let Some(rect) = layout.frame_cells(region) {
        let x = (rect.x + (rect.width - 1.0) / 2.0).round();
        let line = PixelRect {
            x,
            width: 1.0,
            ..rect
        };
        draws.fill(Some(line), Face::Divider);
    }
}

/// A card's edge around `region` in `face` (ADR 0298), while there is room for a rounded box.
pub(super) fn draw_edge(
    draws: &mut Draws,
    (layout, metrics): (&Layout, CellMetrics),
    pane: &Pane<'_>,
    face: Face,
) {
    let room = draws.rounded.len() < MAX_ROUNDED;
    // Under cards the edge is the padding outside the cells (ADR 0298).
    let [across, pad] = draws.placing.padding();
    let around = |rect: PixelRect| PixelRect {
        x: rect.x - across,
        y: rect.y - pad,
        width: rect.width + 2.0 * across,
        height: rect.height + 2.0 * pad,
    };
    let rect = match pane.rows.boxed() {
        // The card itself, whose header is higher than its row (ADR 0300, as amended).
        Some(_) => Some(layout.bounds()),
        None => layout.frame_cells(pane.region).map(around),
    };
    if let Some(rect) = rect.filter(|_| room) {
        let (colour, pt) = (draws.theme.foreground(face), metrics.point());
        // No wider than the padding: without a gap it reaches into the next card's, and no
        // further (ADR 0326).
        let most = if pad > 0.0 { pad } else { f32::INFINITY };
        let line = panel::edge_width(face, pt).min(most);
        draws.rounded.extend(panel::edge(rect, (colour, line), pt));
    }
}

/// Draws a header's pill over `pane`'s cells, or its box (ADR 0300), in `face`'s background.
pub(super) fn draw_pill(
    draws: &mut Draws,
    (layout, metrics): (&Layout, CellMetrics),
    pane: &Pane<'_>,
    face: Face,
) {
    let room = draws.rounded.len() < MAX_ROUNDED;
    let rect = match pane.rows.boxed() {
        Some(_) => Some(layout.bounds()),
        None => layout.frame_cells(pane.region),
    };
    if let Some(rect) = rect.filter(|_| room) {
        let fill = draws.theme.background(face);
        draws
            .rounded
            .extend(panel::pill(rect, fill, metrics.point()));
    }
}

/// A thin line's width in whole pixels, a point's.
pub(super) fn line_width(metrics: CellMetrics) -> f32 {
    metrics.point().round().max(1.0)
}

/// The four sides of `rect`, `width` thick, inside it.
pub(super) fn outline(rect: PixelRect, width: f32) -> [PixelRect; 4] {
    let width = width.min(rect.width / 2.0).min(rect.height / 2.0);
    [
        PixelRect {
            height: width,
            ..rect
        },
        PixelRect {
            y: rect.y + rect.height - width,
            height: width,
            ..rect
        },
        PixelRect { width, ..rect },
        PixelRect {
            x: rect.x + rect.width - width,
            width,
            ..rect
        },
    ]
}

/// Draws the outlines of `view`'s other cursors, over the glyphs and under the primary's
/// box (ADR 0091).
pub(super) fn outline_others(
    draws: &mut Draws,
    view: &TextView<'_>,
    layout: &Layout,
    metrics: CellMetrics,
) {
    let line = line_width(metrics);
    let screen = Some(view.screen);
    for rect in view
        .others
        .iter()
        .filter_map(|cells| layout.cells_px(screen, *cells))
    {
        for side in outline(rect, line) {
            draws.fill(Some(side), Face::SecondaryCursor);
        }
    }
}

/// Draws the outlines of the stops of `view` not yet reached, over the glyphs and under every
/// cursor (ADR 0379); an empty one's is three lines wide, over the edge its text would start at.
pub(super) fn outline_stops(
    draws: &mut Draws,
    view: &TextView<'_>,
    layout: &Layout,
    metrics: CellMetrics,
) {
    let line = line_width(metrics);
    let colour = draws.dimmed_foreground(Face::Field);
    for cells in view.sprites.stops {
        let shown = CellRect {
            columns: cells.columns.max(1),
            ..*cells
        };
        let Some(mut rect) = layout.cells_px(Some(view.screen), shown) else {
            continue;
        };
        if cells.columns == 0 {
            rect.x -= line;
            rect.width = 3.0 * line;
        }
        for side in outline(rect, line) {
            draws.fill_color(Some(side), colour);
        }
    }
}

/// Fills the cursor box over `cells`, or only its outline for a hollow one, on its row's pixels
/// as `screen` places it if given (ADR 0246).
pub(super) fn fill_cursor(
    draws: &mut Draws,
    (layout, screen): (&Layout, Option<&Screen>),
    cells: CellRect,
    hollow: bool,
    metrics: CellMetrics,
) {
    let Some(rect) = layout.cells_px(screen, cells) else {
        return;
    };
    if hollow {
        for side in outline(rect, line_width(metrics)) {
            draws.fill(Some(side), Face::Cursor);
        }
    } else {
        draws.fill(Some(rect), Face::Cursor);
    }
}

/// The cells of `pane`'s cursor box, if its content has one.
pub(super) fn pane_cursor(pane: &Pane<'_>) -> Option<CellRect> {
    match &pane.content {
        PaneContent::Text(view) => cursor_cells(view, pane.region),
        PaneContent::Masked(masked) => masked_cursor(masked, pane.region),
        PaneContent::Lines(_)
        | PaneContent::MarkedLines(_)
        | PaneContent::Divider
        | PaneContent::Edge(_)
        | PaneContent::Pill(_)
        | PaneContent::Grid(_)
        | PaneContent::Signs(_)
        | PaneContent::Dots { .. }
        | PaneContent::Rule { .. }
        | PaneContent::Image(_)
        | PaneContent::Device(_)
        | PaneContent::Icons(_) => None,
    }
}

/// The frame's cell under the cursor of `masked` in `region`, if it is in it.
pub(super) fn masked_cursor(masked: &Masked<'_>, region: CellRect) -> Option<CellRect> {
    (region.rows > 0 && masked.cursor < region.columns).then(|| CellRect {
        row: region.row,
        column: region.column + masked.cursor,
        rows: 1,
        columns: 1,
    })
}

/// A line `line` thick through the middle of `rect`, on a whole pixel: a strike, a terminal's
/// (ADR 0120) or deprecated code's (ADR 0138).
pub(super) fn through(rect: PixelRect, line: f32) -> PixelRect {
    PixelRect {
        y: (rect.y + (rect.height - line) / 2.0).round(),
        height: line,
        ..rect
    }
}

/// A line `height` thick under the text in `rect`, a row's cells of `metrics`, `up` pixels above
/// the bottom of the font's own line: as far from the baseline in a row of any height.
pub(super) fn line_under(
    rect: PixelRect,
    metrics: CellMetrics,
    [up, height]: [f32; 2],
) -> PixelRect {
    PixelRect {
        // Of what shows of the cells, as a ruled pane's text ends above its line.
        y: (rect.y + rect.height - metrics.below - up - height).max(rect.y),
        height,
        ..rect
    }
}

/// Where a row's line goes on its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// At the bottom of the font's own line, below what tells letters apart: a link's or Org's
    /// underline.
    Under,
    /// Through their middle, as a terminal's strike is: Org's `+struck+` (ADR 0228).
    Through,
}

/// Draws the lines `kind` puts on `runs` of view row `row`, each its first column and cells,
/// behind the glyphs: in `face`'s colour, or where a fill in `plain` is, in the text's, as the
/// glyphs are.
pub(super) fn row_lines(
    draws: &mut Draws,
    (layout, row): (&Layout, usize),
    runs: &[(usize, usize)],
    (mut plain, metrics): (RowCells<'_>, CellMetrics),
    (kind, own): (Line, Face),
) {
    let line = line_width(metrics);
    let mut draw = |columns: Range<usize>, face| {
        let rect = layout.display_cells(row, columns.start, columns.len());
        let rect = rect.map(|rect| match kind {
            Line::Under => line_under(rect, metrics, [0.0, line]),
            Line::Through => through(rect, line),
        });
        let ink = draws.theme.foreground(face);
        draws.fill_color(rect, ink);
    };
    for &(column, cells) in runs {
        let [_, first] = layout.frame_cell(row, column);
        let (mut start, mut face) = (0, own);
        for cell in 0..cells {
            let at = first + i64::try_from(cell).unwrap_or(i64::MAX);
            let now = if plain.meets(&(at..at + 1)) {
                Face::Text
            } else {
                own
            };
            if now != face {
                draw(column + start..column + cell, face);
                (start, face) = (cell, now);
            }
        }
        draw(column + start..column + cells, face);
    }
}

/// Draws a pane whose content has no text in `layout`: shapes, or a list's icons.
pub(super) fn draw_shapes(
    draws: &mut Draws,
    pane: &Pane<'_>,
    layout: &Layout,
    metrics: CellMetrics,
) {
    match pane.content {
        PaneContent::Divider => draw_divider(draws, layout, pane.region),
        PaneContent::Edge(face) => draw_edge(draws, (layout, metrics), pane, face),
        PaneContent::Pill(face) => draw_pill(draws, (layout, metrics), pane, face),
        PaneContent::Signs(signs) => {
            draw_signs(draws, signs, (layout, pane.rows.screen()), pane.region);
        }
        PaneContent::Dots { bars, dots } => {
            draw_signs(draws, bars, (layout, pane.rows.screen()), pane.region);
            let at = (pane.region, metrics);
            draw_dots(draws, dots, (layout, pane.rows.screen()), at);
        }
        PaneContent::Icons(icons) => draw_icons(draws, icons, layout, pane.region),
        PaneContent::Rule { ink, above, below } => {
            let faces = [above, ink, below];
            draw_rule(draws, (layout, pane.layer), pane.region, faces, metrics);
        }
        PaneContent::Text(_)
        | PaneContent::Lines(_)
        | PaneContent::MarkedLines(_)
        | PaneContent::Masked(_)
        | PaneContent::Grid(_)
        | PaneContent::Image(_)
        | PaneContent::Device(_) => {}
    }
}
