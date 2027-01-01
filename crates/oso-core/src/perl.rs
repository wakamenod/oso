//! Perl read line by line (ADR 0391): what each piece of a line is, and where its definitions start and end, for
//! highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's text at a time, and
//! runs nothing: what Perl code means may depend on code that ran before it, so some of this is a guess.
//!
//! - A line is read from the [`State`] the line before left: the quoted text, the POD or the heredocs that are open, and
//!   whether a value came last. Its size is fixed, and nothing looks past the line, so a pass costs what the text's
//!   length does.
//! - **A `/` starts a pattern where a value is to come,** and divides after one. After a word it may be either: a pattern
//!   then ends on its line, or the `/` divides, and after a name of the code's own it stands as a pattern does, with a
//!   blank before it and none after.
//! - **A wrong guess ends soon:** a line that starts with `sub NAME` or `package NAME` ends a pattern that is open, and one
//!   that starts with a POD word is POD, but in a heredoc or a `q{…}`, which hold such lines often.

use std::ops::Range;

mod definitions;
mod reader;
#[cfg(test)]
mod tests;
mod texts;
mod words;

pub use definitions::{Definition, Kind};
use reader::Reader;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// A line of POD, or of what follows `__END__`.
    Pod,
    /// The text of a POD heading, and its level.
    Heading(u8),
    /// A quoted text's part in this line, with its quotes, a pattern among them, or a line of a heredoc.
    String,
    /// `<<"WORD"`, and the line that ends it.
    Heredoc,
    Number,
    Keyword,
    /// `sub`, `package` and their kin, before the name they give.
    Definition,
    /// The name of a `sub` or a method.
    Defined,
    /// The name of a `package` or a class.
    Package,
    /// The name of a package elsewhere: one with a `::`, or after `use`.
    Type,
    /// What is called: a built-in, or a name before a `(` or after a `->`.
    Function,
    /// A name that stands for itself: before a `=>`, or alone in `{}`.
    Key,
    /// `$x`, `@x`, `%x`, `&x` and their like.
    Variable,
    /// `__PACKAGE__`, `STDERR` or another name in capitals, and a file handle in `<…>`.
    Constant,
    /// `{`, `[` or `(`, and how many `{` it is in.
    Open(u32),
    /// `}`, `]` or `)`, and how many `{` the one it ends is in.
    Close(u32),
    /// Signs, and a name that may be anything.
    Sign,
}

/// The most heredocs that one line starts: a further one is read as code.
const MOST_HEREDOCS: usize = 4;

/// A quoted text that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Quote {
    /// What ends it.
    close: char,
    /// What opens one in it, if it is a bracket.
    open: Option<char>,
    depth: u32,
    /// How many more parts come after it, as in `s{…}{…}`.
    more: u8,
    /// Whether letters may follow it, as in `/…/gi`.
    flags: bool,
    /// Whether it is a pattern, which a declaration ends.
    pattern: bool,
}

/// A heredoc that is open, or starts after the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Heredoc {
    /// The hash of its word; 0 is none.
    word: u64,
    /// Whether blanks may stand before the word that ends it.
    indented: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Text(Quote),
    /// Before a part of a text: after the `}` of `s{…}`, or after a `tr` at a line's end.
    Parts(Quote),
    /// The lines of a `format`.
    Format,
}

/// What came last, for what a `/` is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Before {
    /// A statement starts.
    #[default]
    Start,
    /// A sign after which a value comes: a `/` can be nothing but a pattern.
    Operator,
    /// `=~` or `split`, which take a pattern.
    Match,
    /// A word after which a value comes, or nothing, as after `return`.
    Word,
    /// A value, after which an operator comes.
    Value,
    /// A name that may be a function's.
    Name,
    /// The `}` of a block or of a value.
    Brace,
    /// `->`, before a method's name.
    Arrow,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    /// Whether POD is open, which code goes on after.
    pod: bool,
    /// Whether `__END__` or `__DATA__` came.
    ended: bool,
    before: Before,
    /// The heredocs that are open, the next one first.
    heredocs: [Heredoc; MOST_HEREDOCS],
    /// How many `{` are open.
    depth: u32,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as the
    /// next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    /// Whether a line starts in text that is not code: a quoted text, a heredoc, POD, a `format` or what follows
    /// `__END__`.
    pub(crate) fn is_in_text(&self) -> bool {
        self.inside != Inside::Code || self.pod || self.ended || self.heredocs[0].word != 0
    }

    pub(crate) fn is_in_heredoc(&self) -> bool {
        self.heredocs[0].word != 0
    }

    pub(crate) fn is_in_format(&self) -> bool {
        self.inside == Inside::Format
    }
}

/// Whether `text`, a line from column 0 on, starts a `sub` or a `package` with a name.
pub(crate) fn starts_definition(text: &[u8]) -> bool {
    reader::starts_definition(text)
}
