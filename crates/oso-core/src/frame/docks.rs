//! Docked windows (ADR 0170): the rows a tiled window gives up at its bottom, under its text
//! and above a modeline (ADR 0300), to the windows docked under its buffer, top to bottom; and the
//! composer's float over its text (ADR 0308).
//!
//! Must not depend on: `editor`; it lays out rectangles for window ids.
//!
//! - The host keeps at least [`HOST_LEAST`] rows of text, and each carved dock its least. Past
//!   those, the rows go to the docks by their ranks, the lowest first, each up to what it
//!   wants; the rest stay the host's.
//! - A host with too few rows for that hides its docks, which then get no cells, and says so.
//! - A floating dock takes none of the host's rows: it lies over the bottom of the host's text,
//!   above the carved docks, the host's gutter and text its anchor (ADR 0315) less a cell on each
//!   side, with an edge row above and below its text and a cell inside each side edge. Its rows
//!   are given first, from what the host keeps above it, [`ABOVE_FLOAT`], and what every carved
//!   dock needs at least; a host with too few hides it alone, and says so.
//! - Its host may have a footer, a row given last, from what every ask leaves over: inside the
//!   float under its text while one shows, else under the carved docks.
//! - A docked window spans the host's gutter and text, its own gutter of the columns it asks
//!   for at its left; it has no status row and no divider, and the host's divider runs beside it.

use super::{CellRect, FrameLayout, Hit, Part, WindowRegions};
use crate::window::WindowId;

/// The fewest text rows a host keeps.
pub(crate) const HOST_LEAST: usize = 2;

/// The fewest text rows a host keeps above a floating dock (ADR 0308).
pub(crate) const ABOVE_FLOAT: usize = 4;

/// The rows of a floating dock's edges, one above its text and one below (ADR 0308).
const EDGE_ROWS: usize = 2;

/// The columns between a floating dock and its anchor's sides, and between its text and its
/// own side edges, on each side (ADR 0308).
const SIDE: usize = 1;

/// A docked window's ask, in the order it is laid out, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DockAsk {
    pub(crate) window: WindowId,
    /// The rows it wants.
    pub(crate) rows: usize,
    /// The fewest rows it shows with.
    pub(crate) least: usize,
    /// Its place in the order the rows past the least go: lower first.
    pub(crate) rank: u8,
    /// Its gutter's columns.
    pub(crate) gutter: usize,
    /// Whether it floats over its host's text rather than taking rows from it (ADR 0308): at
    /// most one of a host's asks does.
    pub(crate) floats: bool,
}

/// What a layout has beside its windows' regions, for its docks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Around {
    /// The cells of each floating docked window, its edges among them.
    floats: Vec<(WindowId, CellRect)>,
    /// Each host's footer.
    footers: Vec<(WindowId, CellRect)>,
}

impl Around {
    pub(super) fn clear(&mut self) {
        self.floats.clear();
        self.footers.clear();
    }
}

impl FrameLayout {
    /// Lays `asks` out, top to bottom, inside `host`'s text, from its bottom: each a window of
    /// this layout after `host`. Returns whether any has cells; `host` with too few rows hides
    /// them, and is listed in [`FrameLayout::docks_hidden`], as it is when it hides a floating
    /// one alone. With `footer`, a row is inside the float under its text, or with no float under the
    /// carved ones, where there is room for it, also while none of them shows, as the person hid
    /// the composer.
    pub(crate) fn dock(&mut self, host: WindowId, asks: &[DockAsk], footer: bool) -> bool {
        let Some(at) = self.windows.iter().position(|(id, _)| *id == host) else {
            return false;
        };
        let regions = self.windows[at].1;
        let carved: Vec<DockAsk> = asks.iter().filter(|ask| !ask.floats).copied().collect();
        let least: usize = carved.iter().map(|ask| ask.least).sum();
        let area = regions.area();
        let floating = asks.iter().find(|ask| ask.floats);
        let float_rows = floating.and_then(|ask| float_rows(ask, &regions, least));
        let keep = float_rows.map_or(HOST_LEAST, |rows| {
            (rows + ABOVE_FLOAT + EDGE_ROWS).max(HOST_LEAST)
        });
        let room = regions.text.rows.saturating_sub(keep);
        if room < least || regions.text.columns == 0 {
            if !asks.is_empty() {
                self.docks_hidden.push(host);
            }
            return false;
        }
        if floating.is_some() && float_rows.is_none() {
            self.docks_hidden.push(host);
        }
        let rows = rows_given(&carved, room - least);
        let shown = float_rows.is_some() || rows.iter().any(|&rows| rows > 0);
        let mut total: usize = rows.iter().sum();
        let footer = footer && total < room;
        // In the float, it is a row more of what lies over the host's.
        let banded = footer && float_rows.is_some();
        total += usize::from(footer && !banded);
        let host_rows = regions.text.rows - total;
        let mut row = regions.text.row + host_rows;
        let mut placed = Vec::with_capacity(asks.len());
        let mut carved_rows = rows.iter();
        for ask in asks {
            let (cells, rows) = if ask.floats {
                // Hidden, it is laid out nowhere, and keeps its size and view (ADR 0170).
                let Some(rows) = float_rows else {
                    continue;
                };
                let bottom = regions.text.row + host_rows;
                let (float, inner) = float_cells(area, bottom, rows + usize::from(banded));
                self.around.floats.push((ask.window, float));
                if banded {
                    let under = inner.row + rows;
                    self.around.footers.push((host, row_of(inner, under)));
                }
                (CellRect { rows, ..inner }, rows)
            } else {
                let rows = carved_rows.next().copied().unwrap_or(0);
                let cells = CellRect { row, rows, ..area };
                row += rows;
                (cells, rows)
            };
            if rows > 0 {
                self.docked_in.push((ask.window, host));
            }
            let docked = WindowRegions {
                // Its host's grid: it is inside its host's card (ADR 0298).
                origin: regions.origin,
                ..docked_regions(cells, ask.gutter)
            };
            placed.push((
                ask.window,
                if rows > 0 {
                    docked
                } else {
                    WindowRegions::EMPTY
                },
            ));
        }
        if footer && !banded {
            self.around.footers.push((host, row_of(area, row)));
        }
        let host_regions = &mut self.windows[at].1;
        host_regions.text.rows = host_rows;
        host_regions.gutter.rows = host_rows;
        self.windows.splice(at + 1..at + 1, placed);
        self.index();
        shown
    }

    /// The window next to `window` on `side` if `window` is a host or a docked window with one
    /// there, as [`FrameLayout::neighbour`] has it: `Some(None)` where there is none. `None`
    /// where the tree's adjacency decides.
    pub(super) fn docked_neighbour(
        &self,
        window: WindowId,
        side: super::Side,
        cell: usize,
    ) -> Option<Option<WindowId>> {
        use super::Side;
        let docks_of = |host: WindowId| {
            (self.docked_in.iter())
                .filter(move |(_, of)| *of == host)
                .map(|(docked, _)| *docked)
        };
        let host =
            (self.docked_in.iter()).find_map(|(docked, host)| (*docked == window).then_some(*host));
        match (host, side) {
            // From a host, down goes to its first dock.
            (None, Side::Down) => docks_of(window).next().map(Some),
            (None, _) => None,
            (Some(host), Side::Up) => {
                let above = docks_of(host).take_while(|docked| *docked != window).last();
                Some(above.or(Some(host)))
            }
            // From the last dock, down leaves the host: its first dock is above.
            (Some(host), Side::Down) => {
                let below = docks_of(host).skip_while(|docked| *docked != window).nth(1);
                Some(below.or_else(|| self.tree_neighbour(host, Side::Down, cell)))
            }
            (Some(host), Side::Left | Side::Right) => Some(self.neighbour(host, side, cell)),
        }
    }

    /// The row of `host`'s footer: inside the composer's float, under its text and as wide as its
    /// gutter and text, while that shows (ADR 0308, as amended); else under what is docked in
    /// `host`, above a modeline, from its left edge to its right. None while it has no docks, its
    /// buffer no footer ([`Editor::set_footer`]), or the host too few rows for it.
    ///
    /// [`Editor::set_footer`]: crate::editor::Editor::set_footer
    pub fn footer(&self, host: WindowId) -> Option<CellRect> {
        let mut footers = self.around.footers.iter();
        footers.find_map(|(of, row)| (*of == host).then_some(*row))
    }

    /// The cells of the float `docked` lies in over its host's text (ADR 0308), its edges among
    /// them: none for a docked window carved from its host's rows, or one laid out nowhere.
    pub fn floated(&self, docked: WindowId) -> Option<CellRect> {
        let mut floats = self.around.floats.iter();
        floats.find_map(|(of, cells)| (*of == docked).then_some(*cells))
    }

    /// The floating docked window the cell at `row` and `column` is in, and the part of it: its
    /// text, its gutter, or its edges ([`Part::Padding`]). A float lies over its host, so it is
    /// found first.
    pub(super) fn float_hit(&self, row: usize, column: usize) -> Option<Hit> {
        let (window, _) =
            (self.around.floats.iter()).find(|(_, cells)| cells.contains(row, column))?;
        let regions = self.regions(*window)?;
        let part = if regions.text.contains(row, column) {
            Part::Text
        } else if regions.gutter.contains(row, column) {
            Part::Gutter
        } else {
            Part::Padding
        };
        Some(Hit {
            window: *window,
            part,
        })
    }

    /// Whether the cell at `row` and `column` is in `window`'s footer.
    pub(super) fn in_footer(&self, window: WindowId, row: usize, column: usize) -> bool {
        (self.footer(window)).is_some_and(|rect| rect.contains(row, column))
    }

    /// The hosts whose docks this layout hides, as each has too few rows for them.
    pub(crate) fn docks_hidden(&self) -> &[WindowId] {
        &self.docks_hidden
    }
}

/// The text rows of the floating dock `ask` over a host of `regions` whose carved docks need
/// `least` rows: what the host has past those, the rows it keeps above the float and the float's
/// edges, up to what it asks. None where that is fewer than it needs, or the host is too narrow
/// for its gutter and a cell of text.
fn float_rows(ask: &DockAsk, regions: &WindowRegions, least: usize) -> Option<usize> {
    let past = least + ABOVE_FLOAT + EDGE_ROWS;
    let rows = ask.rows.min(regions.text.rows.saturating_sub(past));
    let wide = regions.area().columns > 4 * SIDE + ask.gutter;
    (wide && rows >= ask.least.max(1)).then_some(rows)
}

/// The row `row` of `cells`, as wide as they are.
fn row_of(cells: CellRect, row: usize) -> CellRect {
    CellRect {
        row,
        rows: 1,
        ..cells
    }
}

/// The cells of a float of `rows` rows between its edges over `area`, a host's gutter and text, whose bottom
/// edge is on the row above `bottom`; and the cells of its gutter and text inside it.
fn float_cells(area: CellRect, bottom: usize, rows: usize) -> (CellRect, CellRect) {
    let float = CellRect {
        row: bottom - rows - EDGE_ROWS,
        column: area.column + SIDE,
        rows: rows + EDGE_ROWS,
        columns: area.columns - 2 * SIDE,
    };
    let inner = CellRect {
        row: float.row + 1,
        column: float.column + SIDE,
        rows,
        columns: float.columns - 2 * SIDE,
    };
    (float, inner)
}

/// The regions of a docked window in `area`, its gutter of `gutter` columns at its left.
fn docked_regions(area: CellRect, gutter: usize) -> WindowRegions {
    let gutter = gutter.min(area.columns);
    WindowRegions::bare(
        CellRect {
            columns: gutter,
            ..area
        },
        CellRect {
            column: area.column + gutter,
            columns: area.columns - gutter,
            ..area
        },
    )
}

/// The rows each of `asks` gets: its least, then of `extra`, in the order of their ranks, each
/// up to what it wants.
fn rows_given(asks: &[DockAsk], mut extra: usize) -> Vec<usize> {
    let mut rows: Vec<usize> = asks
        .iter()
        .map(|ask| ask.least.min(ask.rows.max(ask.least)))
        .collect();
    let mut order: Vec<usize> = (0..asks.len()).collect();
    order.sort_by_key(|&at| asks[at].rank);
    for at in order {
        let more = asks[at].rows.saturating_sub(rows[at]).min(extra);
        rows[at] += more;
        extra -= more;
    }
    rows
}

#[cfg(test)]
mod tests;
