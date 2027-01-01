//! A window's regions, and where its status row goes (ADR 0057, ADR 0112, ADR 0300).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{CellRect, MARGIN};
use crate::window::WindowId;

/// Where each tiled window's status row goes (ADR 0300): `[ui] window_line`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowLine {
    /// Its first row, above its gutter and text: the pane header.
    Header,
    /// Its last row, below its text and its docks: the modeline, as oso had it first. The
    /// core's default, so that a test lays windows out as before unless it asks for headers;
    /// the app's default, `[ui] window_line`'s, is [`Self::Header`] (ADR 0300, PR 3).
    #[default]
    Modeline,
}

/// The regions of one window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowRegions {
    /// The columns at the left of the text area, for line numbers (ADR 0097). None wide
    /// while they are off.
    pub gutter: CellRect,
    pub text: CellRect,
    /// Its status row, as wide as its gutter and text: its first row under
    /// [`WindowLine::Header`], its last under [`WindowLine::Modeline`] (ADR 0300). None for a
    /// docked window, or one too short for it.
    pub header: CellRect,
    /// The row over its gutter and text where the names of a table's columns stay while the rows under
    /// them scroll (ADR 0384): none while they are in the text. Its text then starts a row lower.
    pub names: CellRect,
    /// Its right column, its status row's too, while a window is to its right (ADR 0112).
    pub divider: Option<CellRect>,
    /// All its cells, as [`Self::outer`] says.
    pub(crate) outer: CellRect,
    /// Where the frame's cell `(0, 0)` is on its grid, in physical pixels, as
    /// [`Self::origin`] says.
    pub(crate) origin: [u32; 2],
}

impl WindowRegions {
    /// The gutter and the text area together, where floats centre, so the gutter's width
    /// never moves one (ADR 0097).
    pub fn area(&self) -> CellRect {
        CellRect {
            column: self.gutter.column,
            columns: self.gutter.columns + self.text.columns,
            ..self.text
        }
    }

    /// None, for a window the frame has no room for.
    pub(crate) const EMPTY: Self = Self {
        gutter: CellRect::EMPTY,
        text: CellRect::EMPTY,
        header: CellRect::EMPTY,
        names: CellRect::EMPTY,
        divider: None,
        outer: CellRect::EMPTY,
        origin: MARGIN,
    };

    /// Regions of `gutter` and `text` alone, which are all its cells: a float's, or a docked
    /// window's.
    pub(crate) fn bare(gutter: CellRect, text: CellRect) -> Self {
        Self {
            gutter,
            text,
            header: CellRect::EMPTY,
            names: CellRect::EMPTY,
            divider: None,
            outer: CellRect {
                column: gutter.column,
                columns: gutter.columns + text.columns,
                ..text
            },
            origin: MARGIN,
        }
    }

    /// Where the frame's cell `(0, 0)` is on its grid, in physical pixels: the frame's margin,
    /// or under cards an origin of its own, so that its cells start inside its card's padding
    /// (ADR 0298). A docked window has its host's.
    pub fn origin(&self) -> [u32; 2] {
        self.origin
    }

    /// Whether the frame had room for it: a window it has none for gets empty regions.
    pub(crate) fn has_cells(&self) -> bool {
        self.outer.rows > 0 && self.outer.columns > 0
    }

    /// All its cells: its status row, gutter, text and divider, and the rows it gives the
    /// windows docked in it, their padding and its footer, which lie under its text
    /// (ADR 0170).
    pub fn outer(&self) -> CellRect {
        self.outer
    }

    /// Its gutter and text, with the docks and footer under them (ADR 0170): all its cells but
    /// its status row and divider.
    pub fn body(&self) -> CellRect {
        let outer = self.outer;
        let top = self.text.row - self.names.rows;
        let below = self.header.rows > 0 && self.header.row >= self.text.row;
        let bottom = if below {
            self.header.row
        } else {
            outer.row + outer.rows
        };
        CellRect {
            row: top,
            column: self.gutter.column,
            rows: bottom.saturating_sub(top),
            columns: self.gutter.columns + self.text.columns,
        }
    }

    /// The same regions with the first row of its gutter and text for the names of a table's columns, or
    /// with that row given back (ADR 0384).
    pub(crate) fn with_names(self, names: bool) -> Self {
        if names == (self.names.rows > 0) {
            return self;
        }
        let moved = |rect: CellRect| match names {
            true => CellRect {
                row: rect.row + 1,
                rows: rect.rows.saturating_sub(1),
                ..rect
            },
            false => CellRect {
                row: rect.row - 1,
                rows: rect.rows + 1,
                ..rect
            },
        };
        Self {
            gutter: moved(self.gutter),
            text: moved(self.text),
            names: match names {
                true => CellRect {
                    rows: 1,
                    ..self.area()
                },
                false => CellRect::EMPTY,
            },
            ..self
        }
    }

    /// The same regions with the status row on top: the first row is the header, and the
    /// gutter and text start under it (ADR 0300).
    pub(crate) fn header_on_top(self) -> Self {
        let rows = self.header.rows;
        let down = |rect: CellRect| CellRect {
            row: rect.row + rows,
            ..rect
        };
        Self {
            gutter: down(self.gutter),
            text: down(self.text),
            header: CellRect {
                row: self.outer.row,
                ..self.header
            },
            ..self
        }
    }
}

/// Which part of a window a cell is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    Text,
    Gutter,
    /// Its status row: its header, or its modeline (ADR 0300).
    Header,
    /// The names of a table's columns, which stay over its text (ADR 0384).
    Names,
    Divider,
    /// A floating docked window's cells around its text: its edges (ADR 0308).
    Padding,
    /// The row under the windows docked in it.
    Footer,
}

/// A cell of the tiled area: the window and the part of it it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Hit {
    pub(crate) window: WindowId,
    pub(crate) part: Part,
}

#[cfg(test)]
mod tests;
