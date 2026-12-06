//! How a window's rows are laid out: the cells each holds, and whether the rows a line goes on in
//! are indented.
//!
//! Must not depend on: the tree of rows, windows or the renderer.

use super::MIN_COLUMNS;
use crate::display_map::{DisplaySnapshot, LinePrefix};

/// Below this many text columns, a window on a buffer whose rows are indented does not wrap: a
/// row then holds an indent of six cells, as a call in a nested row takes, with the widest
/// cluster and the mark's column after it (ADR 0165).
pub(super) const INDENTING_COLUMNS: usize = MIN_COLUMNS + 5;

/// How a window's rows are laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Fit {
    /// The cells a row holds, its indent among them and the mark's column aside; `usize::MAX`
    /// when nothing wraps.
    pub(super) width: usize,
    /// Whether the rows a line goes on in are indented, by what `indent.rs` says.
    pub(super) indents: bool,
}

impl Fit {
    /// Nothing wraps.
    pub(super) const UNWRAPPED: Self = Self {
        width: usize::MAX,
        indents: false,
    };

    /// The layout in a window `columns` wide.
    pub(super) fn new(columns: usize, indents: bool) -> Self {
        let least = match indents {
            true => INDENTING_COLUMNS,
            false => MIN_COLUMNS,
        };
        let width = match columns < least {
            true => usize::MAX,
            false => columns - 1,
        };
        Self { width, indents }
    }

    pub(super) fn wraps(self) -> bool {
        self.width != usize::MAX
    }
}

impl Fit {
    /// The prefixes of logical line `line` of `display`: in a native transcript, its indent
    /// as the prefix of the rows it goes on in (ADR 0165); elsewhere the line's own (ADR 0237),
    /// each at most half a row where rows wrap, so that text keeps room.
    pub(super) fn prefix(self, display: &DisplaySnapshot, line: usize) -> LinePrefix {
        if self.indents {
            return LinePrefix {
                first: 0,
                rest: self.indent(display, line),
            };
        }
        let prefix = display.line_prefix(line);
        if !self.wraps() || prefix == LinePrefix::default() {
            return prefix;
        }
        let most = self.most();
        LinePrefix {
            first: prefix.first.min(most),
            rest: prefix.rest.min(most),
        }
    }

    /// The first of [`Fit::prefix`], read without the line's text: O(log n).
    pub(super) fn first_prefix(self, display: &DisplaySnapshot, line: usize) -> usize {
        if self.indents {
            return 0;
        }
        let first = display.first_line_prefix(line);
        if self.wraps() {
            first.min(self.most())
        } else {
            first
        }
    }
}
