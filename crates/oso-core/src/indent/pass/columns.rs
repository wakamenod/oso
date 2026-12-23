//! The display columns of a line's bytes, for the lexers that line text up with a column on
//! the line (ADR 0115, ADR 0215): Rust's, Ruby's, C's, Bash's and
//! Python's.
//!
//! Must not depend on: `buffer` or `editor`; it reads one line's text.

use crate::display_map::{CellKind, Clusters, TabWidth};

/// The display column `text` ends at, starting at `column`.
pub(in crate::indent) fn width(text: &str, column: usize, tab_width: TabWidth) -> usize {
    if text.is_ascii() && !text.contains('\t') {
        return column.saturating_add(text.len());
    }
    Clusters::new(text).fold(column, |column, (_, _, kind, cells)| match kind {
        CellKind::Tab => tab_width.next_stop(column),
        _ => column.saturating_add(cells),
    })
}

/// The display columns of a line's bytes, read forward from the indentation the command gives
/// the line.
pub(in crate::indent) struct Columns<'a> {
    text: &'a str,
    at: usize,
    column: usize,
    tab: TabWidth,
}

impl<'a> Columns<'a> {
    /// Columns for `text`, whose byte `lead`, past its indentation, is at column `indent`.
    pub(in crate::indent) fn new(text: &'a str, lead: usize, indent: usize, tab: TabWidth) -> Self {
        Self {
            text,
            at: lead,
            column: indent,
            tab,
        }
    }

    /// The column byte `offset` of the line starts at; `offset` at or past the last asked.
    pub(in crate::indent) fn at(&mut self, offset: usize) -> usize {
        if offset > self.at
            && let Some(piece) = self.text.get(self.at..offset)
        {
            self.column = width(piece, self.column, self.tab);
            self.at = offset;
        }
        self.column
    }
}
