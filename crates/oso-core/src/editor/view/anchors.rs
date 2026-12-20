//! The rectangles the floats are placed in (ADR 0315): the selected window while it has room for
//! one, the editing area, the one a completion's float gets on a window too narrow for it
//! (ADR 0076, as amended), and the part of the editing area a picture's gets (ADR 0325).
//!
//! Must not depend on: the host; only the frame's layout is read.

use super::super::Editor;
use crate::frame::{
    COMPLETION_COLUMNS, CellRect, FLOAT_EDGE, LIST_COLUMNS, PROMPT_COLUMNS, TELL_COLUMNS,
    WindowRegions,
};
use crate::window::WindowId;

/// The fewest rows of text a window gives an ask's float on it (ADR 0315): a prompt's with one
/// row of label, unsqueezed, its padding, gap and answer's row. In fewer it goes on the editing
/// area.
const ASK_ROWS: usize = 5;

impl Editor {
    /// An ask's anchor: the selected tiled window's [`Self::whole_body`], while it has `least`
    /// columns and [`FLOAT_EDGE`] a side, and [`ASK_ROWS`] rows; the editing area otherwise, or
    /// the tiled area, over the browser area's pages, when the editing area is too narrow too.
    pub(super) fn ask_anchor(&self, least: usize) -> CellRect {
        self.with_room(self.whole_body(), least)
    }

    /// A tell's or a card's anchor with no buffer float: an ask's window, but its text alone, and
    /// above a composer that floats over it (ADR 0308), so that neither covers a draft, a
    /// request's line or a dock, whether the composer or its conversation is selected.
    pub(super) fn tell_anchor(&self) -> CellRect {
        let whole = self.whole_body();
        let anchor = self.with_room(whole, TELL_COLUMNS);
        let host = self.whole_window();
        let Some(regions) = self.regions(host).filter(|_| anchor == whole) else {
            return anchor;
        };
        let text = regions.text;
        let end = (self.floating_dock(host)).map_or(text.row + text.rows, |float| float.row);
        CellRect {
            rows: end.saturating_sub(text.row).min(text.rows),
            ..whole
        }
    }

    /// `window` while it has `least` columns, [`FLOAT_EDGE`] a side and [`ASK_ROWS`] rows, or
    /// the area an ask falls back to.
    fn with_room(&self, window: CellRect, least: usize) -> CellRect {
        if window.columns >= least + 2 * FLOAT_EDGE && window.rows >= ASK_ROWS {
            window
        } else {
            let editing = self.editing_area();
            if editing.columns >= least + 2 * FLOAT_EDGE {
                editing
            } else {
                self.frame.tiled()
            }
        }
    }

    /// A completion's anchor (ADR 0076, as amended): a list's, but for a selected window in the
    /// editing area too narrow for its [`COMPLETION_COLUMNS`] and [`FLOAT_EDGE`] a side. Then it
    /// is the window's rows over that many columns, or the editing area's where it has fewer,
    /// centred on the window and moved in from the editing area's edges: the float goes past the
    /// window's edges, and not over a page beside it or the frame's edge.
    pub(super) fn completion_anchor(&self) -> CellRect {
        let least = COMPLETION_COLUMNS + 2 * FLOAT_EDGE;
        let window = self.whole_body();
        let editing = self.editing_area();
        let end = editing.column + editing.columns;
        if window.columns >= least
            || window.rows < ASK_ROWS
            || window.column + window.columns > end
            || editing.columns < LIST_COLUMNS + 2 * FLOAT_EDGE
        {
            return self.ask_anchor(LIST_COLUMNS);
        }
        let columns = least.min(editing.columns);
        let centred = (window.column + window.columns / 2).saturating_sub(columns / 2);
        CellRect {
            column: centred.clamp(editing.column, end - columns),
            columns,
            ..window
        }
    }

    /// The selected tiled window, or the one beneath the prompts: its host for a docked one, as a
    /// session's composer.
    fn whole_window(&self) -> WindowId {
        let id = self.tiled().0.id();
        self.dock_host(id).unwrap_or(id)
    }

    /// [`Self::whole_window`]'s gutter and text with its docks and footer, under its header and
    /// above its modeline, as floats centre on both (ADR 0097, ADR 0315). So a float opens in one
    /// place from a conversation and from its composer, however tall the draft is.
    fn whole_body(&self) -> CellRect {
        (self.regions(self.whole_window()))
            .unwrap_or(&WindowRegions::EMPTY)
            .body()
    }

    /// The tiled area less the browser area at its right (ADR 0234, ADR 0315), below the top
    /// row's headers as the tiled area is, so no float and no shadow cut to it reaches a page
    /// there. The tiled area while the browser area has no cells, or leaves no room.
    pub(super) fn editing_area(&self) -> CellRect {
        let tiled = self.frame.tiled();
        let area = (self.area_windows().into_iter())
            .filter_map(|id| self.frame.regions(id))
            .filter(|regions| regions.has_cells())
            .map(|regions| regions.outer().column)
            .min();
        match area {
            Some(column) if column > tiled.column => CellRect {
                columns: column - tiled.column,
                ..tiled
            },
            _ => tiled,
        }
    }

    /// A picture's anchor (ADR 0325): the editing area from the leftmost window beside the side
    /// window to the end of the rightmost, so that a float as large as a picture leaves the side
    /// window free, and from its start where that has fewer than [`PROMPT_COLUMNS`]. From a
    /// window's own column and to one's, as under cards the float is on the first one's grid, and
    /// the gaps take columns of the area from its end (ADR 0298).
    pub(super) fn picture_anchor(&self) -> CellRect {
        let editing = self.editing_area();
        let (side, end) = (self.side_window(), editing.column + editing.columns);
        let beside = (self.frame.windows().iter())
            .filter(|(id, regions)| Some(*id) != side && regions.has_cells())
            .map(|(_, regions)| regions.outer())
            .filter(|window| window.column < end)
            .map(|window| (window.column, (window.column + window.columns).min(end)))
            .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)));
        let Some((first, end)) = beside else {
            return editing;
        };
        let column = match first + PROMPT_COLUMNS <= end {
            true => first.max(editing.column),
            false => editing.column,
        };
        CellRect {
            column,
            columns: end.saturating_sub(column),
            ..editing
        }
    }
}
