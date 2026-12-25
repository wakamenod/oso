//! The rectangles the floats are placed in (ADR 0315): the selected window while it has room for
//! one, the editing area, and the part of it beside the side window, which an ask's, a view's
//! (ADR 0315, as amended) and a picture's (ADR 0325) get.
//!
//! Must not depend on: the host; only the frame's layout is read.

use super::super::Editor;
use crate::frame::{CellRect, FLOAT_EDGE, PROMPT_COLUMNS, TELL_COLUMNS, WindowRegions};
use crate::window::WindowId;

/// The fewest rows of text a window gives a request's or a tell's float on it (ADR 0315): a
/// prompt's with one row of label, unsqueezed, its padding, gap and answer's row. In fewer it goes
/// on the editing area.
const ASK_ROWS: usize = 5;

/// The fewest columns a view takes beside the side window: a terminal's usual 80 and its padding.
const VIEW_COLUMNS: usize = 82;

impl Editor {
    /// The anchor of what the person's own command asks, whichever window is selected: the windows
    /// of the editing area beside the side window while it shows, while they have `least` columns
    /// and [`FLOAT_EDGE`] a side, and otherwise [`Self::area_anchor`].
    pub(super) fn ask_anchor(&self, least: usize) -> CellRect {
        self.wide_beside(least)
            .unwrap_or_else(|| self.area_anchor(least))
    }

    /// The anchor of a view, whichever window is selected: as an ask's, with [`VIEW_COLUMNS`], and
    /// otherwise the editing area, however narrow.
    pub(super) fn view_anchor(&self) -> CellRect {
        self.wide_beside(VIEW_COLUMNS)
            .unwrap_or_else(|| self.editing_area())
    }

    /// The editing area beside the side window, while that shows and leaves `least` columns and
    /// [`FLOAT_EDGE`] a side.
    fn wide_beside(&self, least: usize) -> Option<CellRect> {
        let side = self.frame.regions(self.side_window()?)?;
        (side.has_cells())
            .then(|| self.beside_side_window(self.editing_area()))?
            .filter(|beside| beside.columns >= least + 2 * FLOAT_EDGE)
    }

    /// The editing area, while it has `least` columns and [`FLOAT_EDGE`] a side, and otherwise the
    /// tiled area, over the browser area's pages.
    fn area_anchor(&self, least: usize) -> CellRect {
        let editing = self.editing_area();
        if editing.columns >= least + 2 * FLOAT_EDGE {
            editing
        } else {
            self.frame.tiled()
        }
    }

    /// A request's anchor: the selected tiled window's [`Self::whole_body`], the window it is
    /// about, while it has room for a prompt's float, or [`Self::area_anchor`].
    pub(super) fn request_anchor(&self) -> CellRect {
        self.with_room(self.whole_body(), PROMPT_COLUMNS)
    }

    /// A tell's or a card's anchor with no buffer float: a request's window, but its text alone,
    /// and above a composer that floats over it (ADR 0308), so that neither covers a draft, a
    /// request's line or a dock, whether the composer or its conversation is selected.
    pub(super) fn tell_anchor(&self) -> CellRect {
        let whole = self.whole_body();
        let anchor = self.with_room(whole, TELL_COLUMNS);
        let host = self.whole_window();
        let Some(regions) = self.regions(host).filter(|_| anchor == whole) else {
            return anchor;
        };
        let text = regions.text;
        let end = (self.covered_from(host)).unwrap_or(text.row + text.rows);
        CellRect {
            rows: end.saturating_sub(text.row).min(text.rows),
            ..whole
        }
    }

    /// `window` while it has `least` columns, [`FLOAT_EDGE`] a side and [`ASK_ROWS`] rows, or
    /// [`Self::area_anchor`].
    fn with_room(&self, window: CellRect, least: usize) -> CellRect {
        if window.columns >= least + 2 * FLOAT_EDGE && window.rows >= ASK_ROWS {
            window
        } else {
            self.area_anchor(least)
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

    /// A picture's anchor (ADR 0325): the editing area beside the side window, so that a float as
    /// large as a picture leaves that free, and from the area's start where that has fewer than
    /// [`PROMPT_COLUMNS`].
    pub(super) fn picture_anchor(&self) -> CellRect {
        let editing = self.editing_area();
        let Some(beside) = self.beside_side_window(editing) else {
            return editing;
        };
        if beside.columns >= PROMPT_COLUMNS {
            return beside;
        }
        CellRect {
            columns: (beside.column + beside.columns).saturating_sub(editing.column),
            ..editing
        }
    }

    /// The part of `editing`, the editing area, from the leftmost window beside the side window to
    /// the end of the rightmost. From a window's own column and to one's, as under cards a float is
    /// on the first one's grid, and the gaps take columns of the area from its end (ADR 0298).
    fn beside_side_window(&self, editing: CellRect) -> Option<CellRect> {
        let (side, end) = (self.side_window(), editing.column + editing.columns);
        let (first, end) = (self.frame.windows().iter())
            .filter(|(id, regions)| Some(*id) != side && regions.has_cells())
            .map(|(_, regions)| regions.outer())
            .filter(|window| window.column < end)
            .map(|window| (window.column, (window.column + window.columns).min(end)))
            .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)))?;
        let column = first.max(editing.column);
        Some(CellRect {
            column,
            columns: end.saturating_sub(column),
            ..editing
        })
    }
}
