//! The layout of a frame into regions, and the cells a window's cursor box and
//! the region between its marks and cursors take there (ADR 0026, ADR 0057,
//! ADR 0071).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.
//! Sizes come in as plain numbers, positions through a display snapshot, and
//! nothing here draws.
//!
//! A frame is a grid of whole cells. From the top: the tiled windows, then the echo area, if any.
//! The side window, while there is one, takes the tiled area's left columns, outside the
//! tree, with a divider at its right (ADR 0121), and gets none while the rest would be
//! narrower than a split leaves a window. The browser area, while there is one, takes its right
//! columns, its windows stacked, and the tree's windows beside it a divider (ADR 0234).
//! [`Splits`] divides the rest of the tiled area among the windows (ADR 0112): each has its text area,
//! with a gutter for line numbers at its left (ADR 0097), its status row above or below it as
//! [`WindowLine`] says (ADR 0300), and a divider column at its right while a window is to its
//! right. A frame too small for all of them
//! gives up the status row first and the echo area next, so the text keeps a row
//! as long as there is one. The regions always add up to the frame, and never
//! overlap. Floating windows go above them and may cover them: [`float_regions`]
//! places one from the layout, which holds none (ADR 0072).
//!
//! [`region_cells`] says which cells of a window's text area its regions take,
//! so the renderer only fills them (ADR 0061, ADR 0071), [`match_cells`] those
//! isearch's matches take (ADR 0082), and [`other_cursor_cells`] those of the boxes of
//! the cursors but the primary (ADR 0091), all from the rows a frame shows (`cells.rs`,
//! ADR 0104).
//!
//! [`PixelGrid`] says where those cells are on the surface. The grid starts at
//! the top-left margin and holds whole cells only. The pixels left over at the
//! bottom and on the right are not part of any region.

use crate::display_map::wrap_map::RowHeights;
use crate::window::{ViewSize, WindowId};

mod cards;
mod cells;
pub(crate) mod docks;
mod float;
mod regions;
mod splits;
pub use cards::Cards;
pub(crate) use cells::match_cells_at;
pub(crate) use cells::match_cells_on_row;
pub use cells::{cursor_rect, match_cells, other_cursor_cells, region_cells};
#[cfg(test)]
pub(crate) use float::at_point;
pub(crate) use float::{Anchor, at_px};
pub use float::{
    Bound, FloatFamily, FloatPlace, FloatRegions, MIN_LIST_COLUMNS, Percent, float_regions,
};
pub(crate) use float::{
    COMPLETION_COLUMNS, FLOAT_EDGE, LIST_COLUMNS, PROMPT_COLUMNS, TELL_COLUMNS,
    buffer_float_regions, float_regions_for,
};
pub(crate) use float::{completion_regions, list_regions};
pub(crate) use regions::{Hit, Part};
pub use regions::{WindowLine, WindowRegions};
pub(crate) use splits::Splits;
use splits::cells::window_regions;
pub use splits::{BadTiling, Side, Tiling, TooSmall, Way};

/// The rows a frame reserves below the text area: the modeline and the echo
/// area.
const RESERVED_ROWS: usize = 2;

// Top-left margin, in physical pixels, without cards (ADR 0298).
const MARGIN_X: f32 = 8.0;
const MARGIN_Y: f32 = 8.0;
/// The same margin, in whole physical pixels: where the frame's cell `(0, 0)` is on its grid.
pub(crate) const MARGIN: [u32; 2] = [8, 8];

/// A frame's size in whole cells. Either may be 0, for a surface smaller than
/// one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameSize {
    pub rows: usize,
    pub columns: usize,
}

impl FrameSize {
    /// The frame whose text area is `view`, with no gutter.
    pub fn holding(view: ViewSize) -> Self {
        Self {
            rows: view.rows.saturating_add(RESERVED_ROWS),
            columns: view.columns,
        }
    }
}

/// A rectangle of cells on the frame's grid. It may be empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellRect {
    /// The frame row of its top.
    pub row: usize,
    /// The frame column of its left edge.
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

impl CellRect {
    /// The size scrolling works with: at least one row and column, even for an
    /// empty rectangle.
    pub fn view_size(self) -> ViewSize {
        ViewSize::new(self.rows, self.columns)
    }

    /// No cells, at the frame's top left.
    pub(crate) const EMPTY: Self = Self {
        row: 0,
        column: 0,
        rows: 0,
        columns: 0,
    };

    /// Whether the cell at `row` and `column` is in it.
    pub(crate) fn contains(self, row: usize, column: usize) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }
}

/// A frame divided into regions.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameLayout {
    size: FrameSize,
    /// Each window's regions, in the tree's order.
    windows: Vec<(WindowId, WindowRegions)>,
    /// Each window's place in `windows`, by its id, for a lookup in O(log n) that a frame of
    /// many windows makes per window (ADR 0112).
    by_id: Vec<(WindowId, usize)>,
    pub echo: CellRect,
    /// The hosts that hide their docked windows, as they have too few rows (ADR 0170).
    docks_hidden: Vec<WindowId>,
    /// Each docked window laid out, with its host, top to bottom.
    docked_in: Vec<(WindowId, WindowId)>,
    /// The floating docked windows' cells (ADR 0308), and the footers under docks (ADR 0170).
    around: docks::Around,
    /// Where each tiled window's status row goes, kept through layouts (ADR 0300).
    line: WindowLine,
    /// Whether it has no echo area, as under toasts, kept through layouts (ADR 0301, B2).
    no_echo: bool,
    /// A cell's height in whole physical pixels, as the host's [`PixelGrid`] has it, at least
    /// 1: a text area's base row's (ADR 0246).
    cell_height: u32,
    /// A cell's width, and a scaled line's cell's width and height, likewise (ADR 0246).
    cell_width: u32,
    scaled_cell: [u32; 2],
    /// Whether the tiled windows are cards, with pixel gaps between them (ADR 0298), and the
    /// surface's size in physical pixels, which they are laid out on.
    cards: Option<Cards>,
    surface: [u32; 2],
    /// Where the frame's cell `(0, 0)` is on the echo area's grid, under cards (ADR 0298).
    echo_origin: [u32; 2],
}

impl FrameLayout {
    /// The size of the frame it divides.
    pub fn size(&self) -> FrameSize {
        self.size
    }

    /// A cell's height in whole physical pixels: 1 until the host gives its grid. A text
    /// area's base row's (ADR 0246).
    pub fn cell_height(&self) -> u32 {
        self.cell_height
    }

    /// Takes a cell's size, and a scaled line's cell's, from the host's `grid`, kept through
    /// layouts.
    pub(crate) fn set_grid(&mut self, grid: PixelGrid) {
        // Whole pixels, as `CellMetrics` gives them; a frame's cell is far below `u32::MAX`.
        let whole = |px: f32| (px.round() as u32).max(1);
        self.cell_height = whole(grid.cell[1]);
        self.cell_width = whole(grid.cell[0]);
        self.scaled_cell = [whole(grid.scaled[0]), whole(grid.scaled[1])];
    }

    /// The heights a text area's rows are placed by, and its cells' widths (ADR 0246).
    pub(crate) fn row_heights(&self) -> RowHeights {
        RowHeights::of_cells([self.cell_width, self.cell_height], self.scaled_cell)
    }

    /// Each tiled window's regions: the side window's first, while there is one (ADR 0121),
    /// then the tree's in its order, left to right, top to bottom, each host followed by the
    /// windows docked in it, top to bottom (ADR 0170), then the browser area's, top to bottom
    /// (ADR 0234). A window the frame has no room for has none.
    pub fn windows(&self) -> &[(WindowId, WindowRegions)] {
        &self.windows
    }

    /// `window`'s regions, if it is a tiled window of this layout.
    pub fn regions(&self, window: WindowId) -> Option<&WindowRegions> {
        let at = self
            .by_id
            .binary_search_by_key(&window, |(id, _)| *id)
            .ok()?;
        self.windows
            .get(self.by_id[at].1)
            .map(|(_, regions)| regions)
    }

    /// Where floats go: the tiled area but the status rows on its edge, the modelines on its
    /// bottom row or the headers on its top one (ADR 0300), so they centre as they did on the
    /// one window's gutter and text, whatever the layout (ADR 0112), and leave those rows in view.
    pub fn tiled(&self) -> CellRect {
        let rows = self.echo.row;
        let header = self.line == WindowLine::Header;
        let edge = self
            .windows
            .iter()
            .filter(|(_, regions)| {
                let outer = regions.outer();
                let on_edge = if header {
                    outer.row == 0
                } else {
                    outer.row + outer.rows == rows
                };
                outer.rows > 0 && on_edge
            })
            .map(|(_, regions)| regions.header.rows)
            .max()
            .unwrap_or(0);
        CellRect {
            row: if header { edge } else { 0 },
            column: 0,
            rows: rows - edge,
            columns: self.size.columns,
        }
    }

    /// Where each tiled window's status row goes (ADR 0300).
    pub(crate) fn line(&self) -> WindowLine {
        self.line
    }

    /// Gives each of `windows` no status row, its gutter and text taking its row, under the
    /// header layout: the windows that show a page (ADR 0314).
    pub(crate) fn drop_headers(&mut self, windows: &[WindowId]) {
        if self.line != WindowLine::Header {
            return;
        }
        for (id, regions) in &mut self.windows {
            if windows.contains(id) {
                *regions = regions.headless();
            }
        }
    }

    /// The window and part of it at `row` and `column`, a floating docked window's first (ADR 0308),
    /// or `None` in the echo area and past the frame. The wheel and clicks go by it (ADR 0112).
    pub(crate) fn hit(&self, row: usize, column: usize) -> Option<Hit> {
        self.float_hit(row, column).or_else(|| {
            self.windows.iter().find_map(|(window, regions)| {
                let part = [
                    (Part::Text, Some(regions.text)),
                    (Part::Gutter, Some(regions.gutter)),
                    (Part::Header, Some(regions.header)),
                    (Part::Divider, regions.divider),
                ]
                .into_iter()
                .find_map(|(part, rect)| rect.filter(|r| r.contains(row, column)).map(|_| part))
                .or_else(|| self.in_footer(*window, row, column).then_some(Part::Footer))?;
                Some(Hit {
                    window: *window,
                    part,
                })
            })
        })
    }

    /// The window next to `window` on `side` at `cell`: a row for the left and right, a
    /// column for up and down, where the window's primary cursor is.
    /// Up and down step between a host and the windows docked in it, top to bottom, and left
    /// and right go as the host does (ADR 0170).
    pub(crate) fn neighbour(&self, window: WindowId, side: Side, cell: usize) -> Option<WindowId> {
        if let Some(near) = self.docked_neighbour(window, side, cell) {
            return near;
        }
        self.tree_neighbour(window, side, cell)
    }

    /// The tree's window next to `window` on `side` at `cell`, as [`FrameLayout::neighbour`]
    /// has it, its docks apart: below a host, the window under its modeline.
    fn tree_neighbour(&self, window: WindowId, side: Side, cell: usize) -> Option<WindowId> {
        let me = self.regions(window)?.outer();
        let docked = |id: &WindowId| self.docked_in.iter().any(|(docked, _)| docked == id);
        self.windows
            .iter()
            .filter(|(id, _)| !docked(id))
            .find_map(|(id, regions)| {
                let other = regions.outer();
                let touches = match side {
                    Side::Left => other.column + other.columns == me.column,
                    Side::Right => other.column == me.column + me.columns,
                    Side::Up => other.row + other.rows == me.row,
                    Side::Down => other.row == me.row + me.rows,
                };
                let across = match side {
                    Side::Left | Side::Right => (other.row..other.row + other.rows).contains(&cell),
                    Side::Up | Side::Down => {
                        (other.column..other.column + other.columns).contains(&cell)
                    }
                };
                (*id != window && regions.has_cells() && touches && across).then_some(*id)
            })
    }
}

/// The gutter's columns in a frame of `size`: all of `gutter`, or none if the text area would
/// keep no column, so a number is never drawn cut.
pub fn fitting_gutter(size: FrameSize, gutter: usize) -> usize {
    if gutter < size.columns { gutter } else { 0 }
}

/// The side window a frame lays out at its left, outside the tree (ADR 0121).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SideColumns {
    pub(crate) window: WindowId,
    /// Its columns, gutter and text, without the divider at its right.
    pub(crate) columns: usize,
}

/// Divides a frame of `size` into regions: the echo area at the bottom, and the tiled area
/// above it among the windows of `splits`, each with a gutter of `gutter(window)` columns at
/// its left while its text area keeps a column, and none otherwise. A window the frame has
/// no room for gets no cells, but never `keep`, the selected one.
pub(crate) fn layout(
    size: FrameSize,
    splits: &Splits,
    keep: WindowId,
    gutter: impl Fn(WindowId) -> usize,
) -> FrameLayout {
    let mut frame = FrameLayout {
        size,
        windows: Vec::new(),
        by_id: Vec::new(),
        docks_hidden: Vec::new(),
        docked_in: Vec::new(),
        around: docks::Around::default(),
        echo: CellRect::EMPTY,
        line: WindowLine::default(),
        no_echo: false,
        cell_height: 1,
        cell_width: 1,
        scaled_cell: [1, 1],
        cards: None,
        surface: [0, 0],
        echo_origin: MARGIN,
    };
    layout_into(&mut frame, size, (splits, None, None), keep, gutter);
    frame
}

/// The fewest columns the side window narrows to where the frame has no room for its own
/// (ADR 0131): below them it takes no cells.
const SIDE_LEAST: usize = 24;

/// The browser area a frame lays out at its right, outside the tree (ADR 0234).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AreaColumns<'a> {
    /// Its windows, stacked.
    pub(crate) splits: &'a Splits,
    /// Its share of the frame's columns, in ten-thousandths.
    pub(crate) share: u16,
}

/// The fewest columns the browser area takes, and narrows to where the frame has no room for
/// its share, as the side window's [`SIDE_LEAST`]: below them it takes no cells (ADR 0234).
pub(crate) const AREA_LEAST: usize = 24;

/// [`layout`] into `frame`, reusing its room, with `side` at the tiled area's left: `columns`
/// and a divider, or fewer down to [`SIDE_LEAST`], while the tree keeps the narrowest a split
/// leaves beside it, and no cells otherwise, `keep` or not; and `area` at its right, as
/// [`area_columns`] says, the tree's windows beside it a divider.
pub(crate) fn layout_into(
    frame: &mut FrameLayout,
    size: FrameSize,
    (splits, side, area): (&Splits, Option<SideColumns>, Option<AreaColumns<'_>>),
    keep: WindowId,
    gutter: impl Fn(WindowId) -> usize,
) {
    if let Some(cards) = frame.cards() {
        cards::lay_out(frame, cards, (splits, side, area), keep, &gutter);
    } else {
        lay_out_cells(frame, size, (splits, side, area), keep, &gutter);
    }
    if frame.line == WindowLine::Header {
        for (_, regions) in &mut frame.windows {
            *regions = regions.header_on_top();
        }
    }
    frame.docks_hidden.clear();
    frame.docked_in.clear();
    frame.around.clear();
    frame.index();
}

/// [`layout_into`] on one grid of cells, with a divider between side by side windows.
fn lay_out_cells(
    frame: &mut FrameLayout,
    size: FrameSize,
    (splits, side, area): (&Splits, Option<SideColumns>, Option<AreaColumns<'_>>),
    keep: WindowId,
    gutter: &dyn Fn(WindowId) -> usize,
) {
    frame.echo_origin = MARGIN;
    let echo_rows = frame.echo_rows(size.rows);
    let tiled_rows = size.rows - echo_rows;
    let rows = |row, rows| CellRect {
        row,
        column: 0,
        rows,
        columns: size.columns,
    };
    frame.size = size;
    frame.echo = rows(tiled_rows, echo_rows);
    frame.windows.clear();
    let mut tree = rows(0, tiled_rows);
    if let Some(side) = side {
        // Narrower than asked where the frame has no room for it, down to `SIDE_LEAST`
        // (ADR 0131), and on no cells below that.
        let room = tree.columns.saturating_sub(1 + splits.least_columns());
        let columns = side.columns.min(room);
        let fits = side.columns > 0 && columns >= SIDE_LEAST.min(side.columns);
        let regions = if fits {
            let area = CellRect {
                columns: columns + 1,
                ..tree
            };
            tree.column += area.columns;
            tree.columns -= area.columns;
            window_regions(area, true, gutter(side.window))
        } else {
            WindowRegions::EMPTY
        };
        frame.windows.push((side.window, regions));
    }
    let area_cells = area.and_then(|area| area_columns(size, area.share, tree, splits));
    if let Some(columns) = area_cells {
        tree.columns -= columns;
    }
    splits.lay_out(
        (tree, area_cells.is_some()),
        keep,
        &gutter,
        &mut frame.windows,
    );
    if let Some(area) = area {
        match area_cells {
            Some(columns) => {
                let rect = CellRect {
                    column: tree.column + tree.columns,
                    columns,
                    ..tree
                };
                area.splits
                    .lay_out((rect, false), keep, &gutter, &mut frame.windows);
            }
            None => (frame.windows).extend(area.splits.iter().map(|id| (id, WindowRegions::EMPTY))),
        }
    }
}

/// The columns the browser area takes at the right of `tree`, the tiled area the side window
/// left, in a frame of `size`: its `share` of the frame's, at least [`AREA_LEAST`], or fewer
/// while the tree keeps the narrowest a split leaves and the divider beside the area, down to
/// [`AREA_LEAST`]; none below that (ADR 0234).
fn area_columns(size: FrameSize, share: u16, tree: CellRect, splits: &Splits) -> Option<usize> {
    let want = (size.columns * usize::from(share) + 5_000) / 10_000;
    let room = tree.columns.saturating_sub(1 + splits.least_columns());
    let columns = want.max(AREA_LEAST).min(room);
    (columns >= AREA_LEAST).then_some(columns)
}

impl FrameLayout {
    /// Indexes each window's place by its id.
    fn index(&mut self) {
        self.by_id.clear();
        let places = self.windows.iter().enumerate();
        self.by_id.extend(places.map(|(at, (id, _))| (*id, at)));
        self.by_id.sort_unstable();
    }
}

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
    origin: [f32; 2],
    cell: [f32; 2],
    /// A cell of a line drawn at a scale (ADR 0246).
    scaled: [f32; 2],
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

/// The layout of a frame of one window, numbered 0, for tests.
#[cfg(test)]
pub(crate) fn single(size: FrameSize, gutter: usize) -> FrameLayout {
    let one = WindowId::new(0);
    layout(size, &Splits::new(one), one, |_| gutter)
}

/// The regions of [`single`]'s window.
#[cfg(test)]
pub(crate) fn only(frame: &FrameLayout) -> WindowRegions {
    frame.windows()[0].1
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn frame(rows: usize, columns: usize) -> FrameLayout {
        single(FrameSize { rows, columns }, 0)
    }

    fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
        CellRect {
            row,
            column,
            rows,
            columns,
        }
    }

    #[test]
    fn a_float_takes_three_fifths_of_the_columns_where_completion_starts() {
        // 28 text rows: a completion's 19 start on row 4.
        let layout = frame(30, 100);
        let regions = float_regions(layout.tiled(), 1);
        // The padding above, the label, the gap, the answer and the padding below.
        assert_eq!(regions.outer, rect(4, 20, 5, 60));
        assert_eq!(regions.inner, rect(5, 22, 3, 56));
        assert!(regions.inner != regions.outer && regions.gap && regions.padded_below());
        assert_eq!(
            float_regions(frame(30, 200).tiled(), 1).outer,
            rect(4, 40, 5, 120)
        );
        assert_eq!(float_regions(layout.tiled(), 3).outer, rect(4, 20, 7, 60));
    }

    #[test]
    fn a_float_opens_on_a_completions_top_row() {
        let layout = frame(42, 100);
        let completion = completion_regions(
            layout.tiled(),
            (crate::complete::ROWS, crate::complete::ROWS),
            false,
        );
        let regions = float_regions(layout.tiled(), 1);
        assert_eq!(regions.outer.row, completion.outer.row);
        assert_eq!(
            regions.inner.row,
            completion.outer.row + 1,
            "a row of padding above"
        );
    }

    #[test]
    fn a_float_hangs_from_the_top_where_a_completion_does() {
        // 20 text rows: a completion takes them from row 0, and the float is attached.
        let regions = float_regions(frame(22, 100).tiled(), 1);
        assert_eq!((regions.outer.row, regions.inner.row), (0, 0));
        assert_eq!(regions.outer.rows, regions.inner.rows + 1);
        // 22: a completion, its keys' row of padding below (ADR 0315), starts on row 1, and so
        // does the float, padded above.
        let regions = float_regions(frame(24, 100).tiled(), 1);
        assert_eq!((regions.outer.row, regions.inner.row), (1, 2));
    }

    #[test]
    fn a_float_too_tall_below_a_completions_top_moves_up() {
        let layout = frame(30, 100);
        // A label of 22 rows: 25 rows and the padding above end on the last of 28 from row 2.
        let regions = float_regions(layout.tiled(), 22);
        assert_eq!(regions.outer, rect(2, 20, 26, 60));
        assert_eq!(regions.outer.row + regions.outer.rows, 28);
        // An answer that will grow 20 rows: from row 3.
        assert_eq!(
            float_regions_for(layout.tiled(), 1, (20, false)).outer.row,
            3
        );
        // One that cannot fit at all hangs from the top, as a short frame's float does.
        let regions = float_regions_for(layout.tiled(), 1, (30, false));
        assert_eq!((regions.outer.row, regions.inner.row), (0, 0));
    }

    #[test]
    fn a_low_float_ends_a_row_above_the_tiled_area_s_bottom_its_top_padded() {
        let layout = frame(30, 100);
        let tiled = layout.tiled();
        let usual = float_regions(layout.tiled(), 1);
        let low = float_regions_for(layout.tiled(), 1, (0, true));
        assert_eq!(low.outer.row + low.outer.rows, tiled.row + tiled.rows - 1);
        assert_eq!(low.inner.row, low.outer.row + 1, "padded above");
        assert_eq!(
            (low.outer.rows, low.outer.column, low.outer.columns),
            (usual.outer.rows, usual.outer.column, usual.outer.columns),
            "as tall and wide as usual"
        );
        assert!(low.outer.row > usual.outer.row + usual.outer.rows);
        // A frame too short for it below hangs it from the top, as a usual one.
        let short = frame(6, 100);
        assert_eq!(
            float_regions_for(short.tiled(), 1, (0, true)),
            float_regions(short.tiled(), 1)
        );
    }

    #[test]
    fn a_prompt_takes_forty_four_columns_while_the_frame_keeps_two_at_each_edge() {
        assert_eq!(
            float_regions(frame(30, 64).tiled(), 1).outer,
            rect(4, 10, 5, 44)
        );
        assert_eq!(
            float_regions(frame(30, 30).tiled(), 1).outer,
            rect(4, 2, 5, 26)
        );
        assert_eq!(float_regions(frame(30, 4).tiled(), 1).outer.columns, 4);
    }

    #[test]
    fn a_completion_is_centered_with_its_rows_right_below_the_answer() {
        // 40 text rows: the answer, 18 rows and a row of padding for the keys on its bottom
        // edge (ADR 0315), centered. 62% of 120 is under a completion's 96.
        let regions = completion_regions(frame(42, 120).tiled(), (18, 18), false);
        assert_eq!(regions.outer, rect(10, 12, 20, 96));
        assert_eq!(regions.inner, rect(10, 13, 1, 94));
        assert_eq!(regions.candidates, rect(11, 13, 18, 94));
        let wide = completion_regions(frame(42, 200).tiled(), (18, 18), false);
        assert_eq!(wide.outer, rect(10, 38, 20, 124));
        assert!(!regions.gap && !regions.padded_below() && regions.candidates_padded());
        // 155 columns, as a larger font gives a window of 1400 points: 62% is 96 already. In
        // 90, the float takes what the edges leave.
        let larger = completion_regions(frame(42, 155).tiled(), (18, 18), false);
        assert_eq!(larger.outer.columns, 96);
        let small = completion_regions(frame(42, 90).tiled(), (18, 18), false);
        assert_eq!(small.outer, rect(10, 2, 20, 86));
    }

    #[test]
    fn a_completion_is_as_tall_as_its_rows_and_its_top_stays() {
        let of = |wanted| completion_regions(frame(42, 120).tiled(), (18, wanted), false);
        assert_eq!(of(3).outer, rect(10, 12, 5, 96));
        assert_eq!(of(3).candidates, rect(11, 13, 3, 94));
        assert_eq!(of(0).outer, rect(10, 12, 2, 96), "the answer and the keys");
        assert_eq!(of(18), of(40), "never past a full one");
        // In 19 rows a full list gives up the row of padding for its keys; a shorter one has it.
        let short = |wanted| completion_regions(frame(21, 120).tiled(), (18, wanted), false);
        assert!(!short(18).candidates_padded());
        assert!(short(17).candidates_padded());
        assert_eq!(short(17).outer.rows, 19);
    }

    #[test]
    fn a_date_s_list_is_as_tall_as_asked_and_keeps_its_64_columns() {
        let regions = list_regions(frame(42, 100).tiled(), 8);
        assert_eq!(regions.outer, rect(15, 18, 10, 64));
        assert_eq!(regions.candidates, rect(16, 19, 8, 62));
    }

    #[test]
    fn a_preview_takes_three_fifths_past_a_dividing_column_or_goes_when_narrow() {
        let regions = completion_regions(frame(42, 120).tiled(), (18, 18), true);
        assert_eq!(regions.inner, rect(10, 13, 1, 94));
        assert_eq!(regions.candidates, rect(11, 13, 18, 37));
        assert_eq!(regions.preview, rect(11, 51, 18, 56));
        // In 54 columns the float takes the 50 the edges leave, and the list would get 19,
        // under its 20.
        let narrow = completion_regions(frame(42, 54).tiled(), (18, 18), true);
        assert_eq!(narrow.candidates.columns, narrow.inner.columns);
        assert_eq!(narrow.preview.columns, 0);
        let none = completion_regions(frame(42, 100).tiled(), (18, 18), false);
        assert_eq!(none.preview.columns, 0);
    }

    #[test]
    fn a_short_frame_gives_up_a_completions_rows() {
        let shape = |rows: usize| {
            let regions = completion_regions(frame(rows + 2, 100).tiled(), (18, 18), false);
            (regions.outer.rows, regions.candidates.rows)
        };
        // The padding below goes first, then the candidates.
        assert_eq!(shape(20), (20, 18));
        assert_eq!(shape(19), (19, 18));
        assert_eq!(shape(10), (10, 9));
        assert_eq!(shape(2), (2, 1));
        assert_eq!(shape(1), (1, 0));
    }

    #[test]
    fn a_narrow_float_keeps_less_padding_at_its_sides() {
        assert_eq!(float_regions(frame(30, 16).tiled(), 1).inner.columns, 8);
        assert_eq!(float_regions(frame(30, 15).tiled(), 1).inner.columns, 9);
        let regions = float_regions(frame(30, 8).tiled(), 1);
        assert_eq!(regions.inner.columns, regions.outer.columns);
    }

    #[test]
    fn a_short_frame_gives_up_the_padding_then_the_gap_then_the_label() {
        // Three text rows: no padding below.
        let regions = float_regions(frame(5, 100).tiled(), 1);
        assert_eq!(regions.outer, rect(0, 20, 3, 60));
        assert!(regions.gap && !regions.padded_below());
        // Two: no gap either.
        let regions = float_regions(frame(4, 100).tiled(), 1);
        assert_eq!((regions.inner.rows, regions.gap), (2, false));
        // Two, for a label of three rows: one of them and the answer.
        assert_eq!(float_regions(frame(4, 100).tiled(), 3).inner.rows, 2);
        // One: the label and the answer share it.
        let regions = float_regions(frame(3, 100).tiled(), 3);
        assert_eq!(regions.outer, rect(0, 20, 1, 60));
        assert_eq!(regions.inner, rect(0, 22, 1, 56));
        // A frame of one row has the float over it.
        assert_eq!(
            float_regions(frame(1, 100).tiled(), 1).outer,
            rect(0, 20, 1, 60)
        );
    }

    #[test]
    fn the_modeline_and_the_echo_area_take_the_bottom_rows() {
        let layout = frame(24, 80);
        assert_eq!(only(&layout).text, rect(0, 0, 22, 80));
        assert_eq!(only(&layout).header, rect(22, 0, 1, 80));
        assert_eq!(layout.echo, rect(23, 0, 1, 80));
    }

    #[test]
    fn a_small_frame_gives_up_the_modeline_then_the_echo_area() {
        let rows = |layout: FrameLayout| {
            (
                only(&layout).text.rows,
                only(&layout).header.rows,
                layout.echo.rows,
            )
        };
        assert_eq!(rows(frame(3, 80)), (1, 1, 1));
        assert_eq!(rows(frame(2, 80)), (1, 0, 1));
        assert_eq!(rows(frame(1, 80)), (1, 0, 0));
        assert_eq!(rows(frame(0, 80)), (0, 0, 0));
    }

    #[test]
    fn a_frame_with_no_cells_still_gives_a_size_to_scroll_with() {
        let layout = frame(0, 0);
        assert_eq!(only(&layout).text.view_size(), ViewSize::new(1, 1));
    }

    #[test]
    fn a_very_large_frame_does_not_overflow() {
        let layout = frame(usize::MAX, usize::MAX);
        assert_eq!(only(&layout).text.rows, usize::MAX - 2);
        assert_eq!(only(&layout).header.row, usize::MAX - 2);
        assert_eq!(layout.echo.row, usize::MAX - 1);
        assert_eq!(layout.echo.columns, usize::MAX);
    }

    #[test]
    fn a_frame_holding_a_view_gives_it_back_as_the_text_area() {
        let view = ViewSize::default();
        let layout = single(FrameSize::holding(view), 0);
        assert_eq!(only(&layout).text.view_size(), view);
        assert_eq!(only(&layout).header.rows, 1);
        assert_eq!(layout.echo.rows, 1);
    }

    #[test]
    fn leftover_pixels_belong_to_no_cell() {
        let grid = PixelGrid::new(10.0, 20.0);
        // 8 + 3 * 20 = 68 and 8 + 5 * 10 = 58.
        for (width, height) in [(58, 68), (67, 87)] {
            let size = FrameSize {
                rows: 3,
                columns: 5,
            };
            assert_eq!(grid.frame_size(width, height), size);
        }
        assert_eq!(grid.frame_size(57, 67).rows, 2);
        assert_eq!(grid.frame_size(57, 67).columns, 4);
    }

    #[test]
    fn a_surface_smaller_than_the_margin_holds_no_cells() {
        let grid = PixelGrid::new(10.0, 20.0);
        let none = FrameSize {
            rows: 0,
            columns: 0,
        };
        assert_eq!(grid.frame_size(0, 0), none);
        assert_eq!(grid.frame_size(1, 1), none);
    }

    #[test]
    fn a_huge_surface_holds_a_huge_frame() {
        let frame = PixelGrid::new(10.0, 20.0).frame_size(u32::MAX, u32::MAX);
        assert!(frame.rows > 200_000_000 && frame.columns > 400_000_000);
    }

    #[test]
    fn cells_with_no_size_hold_nothing() {
        for size in [0.0, -1.0, f32::NAN] {
            let frame = PixelGrid::new(size, size).frame_size(800, 600);
            assert_eq!((frame.rows, frame.columns), (0, 0));
        }
    }

    #[test]
    fn a_rectangle_of_cells_starts_after_the_margin() {
        let grid = PixelGrid::new(10.0, 20.0);
        assert_eq!(
            grid.rect(rect(2, 3, 4, 5)),
            PixelRect {
                x: 38.0,
                y: 48.0,
                width: 50.0,
                height: 80.0,
            }
        );
    }

    #[test]
    fn a_cell_scrolled_out_of_the_grid_has_a_place_too() {
        let grid = PixelGrid::new(10.0, 20.0);
        assert_eq!(grid.cell(0, 0), [8.0, 8.0]);
        assert_eq!(grid.cell(-1, -2), [-12.0, -12.0]);
    }

    #[test]
    fn a_pixel_is_in_the_cell_whose_square_holds_it() {
        let grid = PixelGrid::new(10.0, 20.0);
        assert_eq!(
            grid.cell_at(8.0, 8.0),
            Some((0, 0)),
            "the first cell's corner"
        );
        assert_eq!(grid.cell_at(17.9, 27.9), Some((0, 0)));
        assert_eq!(grid.cell_at(18.0, 28.0), Some((1, 1)));
        assert_eq!(grid.cell_at(43.0, 75.0), Some((3, 3)));
        assert_eq!(
            grid.cell_at(1e9, 1e9),
            Some((49_999_999, 99_999_999)),
            "past the frame, a cell no region holds"
        );
    }

    #[test]
    fn a_pixel_in_the_margins_or_nowhere_is_in_no_cell() {
        let grid = PixelGrid::new(10.0, 20.0);
        for (x, y) in [
            (7.9, 20.0),
            (20.0, 7.9),
            (0.0, 0.0),
            (-30.0, 40.0),
            (f64::NAN, 40.0),
            (40.0, f64::INFINITY),
            (f64::NEG_INFINITY, 40.0),
        ] {
            assert_eq!(grid.cell_at(x, y), None, "at {x}, {y}");
        }
        assert_eq!(PixelGrid::new(0.0, 0.0).cell_at(20.0, 20.0), None);
    }

    proptest! {
        /// Every pixel of a cell is in it, from its corner to its far edge (ADR 0112).
        #[test]
        fn prop_a_cell_holds_its_own_pixels(
            row in 0usize..10_000, column in 0usize..10_000,
            width in 1u32..40, height in 1u32..80, dx in 0.0f64..1.0, dy in 0.0f64..1.0,
        ) {
            let grid = PixelGrid::new(width as f32, height as f32);
            let [x, y] = grid.cell(row as i64, column as i64);
            let (x, y) = (f64::from(x) + dx * f64::from(width - 1).max(0.5), f64::from(y) + dy * f64::from(height - 1).max(0.5));
            prop_assert_eq!(grid.cell_at(x, y), Some((row, column)));
        }
    }

    proptest! {
        /// The regions fill the frame from the top, in order and with no gap.
        #[test]
        fn prop_regions_add_up_to_the_frame(rows in 0usize..100, columns in 0usize..100) {
            let layout = frame(rows, columns);
            let (text, modeline, echo) = (only(&layout).text, only(&layout).header, layout.echo);
            prop_assert_eq!(text.row, 0);
            prop_assert_eq!(modeline.row, text.rows);
            prop_assert_eq!(echo.row, text.rows + modeline.rows);
            prop_assert_eq!(echo.row + echo.rows, rows);
            prop_assert_eq!(text.rows.min(1), rows.min(1), "the text keeps a row");
            for region in [text, modeline, echo] {
                prop_assert_eq!((region.column, region.columns), (0, columns));
            }
        }

        /// The gutter and the text area share the window's columns, the text keeps one, and a
        /// float is where it would be with no gutter (ADR 0097).
        #[test]
        fn prop_a_gutter_takes_from_the_text_and_moves_no_float(
            rows in 0usize..60, columns in 0usize..200, gutter in 0usize..20,
            content in 0usize..10, listed in 0usize..30,
        ) {
            let size = FrameSize { rows, columns };
            let (with, without) = (single(size, gutter), single(size, 0));
            let window = only(&with);
            prop_assert_eq!(window.gutter.columns + window.text.columns, columns);
            prop_assert_eq!(window.text.column, window.gutter.columns);
            prop_assert!(window.text.columns > 0 || columns == 0);
            prop_assert_eq!(window.area(), only(&without).text);
            prop_assert_eq!(with.size(), size);
            prop_assert_eq!(float_regions(with.tiled(), content), float_regions(without.tiled(), content));
            prop_assert_eq!(
                completion_regions(with.tiled(), (listed, listed), true),
                completion_regions(without.tiled(), (listed, listed), true)
            );
        }

        /// A completion's float with fewer rows starts where the full one does, with the answer
        /// in the same cells, and is inside it (ADR 0076, as amended).
        #[test]
        fn prop_a_shorter_completion_is_inside_the_full_one(
            rows in 0usize..60, columns in 0usize..300, most in 0usize..30, wanted in 0usize..40,
            previews: bool,
        ) {
            let area = frame(rows, columns).tiled();
            let full = completion_regions(area, (most, most), previews);
            let fitted = completion_regions(area, (most, wanted), previews);
            prop_assert_eq!(fitted.inner, full.inner);
            prop_assert_eq!(fitted.candidates.rows, full.candidates.rows.min(wanted));
            prop_assert_eq!(
                CellRect { rows: 0, ..fitted.outer },
                CellRect { rows: 0, ..full.outer }
            );
            prop_assert!(fitted.outer.rows <= full.outer.rows);
        }

        /// A float stays inside the text area, its inner cells inside it, and leaves the
        /// modeline and the echo area alone.
        #[test]
        fn prop_a_float_stays_in_the_text_area(
            rows in 0usize..60, columns in 0usize..300, content in 0usize..30,
            listed in 0usize..30,
        ) {
            let layout = frame(rows, columns);
            let text = only(&layout).text;
            let regions = if listed == 0 {
                float_regions(layout.tiled(), content)
            } else {
                completion_regions(layout.tiled(), (listed, listed), false)
            };
            let FloatRegions { outer, inner, candidates, .. } = regions;
            // The candidates, inside the float and below what it shows, never over it.
            if candidates.rows > 0 {
                prop_assert!(candidates.row >= inner.row + inner.rows);
                prop_assert!(candidates.row + candidates.rows <= outer.row + outer.rows);
                prop_assert_eq!((candidates.column, candidates.columns), (inner.column, inner.columns));
                prop_assert!(candidates.rows <= listed);
            }
            prop_assert!(outer.row >= text.row && outer.row + outer.rows <= text.row + text.rows);
            prop_assert!(outer.column >= text.column);
            prop_assert!(outer.column + outer.columns <= text.column + text.columns);
            prop_assert!(inner.row >= outer.row && inner.column >= outer.column);
            prop_assert!(inner.row + inner.rows <= outer.row + outer.rows);
            prop_assert!(inner.column + inner.columns <= outer.column + outer.columns);
        }
    }
}
