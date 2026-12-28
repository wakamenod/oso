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
//! - A request's line lies over its host's text too, right above the float, in as many rows as it
//!   has and as wide as that text (ADR 0353); with no float it is carved as the others are.
//! - Its host may have a footer, a row given last, from what every ask leaves over: inside the
//!   float under its text while one shows, else under the carved docks.
//! - What goes with a draft (ADR 0373) has a row between the float's text and that footer, given
//!   after it, so that a host with one row to spare keeps its footer.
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
    /// The columns of its host, from its left edge, that a float is laid out in: no more than its
    /// host's text takes (ADR 0327). A carved dock takes its host's whole width.
    pub(crate) within: usize,
    /// The columns of its host, from its left edge, that a float leaves before it: the margin
    /// that centres a transcript's text (ADR 0327, "The text's place, as amended"), or none.
    pub(crate) from: usize,
    /// Whether it floats over its host's text rather than taking rows from it (ADR 0308): at
    /// most one of a host's asks does.
    pub(crate) floats: bool,
    /// Whether it is a request's line, which lies right above the floating one while that shows
    /// (ADR 0353).
    pub(crate) above_float: bool,
}

/// What a layout has beside its windows' regions, for its docks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Around {
    /// The cells of each docked window that lies over its host's text: the floating one's, its
    /// edges among them, and a request's line's above it.
    floats: Vec<(WindowId, CellRect)>,
    /// Each host's footer.
    footers: Vec<(WindowId, CellRect)>,
    /// Each host's row that says what goes with its composer's draft.
    attached: Vec<(WindowId, CellRect)>,
}

impl Around {
    pub(super) fn clear(&mut self) {
        self.floats.clear();
        self.footers.clear();
        self.attached.clear();
    }

    /// Places what `host` has under the `rows` rows of its float's text, inside `inner`: the row of
    /// what goes with the draft if `attached` is 1, then the footer.
    fn band(&mut self, host: WindowId, inner: CellRect, rows: usize, attached: usize) {
        let under = inner.row + rows;
        if attached > 0 {
            self.attached.push((host, row_of(inner, under)));
        }
        self.footers.push((host, row_of(inner, under + attached)));
    }
}

/// How many of the `text` rows of a host, with its footer's row among them if it has a `footer`,
/// the float of an empty composer takes: its one row, the footer's under it and its edges. None
/// where the host is too short for one, as [`float_rows`] has it.
pub(crate) fn empty_float_rows(text: usize, footer: bool) -> usize {
    match text > ABOVE_FLOAT + EDGE_ROWS {
        // The footer's row has none to spare in the shortest host with a float.
        true => (1 + usize::from(footer) + EDGE_ROWS).min(text - ABOVE_FLOAT),
        false => 0,
    }
}

impl FrameLayout {
    /// Lays `asks` out, top to bottom, inside `host`'s text, from its bottom: each a window of
    /// this layout after `host`. Returns whether any has cells; `host` with too few rows hides
    /// them, and is listed in [`FrameLayout::docks_hidden`], as it is when it hides a floating
    /// one alone. With `footer`, a row is inside the float under its text, or with no float under
    /// the carved ones, where there is room for it, also while none of them shows, as the person
    /// hid the composer. With `attached` too, a row of the float is between its text and the footer.
    pub(crate) fn dock(
        &mut self,
        host: WindowId,
        asks: &[DockAsk],
        (footer, attached): (bool, bool),
    ) -> bool {
        let Some(at) = self.windows.iter().position(|(id, _)| *id == host) else {
            return false;
        };
        let regions = self.windows[at].1;
        let area = regions.area();
        let Plan {
            floating: float_rows,
            line,
            carved,
            least,
            room,
        } = Plan::of(asks, &regions);
        if room < least || regions.text.columns == 0 {
            if !asks.is_empty() {
                self.docks_hidden.push(host);
            }
            return false;
        }
        if float_rows.is_none() && asks.iter().any(|ask| ask.floats) {
            self.docks_hidden.push(host);
        }
        let rows = rows_given(&carved, room - least);
        let shown = float_rows.is_some() || rows.iter().any(|&rows| rows > 0);
        let mut total: usize = rows.iter().sum();
        let footer = footer && total < room;
        // In the float, it is a row more of what lies over the host's.
        let banded = footer && float_rows.is_some();
        let attached = usize::from(attached && banded && total + 1 < room);
        total += usize::from(footer && !banded);
        let host_rows = regions.text.rows - total;
        let mut row = regions.text.row + host_rows;
        let bottom = row;
        let under = usize::from(banded) + attached;
        let mut placed = Vec::with_capacity(asks.len());
        let mut carved_rows = rows.iter();
        for ask in asks {
            let (cells, rows) = if ask.floats {
                // Hidden, it is laid out nowhere, and keeps its size and view (ADR 0170).
                let Some(rows) = float_rows else {
                    continue;
                };
                let (float, inner) = float_cells(within(area, ask), bottom, rows + under);
                self.around.floats.push((ask.window, float));
                if banded {
                    self.around.band(host, inner, rows, attached);
                }
                (CellRect { rows, ..inner }, rows)
            } else if ask.above_float && line > 0 {
                let float = float_rows.unwrap_or(0) + under + EDGE_ROWS;
                let cells = CellRect {
                    row: bottom - float - line,
                    rows: line,
                    ..within(area, ask)
                };
                self.around.floats.push((ask.window, cells));
                (cells, line)
            } else {
                let rows = carved_rows.next().copied().unwrap_or(0);
                let cells = CellRect { row, rows, ..area };
                row += rows;
                (cells, rows)
            };
            if rows == 0 {
                placed.push((ask.window, WindowRegions::EMPTY));
                continue;
            }
            self.docked_in.push((ask.window, host));
            let docked = WindowRegions {
                // Its host's grid: it is inside its host's card (ADR 0298).
                origin: regions.origin,
                ..docked_regions(cells, ask.gutter)
            };
            placed.push((ask.window, docked));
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

    /// The row of `host` that says what goes with its composer's draft, inside the float between its
    /// text and its footer (ADR 0373). None while nothing does ([`Editor::set_attached`]), the
    /// composer does not float, or the host has too few rows for it.
    ///
    /// [`Editor::set_attached`]: crate::editor::Editor::set_attached
    pub fn attached(&self, host: WindowId) -> Option<CellRect> {
        let mut rows = self.around.attached.iter();
        rows.find_map(|(of, row)| (*of == host).then_some(*row))
    }

    /// The cells `docked` covers of its host's text: its float's, its edges among them (ADR 0308),
    /// or a request's line's, right above that float (ADR 0353). None for a docked window carved
    /// from its host's rows, or one laid out nowhere.
    pub fn floated(&self, docked: WindowId) -> Option<CellRect> {
        let mut floats = self.around.floats.iter();
        floats.find_map(|(of, cells)| (*of == docked).then_some(*cells))
    }

    /// The docked window lying over its host's text that the cell at `row` and `column` is in, a
    /// float or a request's line, and the part of it: its text, its gutter, or the float's edges
    /// ([`Part::Padding`]). It lies over its host, so it is found first.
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

/// What a host gives its docks, before its rows go round.
struct Plan {
    /// The text rows of the floating one, if it shows.
    floating: Option<usize>,
    /// The rows of a request's line above the float: none while it is carved.
    line: usize,
    /// The docks carved from the host's rows.
    carved: Vec<DockAsk>,
    /// The rows those need.
    least: usize,
    /// The rows the host has for them.
    room: usize,
}

impl Plan {
    /// The plan of `asks` in a host of `regions`.
    fn of(asks: &[DockAsk], regions: &WindowRegions) -> Self {
        let least = |asks: &mut dyn Iterator<Item = &DockAsk>| asks.map(|ask| ask.least).sum();
        let all = least(&mut asks.iter().filter(|ask| !ask.floats));
        let floating =
            (asks.iter().find(|ask| ask.floats)).and_then(|ask| float_rows(ask, regions, all));
        let line = (asks
            .iter()
            .find(|ask| ask.above_float && floating.is_some()))
        .map_or(0, |ask| ask.rows);
        let carved: Vec<DockAsk> = (asks.iter())
            .filter(|ask| !(ask.floats || ask.above_float && line > 0))
            .copied()
            .collect();
        let keep = floating.map_or(HOST_LEAST, |rows| rows + line + ABOVE_FLOAT + EDGE_ROWS);
        Self {
            floating,
            line,
            least: least(&mut carved.iter()),
            room: regions.text.rows.saturating_sub(keep),
            carved,
        }
    }
}

/// The text rows of the floating dock `ask` over a host of `regions` whose carved docks need
/// `least` rows: what the host has past those, the rows it keeps above the float and the float's
/// edges, up to what it asks. None where that is fewer than it needs, or the host is too narrow
/// for its gutter and a cell of text.
fn float_rows(ask: &DockAsk, regions: &WindowRegions, least: usize) -> Option<usize> {
    let past = least + ABOVE_FLOAT + EDGE_ROWS;
    let rows = ask.rows.min(regions.text.rows.saturating_sub(past));
    let columns = regions.area().columns.min(ask.within);
    let wide = columns.saturating_sub(ask.from) > 4 * SIDE + ask.gutter;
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

/// The part of a host's `area` that the float of `ask`, or a line above one, is laid out in: past
/// its margin, if it has one, to the end of its text's limit.
fn within(area: CellRect, ask: &DockAsk) -> CellRect {
    let from = ask.from.min(area.columns);
    CellRect {
        column: area.column + from,
        columns: area.columns.min(ask.within).saturating_sub(from),
        ..area
    }
}

/// The cells of a float of `rows` rows between its edges over `area`, a host's gutter and text,
/// whose bottom edge is on the row above `bottom`; and the cells of its gutter and text inside it.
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
