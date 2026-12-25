//! Where the frame's cells are on the surface, in physical pixels.
//!
//! Must not depend on: windows or their layout; it knows cells and pixels.

use super::{CellRect, FrameSize};

// Top-left margin, in physical pixels, without cards (ADR 0298).
const MARGIN_X: f32 = 8.0;
const MARGIN_Y: f32 = 8.0;
/// A rectangle on the surface, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where the frame's cells are on the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelGrid {
    pub(super) origin: [f32; 2],
    pub(super) cell: [f32; 2],
    /// A cell of a line drawn at a scale (ADR 0246).
    pub(super) scaled: [f32; 2],
    /// The height of the font's own line, which a taller row does not change.
    pub(super) line: f32,
}

impl PixelGrid {
    /// The grid for cells of this size, in whole physical pixels, as
    /// `CellMetrics` gives them. A row count then survives the trip to pixels and
    /// back exactly.
    pub fn new(cell_width: f32, cell_height: f32) -> Self {
        Self {
            origin: [MARGIN_X, MARGIN_Y],
            cell: [cell_width, cell_height],
            scaled: [cell_width, cell_height],
            line: cell_height,
        }
    }

    /// The same grid with the font's own line `height` pixels high, less than a cell where the
    /// person's settings make a row taller; as high as a cell until it is given.
    pub fn with_line(self, height: f32) -> Self {
        Self {
            line: height,
            ..self
        }
    }

    /// The same grid with a line drawn at a scale in cells of this size, in whole physical
    /// pixels, as the scaled font's `CellMetrics` gives them (ADR 0246); as the frame's cells
    /// until it is given.
    pub fn with_scaled(self, cell_width: f32, cell_height: f32) -> Self {
        Self {
            scaled: [cell_width, cell_height],
            ..self
        }
    }

    /// How wide and tall a scaled line's cell is, in physical pixels (ADR 0246).
    pub fn scaled_cell(self) -> [f32; 2] {
        self.scaled
    }

    /// The same grid `down` physical pixels lower, above if negative: where a float at point
    /// whose row is off the grid draws its cells (ADR 0246).
    pub fn moved(self, down: f32) -> Self {
        Self {
            origin: [self.origin[0], self.origin[1] + down],
            ..self
        }
    }

    /// The whole cells a surface of `width` x `height` physical pixels holds.
    pub fn frame_size(self, width: u32, height: u32) -> FrameSize {
        FrameSize {
            rows: whole_cells(height, self.origin[1], self.cell[1]),
            columns: whole_cells(width, self.origin[0], self.cell[0]),
        }
    }

    /// The top-left corner of the cell at `row` and `column` of the frame, in
    /// physical pixels. A cell scrolled out above or to the left of the grid has
    /// a negative row or column.
    pub fn cell(self, row: i64, column: i64) -> [f32; 2] {
        [
            self.origin[0] + column as f32 * self.cell[0],
            self.origin[1] + row as f32 * self.cell[1],
        ]
    }

    /// The row and column of the cell that holds the physical pixel at `x` and `y`, as the
    /// inverse of [`PixelGrid::cell`], for the pointer (ADR 0112). `None` in the margins to the
    /// left and above the grid, and for a place that is not finite. A pixel past the frame's
    /// last whole cell gives a cell past the frame, which no region holds.
    pub fn cell_at(self, x: f64, y: f64) -> Option<(usize, usize)> {
        let along = |pixel: f64, axis: usize| {
            let cells = (pixel - f64::from(self.origin[axis])) / f64::from(self.cell[axis]);
            // Saturates at usize::MAX, which no frame reaches.
            (cells.is_finite() && cells >= 0.0).then_some(cells as usize)
        };
        Some((along(y, 1)?, along(x, 0)?))
    }

    /// How wide a cell is, in physical pixels.
    pub(crate) fn cell_width(self) -> f32 {
        self.cell[0]
    }

    /// Where `cells` are, in physical pixels.
    pub fn rect(self, cells: CellRect) -> PixelRect {
        let [x, y] = self.cell(cells.row as i64, cells.column as i64);
        PixelRect {
            x,
            y,
            width: cells.columns as f32 * self.cell[0],
            height: cells.rows as f32 * self.cell[1],
        }
    }
}

/// How many cells of `cell` pixels fit in `pixels` after `margin`.
fn whole_cells(pixels: u32, margin: f32, cell: f32) -> usize {
    if cell > 0.0 {
        ((pixels as f32 - margin).max(0.0) / cell) as usize
    } else {
        0
    }
}
