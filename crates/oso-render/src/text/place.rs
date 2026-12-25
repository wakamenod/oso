//! Where a row of a pane's text stands in its region: the column of its line at the region's
//! left edge, how far in its text starts, between which lines of the pane's it is drawn, and
//! its pixel top and height, as its screen places it (ADR 0246).
//!
//! Must not depend on: what a row holds, or glyphs.
//!
//! - A scaled line's row (ADR 0246) is drawn in its own cells: wider and taller, with the scaled
//!   font's baseline and bands. Its columns, the frame's cells on it among them, count those
//!   cells from the region's left edge, as `oso_core::frame` gives them there, so a column's
//!   `x` is that edge's plus its cells' widths. A base row keeps the grid's `x`, the same pixels.
//! - Rows that are no buffer's beside a scaled row, as a gutter's, keep the base font and
//!   cells, on the scaled row's baseline, as the author's Emacs draws a line number.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelGrid, PixelRect};
use oso_core::window::{Screen, ScreenRow, ViewTop};
use oso_platform::text::CellMetrics;

use super::Layout;

/// Where a scaled line's row counts its columns from (ADR 0246): the pixel `x` of the region's
/// left edge and the region's column when it was placed, and the width of its cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Across {
    x: f32,
    column: usize,
    width: f32,
}

impl Layout {
    /// The same with a scaled line's cells `scaled`, as the scaled font's text system gives
    /// them, for the rows of its screen that are scaled (ADR 0246).
    pub(crate) fn with_scaled(self, scaled: CellMetrics) -> Self {
        Self {
            scaled: Some(scaled),
            ..self
        }
    }

    /// A scaled line's cells, the base's if it was given none.
    fn scaled_cells(&self) -> CellMetrics {
        self.scaled.unwrap_or(self.metrics)
    }

    /// A scaled line's cells, if it was given them and `screen`'s row `index` from the region's
    /// top is a scaled line's.
    fn scaled_on(&self, screen: Option<&Screen>, index: usize) -> Option<CellMetrics> {
        let scaled =
            screen.is_some_and(|screen| screen.rows().get(index).is_some_and(|row| row.scaled));
        self.scaled.filter(|_| scaled)
    }

    /// Columns from the region's left edge, each `width` pixels wide.
    fn across(&self, width: f32) -> Across {
        Across {
            x: self.region_corner()[0],
            column: self.region.column,
            width,
        }
    }

    /// The same placed on a scaled line's row, `columns` of its cells across the region from
    /// its left edge: its glyphs on the scaled font's baseline and bands, each column `x` a
    /// scaled cell's width further along (ADR 0246). Place it before indenting it, so that an
    /// indent counts the row's cells.
    pub(crate) fn scaled_across(self, columns: usize) -> Self {
        let scaled = self.scaled_cells();
        Self {
            metrics: scaled,
            region: CellRect {
                columns,
                ..self.region
            },
            across: Some(self.across(scaled.width)),
            ..self
        }
    }

    /// The same with its glyphs, at the base size, on a scaled line's baseline: what is drawn
    /// beside or over such a row in the base font, as a gutter's line number (ADR 0246).
    pub(crate) fn on_scaled_baseline(self) -> Self {
        let metrics = CellMetrics {
            ascent: self.scaled_cells().ascent,
            ..self.metrics
        };
        Self { metrics, ..self }
    }

    /// The pixel `x` and width of the frame's `cells` on a row, in `scaled`, a scaled line's
    /// cells, if given, as `oso_core::frame` counts them there from the region's left edge
    /// (ADR 0246).
    fn cells_across(&self, cells: CellRect, scaled: Option<CellMetrics>) -> (f32, f32) {
        let Some(CellMetrics { width, .. }) = scaled else {
            let [x, _] = (self.grid).cell(self.region.row as i64, cells.column as i64);
            return (x, cells.columns as f32 * self.metrics.width);
        };
        let [left, _] = self.region_corner();
        let from = cells.column as i64 - self.region.column as i64;
        (left + from as f32 * width, cells.columns as f32 * width)
    }

    /// The pixels of the region's top-left corner, on the grid.
    fn region_corner(&self) -> [f32; 2] {
        (self.grid).cell(self.region.row as i64, self.region.column as i64)
    }

    /// The same for a row `top` pixels below the region's top and `height` tall, as a screen
    /// row's [`top`](oso_core::window::ScreenRow::top) less the screen's
    /// [`vscroll`](Screen::vscroll) and its height place it: its cells are there whatever its
    /// index. A row above the region's top, a tall one's, is cut by the clip.
    pub(crate) fn on_row(self, top: i64, height: u32) -> Self {
        let [_, region_top] = self.grid.cell(self.region.row as i64, 0);
        Self {
            placed: Some([region_top + top as f32, height as f32]),
            ..self
        }
    }

    /// [`Layout::on_row`] for `screen`'s row `row`, in a scaled line's cells if it is one's
    /// (ADR 0246). Place it before indenting it.
    pub(crate) fn on_screen_row(self, screen: &Screen, row: &ScreenRow) -> Self {
        let placed = self.on_row(i64::from(row.top) - i64::from(screen.vscroll()), row.height);
        match row.scaled {
            true => placed.scaled_across(screen.row_columns(row)),
            false => placed,
        }
    }

    /// [`Layout::on_row`] for row `index` from the region's top as `screen` places it, a row past
    /// its last a row of text's height below it; the same with no screen, on the grid. On a
    /// scaled line's row, its glyphs keep the base size on that row's baseline (ADR 0246).
    pub(crate) fn on_index(self, screen: Option<&Screen>, index: usize) -> Self {
        let placed = screen.and_then(|screen| screen.span_px(index..index.saturating_add(1)));
        let layout = match placed {
            Some((top, height)) => self.on_row(top, height),
            None => return self,
        };
        match self.scaled_on(screen, index) {
            Some(_) => layout.on_scaled_baseline(),
            None => layout,
        }
    }

    /// [`Layout::on_index`], with its columns in a scaled line's cells on such a row, as the
    /// frame's cells there count them, though its glyphs keep the base size: a jump's label
    /// over a scaled row (ADR 0246).
    pub(crate) fn on_index_cells(self, screen: Option<&Screen>, index: usize) -> Self {
        let layout = self.on_index(screen, index);
        match self.scaled_on(screen, index) {
            Some(scaled) => Self {
                across: Some(self.across(scaled.width)),
                ..layout
            },
            None => layout,
        }
    }

    /// The pixels of the frame's `cells`, cut to the pane: their columns on the grid and their
    /// rows where `screen` places its rows of the same index from the region's top (ADR 0246),
    /// as a window's fills, marks, cursor boxes and labels take them; with no screen, or for
    /// cells above the region, on the grid. On a scaled line's row their columns are its cells.
    pub(crate) fn cells_px(&self, screen: Option<&Screen>, cells: CellRect) -> Option<PixelRect> {
        let (Some(screen), Some(first)) = (screen, cells.row.checked_sub(self.region.row)) else {
            return self.frame_cells(cells);
        };
        let (top, height) = screen.span_px(first..first.saturating_add(cells.rows))?;
        let [_, region_top] = self.region_corner();
        let (x, width) = self.cells_across(cells, self.scaled_on(Some(screen), first));
        self.clip(PixelRect {
            x,
            y: region_top + top as f32,
            width,
            height: height as f32,
        })
    }

    /// The same with the frame's cell `(0, 0)` at `origin` on the surface, the grid of the
    /// window it is in under cards (ADR 0298); as it is with none, on the one grid.
    pub(crate) fn at(self, origin: Option<[u32; 2]>) -> Self {
        let Some(origin) = origin else {
            return self;
        };
        let grid = self.grid.with_origin(origin);
        Self {
            grid,
            clip: grid.rect(self.region),
            ..self
        }
    }

    /// The layout of lines in cells of `metrics`, the scaled font's, from the top left of `rect`
    /// and cut to it (ADR 0301, as amended), but for the bands of its first and last row.
    pub(crate) fn boxed(metrics: CellMetrics, rect: PixelRect) -> Self {
        let whole = |px: f32| px.round().max(0.0) as u32;
        let grid = PixelGrid::new(metrics.width, metrics.height)
            .with_origin([whole(rect.x), whole(rect.y)]);
        let region = CellRect {
            row: 0,
            column: 0,
            rows: (rect.height / metrics.height).round() as usize,
            columns: (rect.width / metrics.width).round() as usize,
        };
        Self {
            grid,
            clip: rect,
            ..Self::new(metrics, region, ViewTop::default())
        }
    }

    /// What it is cut to: its cells, or its box.
    pub(crate) fn bounds(&self) -> PixelRect {
        self.clip
    }

    /// The same layout with its cells `down` pixels below the grid's, above if negative, its clip
    /// with them: a float at point off the grid (ADR 0246).
    pub(crate) fn moved(self, down: f32) -> Self {
        Self {
            grid: self.grid.moved(down),
            clip: PixelRect {
                y: self.clip.y + down,
                ..self.clip
            },
            ..self
        }
    }

    /// The pixels `screen`'s rows `rows` take across the region, as their tops and heights place
    /// them, cut to the screen's rows and to the pane: where a picture drawn over a block's rows
    /// goes (ADR 0231, step 8). `None` if none of them shows.
    pub(crate) fn rows_px(&self, screen: &Screen, rows: Range<usize>) -> Option<PixelRect> {
        let shown = screen.rows();
        let (first, last) = (
            shown.get(rows.start)?,
            shown.get(rows.end.min(shown.len()).checked_sub(1)?)?,
        );
        let bottom = last.top.checked_add(last.height)?;
        let top = i64::from(first.top) - i64::from(screen.vscroll());
        self.span_px(top, bottom.checked_sub(first.top)?)
    }

    /// The pixels across the region from `top` below its top, above it if negative, `height`
    /// tall, cut to the pane.
    pub(super) fn span_px(&self, top: i64, height: u32) -> Option<PixelRect> {
        let [x, y] = self
            .grid
            .cell(self.region.row as i64, self.region.column as i64);
        self.clip(PixelRect {
            x,
            y: y + top as f32,
            width: self.region.columns as f32 * self.metrics.width,
            height: height as f32,
        })
    }

    /// The width of a half-width cell in pixels.
    pub(crate) const fn cell_width(&self) -> f32 {
        self.metrics.width
    }

    /// The cells it draws in: a scaled line's once placed on one's row (ADR 0246), whose lines
    /// under and through text are as thick as its font's.
    pub(crate) const fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// The height of a row in pixels: its own once placed, else a cell's.
    pub(super) fn row_height(&self) -> f32 {
        self.placed
            .map_or(self.metrics.height, |[_, height]| height)
    }

    /// The top-left corner of the cell at display `row` and `column`, in pixels: on the row
    /// placed, if one is, in a scaled line's cells on one's. Cells left of or above the region
    /// get coordinates outside it, even negative ones.
    pub(super) fn display_cell(&self, row: usize, column: usize) -> [f32; 2] {
        let column = column as i64 - self.scroll.left as i64;
        let row = row as i64 - self.scroll.row as i64;
        let [x, y] = self.grid.cell(
            self.region.row as i64 + row,
            self.region.column as i64 + column,
        );
        let x = self.across.map_or(x, |across| {
            let cells = self.region.column as i64 - across.column as i64 + column;
            across.x + cells as f32 * across.width
        });
        [x, self.placed.map_or(y, |[top, _]| top)]
    }

    /// The frame's row and column of `column` on `row`, as fills and the cursor box count them.
    pub(crate) fn frame_cell(&self, row: usize, column: usize) -> [i64; 2] {
        [
            self.region.row as i64 + row as i64 - self.scroll.row as i64,
            self.region.column as i64 + column as i64 - self.scroll.left as i64,
        ]
    }

    /// The same with `left`, a column of a row's line, at the region's left edge: a view
    /// row's start, or the window's left column on a line that does not wrap.
    pub(crate) fn with_left(self, left: usize) -> Self {
        Self {
            scroll: ViewTop {
                left,
                ..self.scroll
            },
            ..self
        }
    }

    /// The same for a row whose text starts `cells` into the region, as one its line goes on in
    /// indented (ADR 0165).
    pub(crate) fn indented(self, cells: usize) -> Self {
        let cells = cells.min(self.region.columns);
        Self {
            region: CellRect {
                column: self.region.column + cells,
                columns: self.region.columns - cells,
                ..self.region
            },
            ..self
        }
    }

    /// The same cut to between lines `above` and `below` pixels thick along the region's edges,
    /// none where 0, with no band past one (ADR 0170).
    pub(crate) fn with_rules(self, above: f32, below: f32) -> Self {
        Self {
            clip: PixelRect {
                y: self.clip.y + above,
                height: (self.clip.height - above - below).max(0.0),
                ..self.clip
            },
            keeps_band_below: self.keeps_band_below && below == 0.0,
            ruled_above: above > 0.0,
            ..self
        }
    }
}

#[cfg(test)]
mod tests;
