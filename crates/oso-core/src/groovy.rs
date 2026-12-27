//! Groovy read line by line, a Gradle build file and a Jenkinsfile among it (ADR 0363): what each
//! piece of a line is, and where its blocks, types and methods start and end, for highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one
//! line's text at a time, and knows no library.
//!
//! - A line is read from the [`State`] the line before left: the comment or the string that is
//!   open, the `${…}` it is in, and how many brackets are open. Its size is fixed, and nothing looks past
//!   the line, so a pass costs what the text's length does.
//! - A `'…'`, `"…"` or `/…/` string ends with its line at the latest, so one being typed changes
//!   nothing past it. Only `'''`, `"""` and `$/` strings go on.
//! - A `/` starts a string where a value may stand and another `/` closes it on the line; else it
//!   divides. A name's kind is told by its shape and by what is beside it.

use std::ops::Range;

mod definitions;
mod reader;
#[cfg(test)]
mod tests;

pub use definitions::{Definition, Kind};
use reader::Reader;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// A comment's part in this line, or a script's `#!` line.
    Comment,
    /// A string's text in this line, with its quotes, up to a `$` that is code.
    String,
    /// A `$` before a name in a string, `${`, or the `}` that ends it.
    Interpolation,
    Number,
    Keyword,
    /// `true`, `false` or `null`, or a name in capitals: `MAX_SIZE`.
    Constant,
    /// `@` with the name after it.
    Annotation,
    /// Any other name that starts with a capital letter.
    Type,
    /// A name with arguments or a closure after it: `a(`, `a {`, `a 'b'`.
    Call,
    /// A name after a `.`.
    Property,
    /// A name before a `:`, a map's key, a named argument or a label.
    Key,
    /// Any other name.
    Name,
    /// `(`, `[` or `{`, and how many brackets it is in.
    Open(u32),
    /// `)`, `]` or `}`, and how many brackets the one it ends is in.
    Close(u32),
    Semicolon,
    Comma,
    Equals,
    /// Any other sign.
    Operator,
}

/// How a string is quoted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quote {
    Single,
    Double,
    TripleSingle,
    TripleDouble,
    Slash,
    DollarSlash,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Comment,
    String(Quote),
}

/// The most `${…}`, one in another's string, that are followed: a further one is its string's text.
const MAX_HOLES: usize = 4;

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    /// The `${…}` the code is in, the outermost first: the string of each, and how many braces are
    /// open in it.
    holes: [Option<(Quote, u32)>; MAX_HOLES],
    /// How many brackets are open, but for those in a `${…}`.
    depth: u32,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    /// Whether the next line starts inside a block comment.
    pub(crate) fn is_in_comment(&self) -> bool {
        self.inside == Inside::Comment && !self.is_in_hole()
    }

    /// Whether the next line starts inside a string, or in the `${…}` of one.
    pub(crate) fn is_in_string(&self) -> bool {
        matches!(self.inside, Inside::String(_)) || self.is_in_hole()
    }

    fn is_in_hole(&self) -> bool {
        self.holes.iter().any(Option::is_some)
    }
}
