//! Tests of a scaled line's row in a layout (ADR 0246): its columns in its own wider cells from
//! the region's left edge, its glyphs on the scaled font's baseline over the row's pixels, the
//! frame's cells on it, and a base glyph beside it, a gutter's number, on the same baseline. A
//! layout given a scaled line's cells draws a base row as before.
//!
//! Must not depend on: `scene`, `paint` or a font backend.

use oso_core::frame::CellRect;
use oso_core::window::ViewTop;
use oso_platform::text::{CellMetrics, FontId, GlyphFormat, GlyphId, GlyphKey};

use crate::atlas::AtlasGlyph;
use crate::grid::PlacedGlyph;
use crate::pane::Face;
use crate::text::Layout;
use crate::theme::Theme;

/// The base cells, 10 × 20 px, and a scaled line's, 12 × 24 px, as a font 1.2 times as large.
const BASE: CellMetrics = CellMetrics {
    width: 10.0,
    height: 20.0,
    ascent: 16.0,
    descent: 4.0,
    above: 0.0,
    below: 0.0,
};
const SCALED: CellMetrics = CellMetrics {
    width: 12.0,
    height: 24.0,
    ascent: 19.0,
    descent: 5.0,
    above: 0.0,
    below: 0.0,
};

/// A text area 20 cells wide from the frame's row 1 and column 2: its left edge is at x 28,
/// its top at y 28, on a grid from 8 px in.
fn layout() -> Layout {
    let region = CellRect {
        row: 1,
        column: 2,
        rows: 5,
        columns: 20,
    };
    Layout::new(BASE, region, ViewTop::default()).with_scaled(SCALED)
}

fn theme() -> Theme {
    crate::theme::themes()[0]
}

fn glyph(column: usize) -> PlacedGlyph {
    let key = GlyphKey {
        font: FontId(0),
        glyph: GlyphId(1),
    };
    PlacedGlyph {
        key: key.into(),
        column,
        cells: 1,
        offset: [0.0, 0.0],
        face: Face::Text,
    }
}

/// An 8 × 12 px bitmap from 1 px right of the pen, its top 12 px above the baseline.
fn entry() -> AtlasGlyph {
    AtlasGlyph {
        format: GlyphFormat::Coverage,
        uv: [0, 0],
        size: [8, 12],
        left: 1,
        top: 12,
    }
}

fn rect(layout: &Layout, column: usize, cells: usize) -> Option<[f32; 4]> {
    let rect = layout.display_cells(0, column, cells)?;
    Some([rect.x, rect.y, rect.width, rect.height])
}

#[test]
fn a_scaled_rows_columns_are_its_own_cells_from_the_regions_left_edge() {
    // A row 24 px tall, 20 px below the region's top, holding 16 of its cells.
    let scaled = layout().on_row(20, 24).scaled_across(16);
    assert_eq!(scaled.columns(), 0..16, "the row's own cells");
    assert_eq!(rect(&scaled, 3, 2), Some([64.0, 48.0, 24.0, 24.0]));
    // Indented by two of its cells, from column 5 of its line.
    let indented = scaled.indented(2).with_left(5);
    assert_eq!(rect(&indented, 7, 1), Some([76.0, 48.0, 12.0, 24.0]));
    assert_eq!(indented.columns(), 5..19);
    // The frame's cells on it count its cells from the region's left edge, as the core's.
    assert_eq!(indented.frame_cell(0, 7), [1, 2 + 2 + 2]);
}

#[test]
fn a_scaled_rows_glyph_sits_on_the_scaled_baseline_in_its_wider_cell() {
    let scaled = layout().on_row(20, 24).scaled_across(16);
    let quad = scaled.quad(0, &glyph(3), &entry(), &theme()).unwrap();
    // Cell 3 at x 64, the row's top at y 48, the scaled baseline 19 px down.
    assert_eq!(quad.position(), [65.0, 55.0]);
    assert_eq!(quad.size(), [8.0, 12.0]);
    // A bitmap as wide as a base cell and more stays whole in the wider cell.
    let wide = AtlasGlyph {
        size: [11, 12],
        ..entry()
    };
    let quad = scaled.quad(0, &glyph(3), &wide, &theme()).unwrap();
    assert_eq!(quad.size(), [11.0, 12.0]);
}

#[test]
fn a_layout_given_a_scaled_lines_cells_draws_a_base_row_as_before() {
    let region = CellRect {
        row: 1,
        column: 2,
        rows: 5,
        columns: 20,
    };
    let plain = Layout::new(BASE, region, ViewTop::default()).on_row(20, 20);
    let given = layout().on_row(20, 20);
    assert_eq!(rect(&given, 3, 2), rect(&plain, 3, 2));
    assert_eq!(rect(&given, 3, 2), Some([58.0, 48.0, 20.0, 20.0]));
    assert_eq!(
        given.quad(0, &glyph(3), &entry(), &theme()),
        plain.quad(0, &glyph(3), &entry(), &theme())
    );
    assert_eq!(given.columns(), plain.columns());
}

#[test]
fn a_base_glyph_beside_a_scaled_row_sits_on_its_baseline_in_base_cells() {
    let scaled = layout().on_row(20, 24).scaled_across(16);
    let text = scaled.quad(0, &glyph(3), &entry(), &theme()).unwrap();
    // A gutter's number on the same row: base cells across, the scaled row's baseline.
    let gutter = layout().on_row(20, 24).on_scaled_baseline();
    let number = gutter.quad(0, &glyph(3), &entry(), &theme()).unwrap();
    assert_eq!(number.position(), [59.0, 55.0]);
    assert_eq!(number.position()[1], text.position()[1], "one baseline");
    assert_eq!(rect(&gutter, 3, 1), Some([58.0, 48.0, 10.0, 24.0]));
}

#[test]
fn the_frames_cells_on_a_scaled_row_are_its_cells_across_the_region() {
    let cells = CellRect {
        row: 2,
        column: 2 + 3,
        rows: 1,
        columns: 2,
    };
    let l = layout();
    // From the region's left edge at x 28, three of its 12 px cells in.
    assert_eq!(l.cells_across(cells, Some(SCALED)), (64.0, 24.0));
    // A base row's are the grid's, as they always were.
    assert_eq!(l.cells_across(cells, None), (58.0, 20.0));
    let [x, _] = l.grid.cell(2, 5);
    assert_eq!(l.cells_across(cells, None).0, x);
}
