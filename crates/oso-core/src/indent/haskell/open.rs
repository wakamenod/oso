//! What Haskell's indentation rules keep of the text before a line: the blocks and brackets it may be
//! inside of (ADR 0375).
//!
//! Must not depend on: the rules; they keep these.

/// A block whose items each start at one column.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Block {
    pub(super) column: usize,
    /// Whether an item of it can have a `where`: all but a `do`'s.
    pub(super) takes_where: bool,
    /// Whether a `let` opened it, which an `in` ends.
    pub(super) is_let: bool,
    /// Whether the item at hand is the file's `module` line.
    pub(super) is_module: bool,
    /// Where what follows the item's last `=`, `<-` or `->` starts.
    pub(super) value: Option<usize>,
    /// The column of the item's first `=`.
    pub(super) equals: Option<usize>,
    /// The column of the last line of the item that starts with `|` or `=`.
    pub(super) mark: Option<usize>,
}

/// What a line may be inside of.
#[derive(Clone, Copy, Debug)]
pub(super) enum Open {
    Block(Block),
    Bracket {
        /// The column of the opener.
        column: usize,
        /// The indentation of its line.
        base: usize,
        /// The column of what follows it on its line, if anything does.
        first: Option<usize>,
        /// The indentation of the last line that started right in it, if one did, and whether that
        /// started with a `,`.
        line: Option<(usize, bool)>,
    },
}

/// What the text before leaves open, inside of which no code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Inside {
    Code,
    /// A string's gap: a `\` ended the line.
    Gap,
    /// A `"""` string.
    Lines,
    /// Comments this deep.
    Comment(usize),
}

/// What a line's last token asks of the next line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// Nothing: it may be another item.
    Whole,
    /// To go one level in, as after `do` or `=`.
    Opener,
    /// To go on, as after `+`: under what a bracket starts with, or in line with the line before if
    /// that goes on already.
    Operator,
}

/// The file's own block.
pub(super) fn file() -> Block {
    Block {
        takes_where: true,
        ..Block::default()
    }
}
