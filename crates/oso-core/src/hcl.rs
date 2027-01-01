//! HCL read line by line, the language of Terraform's files (ADR 0387): what each piece of a line is, and where its
//! blocks start and end, for highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's text at a
//! time, and knows no block and no provider.
//!
//! - A line is read from the [`State`] the line before left: the comment or the heredoc that is open, the `${…}` it
//!   is in, and how deep in brackets it is. Its size is fixed, and nothing looks past the line, so a pass costs
//!   what the text's length does.
//! - A `"…"` ends with its line at the latest, so one being typed changes nothing past it. A heredoc goes on to the
//!   line that is its word alone.

use std::ops::Range;

mod definitions;
mod reader;
#[cfg(test)]
mod tests;

pub use definitions::Definition;
use reader::Reader;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// A string's text in this line, with its quotes, up to a `${` or `%{`. A heredoc's too.
    String,
    /// `${` or `%{`, with a `~`, or the `}` that ends it.
    Interpolation,
    Number,
    /// `for`, `in`, `if` and the like.
    Keyword,
    /// `true`, `false` or `null`.
    Constant,
    /// The word that a block starts with: `resource`.
    Block,
    /// A block's label.
    Label,
    /// A name before a `=`, or before a `:` in braces.
    Key,
    /// A name with arguments after it: `file(`.
    Call,
    /// The first name of what is referred to: `var` in `var.region`.
    Name,
    /// A name after a `.`.
    Attribute,
    /// `{`, `[` or `(`, and how many brackets it is in.
    Open(u32),
    /// `}`, `]` or `)`, and how many brackets the one it ends is in.
    Close(u32),
    /// `<<EOT`, or the word that ends the heredoc.
    Heredoc,
    Sign,
}

/// The most bytes kept of a heredoc's word.
const MAX_WORD: usize = 32;

/// The word that ends a heredoc. Of a longer one than is kept, the rest is told by its hash, so that no text of a
/// heredoc is taken for code for its word's length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Word {
    bytes: [u8; MAX_WORD],
    rest: u64,
    len: usize,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Comment,
    Quoted,
    Heredoc(Word),
}

/// How the next line goes on with what is before it, as far as its indentation cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoesOn {
    /// In no string or comment.
    No,
    Comment,
    /// With a heredoc, or the code in one.
    String,
}

/// The most `${…}`, one in another's string, that are followed: a further one is its string's text.
const MAX_HOLES: usize = 6;

/// A `${…}` the code is in, and what it goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hole {
    /// The heredoc it is in, or a quoted string.
    heredoc: Option<Word>,
    /// How many brackets are open in it.
    brackets: u32,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    holes: [Option<Hole>; MAX_HOLES],
    /// How many brackets are open, but for those in a `${…}`.
    depth: u32,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as the
    /// next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    pub(crate) fn goes_on(&self) -> GoesOn {
        match self.inside {
            Inside::Comment => GoesOn::Comment,
            Inside::Code if !self.is_in_hole() => GoesOn::No,
            _ => GoesOn::String,
        }
    }

    fn is_in_hole(&self) -> bool {
        self.holes[0].is_some()
    }
}

/// Whether `text`, a line from its first word on, starts a block: `resource "a" "b" {`.
pub(crate) fn starts_block(text: &[u8]) -> bool {
    reader::starts_block(text)
}
