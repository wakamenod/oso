//! How a window's rows are laid out: the cells each holds, on a line drawn at a scale too
//! (ADR 0246), and whether the rows a line goes on in are indented.
//!
//! Must not depend on: the tree of rows, windows or the renderer.

use super::MIN_COLUMNS;
use crate::display_map::{DisplaySnapshot, LinePrefix};

/// Below this many text columns, a window on a buffer whose rows are indented does not wrap: a
/// row then holds an indent of six cells, as a call in a nested row takes, with the widest
/// cluster and the mark's column after it (ADR 0165).
pub(super) const INDENTING_COLUMNS: usize = MIN_COLUMNS + 5;

/// A window's width in its cells, and in the cells of a line drawn at a scale, which are wider
/// (ADR 0246): as many of those as fit its pixels, `floor(columns × cell width / scaled cell
/// width)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Columns {
    pub(crate) base: usize,
    pub(crate) scaled: usize,
}

impl From<usize> for Columns {
    fn from(columns: usize) -> Self {
        Self::uniform(columns)
    }
}

impl Columns {
    /// `columns` cells, a scaled line's as many, as where scaled cells are as wide.
    pub(crate) fn uniform(columns: usize) -> Self {
        Self {
            base: columns,
            scaled: columns,
        }
    }
}

/// Where a buffer's rows break.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WrapRule {
    /// After spaces and between CJK, as `breaks.rs` says (ADR 0100).
    #[default]
    Words,
    /// As words, the rows a line goes on in indented: a native session's transcript
    /// (ADR 0165).
    Indented,
    /// Where the next cluster does not fit in a row of at most this many cells, as a terminal
    /// wraps: a terminal's copy, at its terminal's columns (ADR 0268, step 2).
    Column(usize),
}

/// How a window's rows are laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Fit {
    /// The cells a row holds, its indent among them and the mark's column aside; `usize::MAX`
    /// when nothing wraps.
    pub(super) width: usize,
    /// Those of a row of a line drawn at a scale, in its own cells; `usize::MAX` when nothing
    /// wraps.
    pub(super) scaled: usize,
    /// Where its rows break, and whether the rows a line goes on in are indented, by what
    /// `indent.rs` says.
    pub(super) rule: WrapRule,
}

impl Fit {
    /// Nothing wraps.
    pub(super) const UNWRAPPED: Self = Self {
        width: usize::MAX,
        scaled: usize::MAX,
        rule: WrapRule::Words,
    };

    /// The layout in a window `columns` wide. Whether rows wrap its own cells say; a scaled
    /// line's rows hold at least [`MIN_COLUMNS`] less the mark's of its cells, which a window
    /// narrower than a few more cells cuts at its edge.
    /// A row at a column holds at most that many cells and at most the window's.
    pub(super) fn new(columns: impl Into<Columns>, rule: WrapRule) -> Self {
        let columns = columns.into();
        let least = match rule {
            WrapRule::Indented => INDENTING_COLUMNS,
            WrapRule::Words | WrapRule::Column(_) => MIN_COLUMNS,
        };
        if columns.base < least {
            return Self {
                rule,
                ..Self::UNWRAPPED
            };
        }
        // A row at a column may fill the window, which then draws it with no mark, as the
        // terminal drew it; a narrower one keeps the mark's cell.
        let (most, mark) = match rule {
            WrapRule::Column(column) => (column.max(1), 0),
            WrapRule::Words | WrapRule::Indented => (usize::MAX, 1),
        };
        Self {
            width: (columns.base - mark).min(most),
            scaled: (columns.scaled.max(MIN_COLUMNS) - mark).min(most),
            rule,
        }
    }

    /// Whether the rows a line goes on in are indented (`indent.rs`).
    pub(super) fn indents(self) -> bool {
        self.rule == WrapRule::Indented
    }

    /// Whether a row breaks where the next cluster does not fit, not after a space.
    pub(super) fn at_column(self) -> bool {
        matches!(self.rule, WrapRule::Column(_))
    }

    /// The layout of a line drawn at a scale if `scaled`: its rows hold the scaled width.
    pub(super) fn at(self, scaled: bool) -> Self {
        match scaled {
            true => Self {
                width: self.scaled,
                ..self
            },
            false => self,
        }
    }

    /// The layout of display line `line` of `display`, [`Fit::at`] its scale. O(1) where scaled
    /// rows hold as many cells or none is scaled, else O(log n).
    pub(super) fn of_line(self, display: &DisplaySnapshot, line: usize) -> Self {
        match self.scaled != self.width && display.line_scaled(line) {
            true => self.at(true),
            false => self,
        }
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
        let fit = self.of_line(display, line);
        if fit.indents() {
            return LinePrefix {
                first: 0,
                rest: fit.indent(display, line),
            };
        }
        let prefix = display.line_prefix(line);
        if !fit.wraps() || prefix == LinePrefix::default() {
            return prefix;
        }
        let most = fit.most();
        LinePrefix {
            first: prefix.first.min(most),
            rest: prefix.rest.min(most),
        }
    }

    /// The first of [`Fit::prefix`], read without the line's text: O(log n).
    pub(super) fn first_prefix(self, display: &DisplaySnapshot, line: usize) -> usize {
        if self.indents() {
            return 0;
        }
        let first = display.first_line_prefix(line);
        if self.wraps() {
            first.min(self.of_line(display, line).most())
        } else {
            first
        }
    }
}
