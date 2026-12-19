//! The rectangles the floats are placed in (ADR 0315): the selected window while it has room for
//! one, the editing area, and the one a completion's float gets on a window too narrow for it
//! (ADR 0076, as amended).
//!
//! Must not depend on: the host; only the frame's layout is read.

use super::super::Editor;
use crate::frame::{COMPLETION_COLUMNS, CellRect, FLOAT_EDGE, LIST_COLUMNS, WindowRegions};

/// The fewest rows of text a window gives an ask's float on it (ADR 0315): a prompt's with one
/// row of label, unsqueezed, its padding, gap and answer's row. In fewer, as a docked
/// composer's, it goes on the editing area.
const ASK_ROWS: usize = 5;

impl Editor {
    /// The selected tiled window's gutter and text, under its header and above its modeline,
    /// as floats centre on both (ADR 0097, ADR 0315), while they have `least` columns and
    /// [`FLOAT_EDGE`] a side, and [`ASK_ROWS`] rows; the editing area otherwise, or the tiled
    /// area, over the browser area's pages, when the editing area is too narrow too.
    pub(super) fn ask_anchor(&self, least: usize) -> CellRect {
        let window = self.tiled_body();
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
        let window = self.tiled_body();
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

    /// The selected tiled window's gutter and text, or those of the one beneath the prompts.
    fn tiled_body(&self) -> CellRect {
        let WindowRegions { gutter, text, .. } = self.tiled_regions();
        CellRect {
            column: gutter.column,
            columns: gutter.columns + text.columns,
            ..text
        }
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
}
