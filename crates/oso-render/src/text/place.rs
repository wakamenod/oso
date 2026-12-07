//! Where a row of a pane's text stands in its region: the column of its line at the region's
//! left edge, how far in its text starts, between which lines of the pane's it is drawn, and
//! its pixel top and height, as its screen places it (ADR 0246).
//!
//! Must not depend on: what a row holds, or glyphs.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelRect};
use oso_core::window::{Screen, ScreenRow, ViewTop};

use super::Layout;

impl Layout {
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

    /// [`Layout::on_row`] for `screen`'s row `row`.
    pub(crate) fn on_screen_row(self, screen: &Screen, row: &ScreenRow) -> Self {
        self.on_row(i64::from(row.top) - i64::from(screen.vscroll()), row.height)
    }

    /// [`Layout::on_row`] for row `index` from the region's top as `screen` places it, a row past
    /// its last a row of text's height below it; the same with no screen, on the grid.
    pub(crate) fn on_index(self, screen: Option<&Screen>, index: usize) -> Self {
        let placed = screen.and_then(|screen| screen.span_px(index..index.saturating_add(1)));
        match placed {
            Some((top, height)) => self.on_row(top, height),
            None => self,
        }
    }

    /// The pixels of the frame's `cells`, cut to the pane: their columns on the grid and their
    /// rows where `screen` places its rows of the same index from the region's top (ADR 0246),
    /// as a window's fills, marks, cursor boxes and labels take them; with no screen, or for
    /// cells above the region, on the grid.
    pub(crate) fn cells_px(&self, screen: Option<&Screen>, cells: CellRect) -> Option<PixelRect> {
        let (Some(screen), Some(first)) = (screen, cells.row.checked_sub(self.region.row)) else {
            return self.frame_cells(cells);
        };
        let (top, height) = screen.span_px(first..first.saturating_add(cells.rows))?;
        let [x, region_top] = (self.grid).cell(self.region.row as i64, cells.column as i64);
        self.clip(PixelRect {
            x,
            y: region_top + top as f32,
            width: cells.columns as f32 * self.metrics.width,
            height: height as f32,
        })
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

    /// The height of a row in pixels: its own once placed, else a cell's.
    pub(super) fn row_height(&self) -> f32 {
        self.placed
            .map_or(self.metrics.height, |[_, height]| height)
    }

    /// The top-left corner of the cell at display `row` and `column`, in pixels: on the row
    /// placed, if one is. Cells left of or above the region get coordinates outside it, even
    /// negative ones.
    pub(super) fn display_cell(&self, row: usize, column: usize) -> [f32; 2] {
        let column = column as i64 - self.scroll.left as i64;
        let row = row as i64 - self.scroll.row as i64;
        let [x, y] = self.grid.cell(
            self.region.row as i64 + row,
            self.region.column as i64 + column,
        );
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
