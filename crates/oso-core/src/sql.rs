//! SQL read line by line, in PostgreSQL's, MySQL's, MariaDB's and SQLite's dialects at once (ADR
//! 0348): what each piece of a line is, and where a definition starts and ends, for highlighting,
//! the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one
//! line's text at a time, and knows no dialect.
//!
//! - A line is read from the [`State`] the line before left: the string, comment or `$tag$` that
//!   is open, what ends a statement, and how deep a routine's blocks are. Its size is fixed, and
//!   nothing looks past the line, so a pass costs what the text's length does.
//! - It checks nothing: a word it does not know is a name, and a clause it does not know costs no
//!   colours.
//! - Where the dialects disagree it guesses, the same way every time (ADR 0348's table).
//! - The code in `$tag$ … $tag$` is read as code, and the closing tag ends whatever is open in it,
//!   as PostgreSQL finds the tag before it reads the code.

use std::ops::Range;

mod definitions;
mod reader;
mod words;

pub use definitions::Definition;
use reader::Reader;

/// The longest `$tag$` read as one, with both its `$`: a longer one is not a tag.
const MAX_TAG: usize = 64;

/// The longest text MySQL's `DELIMITER` may name.
const MAX_DELIMITER: usize = 8;

/// The longest word that may be a known one.
const LONGEST_WORD: usize = 24;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    String,
    Number,
    /// `$1`, `:name`, `@name` or `?`.
    Parameter,
    /// The `$tag$` that opens or closes a string of code.
    DollarQuote,
    /// What ends a statement: `;`, or what `DELIMITER` named.
    Terminator,
    /// MySQL's `DELIMITER` and what it names, which its client reads.
    Directive,
    Keyword,
    /// The `CREATE` that starts a statement.
    Create,
    /// The word after it that says what it makes.
    Defines(Defines),
    Type,
    /// `NULL`, `TRUE`, `CURRENT_DATE` and the like.
    Constant,
    Name,
    /// A name in `"` or `` ` ``.
    QuotedName,
    /// A name before a `(`.
    Function,
    /// A name after `FROM`, `JOIN`, `INTO` or `UPDATE`.
    Table,
    /// A name after a `.`.
    Member,
    /// A part of the name of what a `CREATE` makes.
    DefinitionName,
    Punctuation,
    /// A row of the data that `COPY … FROM stdin` takes, up to its `\.`.
    Data,
}

/// What a `CREATE` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defines {
    Table,
    View,
    Index,
    Trigger,
    /// A function, a procedure, an aggregate or an event.
    Routine,
    /// A type or a domain.
    Type,
    /// A database, a schema, a sequence or an extension.
    Other,
}

/// What is still open where a line ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Comment,
    /// A string, or a name in quotes, up to `quote`; `escapes` in `E'…'`, where every `\` escapes.
    Quoted {
        quote: u8,
        escapes: bool,
        token: Token,
    },
}

/// A short text of ASCII kept in the state: a `$tag$`, or what `DELIMITER` named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Short<const N: usize> {
    len: u8,
    bytes: [u8; N],
}

impl<const N: usize> Default for Short<N> {
    fn default() -> Self {
        Self {
            len: 0,
            bytes: [0; N],
        }
    }
}

impl<const N: usize> Short<N> {
    /// `text`, or none if it is longer than it holds.
    fn new(text: &[u8]) -> Option<Self> {
        let mut bytes = [0; N];
        bytes.get_mut(..text.len())?.copy_from_slice(text);
        Some(Self {
            len: u8::try_from(text.len()).ok()?,
            bytes,
        })
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    /// Whether it is set, and `text` starts with it.
    fn starts(&self, text: &[u8]) -> bool {
        !self.is_empty() && text.starts_with(self.as_bytes())
    }
}

/// How far the name of what a `CREATE` makes has been read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Naming {
    #[default]
    None,
    /// After `CREATE`: what it makes is next.
    Made,
    /// After what it makes: a part of its name is next.
    Part,
    /// After a part: only a `.` goes on with it.
    Named,
}

/// How far a `COPY … FROM stdin` has been read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Copying {
    #[default]
    None,
    /// In a statement that starts with `COPY`.
    Statement,
    /// Past its `FROM stdin`.
    Stdin,
    /// Its data starts on the next line.
    Data,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    /// The `$tag$` whose code this is, if any.
    tag: Short<MAX_TAG>,
    /// What ends a statement in place of `;`, if MySQL's `DELIMITER` named it.
    delimiter: Short<MAX_DELIMITER>,
    /// How many of a routine's `BEGIN` and `CASE` are open.
    depth: u8,
    /// Whether the statement makes a routine, whose blocks count.
    routine: bool,
    /// Whether the word before was a routine's `END`.
    after_end: bool,
    /// Whether the statement, or the one in a routine's body, has begun.
    begun: bool,
    /// Whether a table's name is next.
    table_next: bool,
    /// Whether it is in a `FROM`'s list, where a table's name follows a `,`.
    in_from: bool,
    /// Whether a `.` was just read.
    after_dot: bool,
    naming: Naming,
    copying: Copying,
}

impl State {
    /// Whether nothing of a statement is open: a definition can only start here.
    fn between_statements(&self) -> bool {
        !self.begun && self.tag.is_empty() && self.depth == 0
    }

    /// Whether the next line starts inside a string, a comment, a `$tag$` or what `DELIMITER`
    /// named, so that a line that looks like a statement's start may be none.
    pub(crate) fn is_inside(&self) -> bool {
        self.is_kept() || !self.tag.is_empty() || !self.delimiter.is_empty()
    }

    /// Whether it is inside a `/* */` comment.
    pub(crate) fn is_in_comment(&self) -> bool {
        self.inside == Inside::Comment
    }

    /// Whether the next line starts inside a string, a comment or `COPY`'s data, whose text its
    /// blanks belong to.
    pub(crate) fn is_kept(&self) -> bool {
        self.inside != Inside::Code || self.copying == Copying::Data
    }

    fn end_statement(&mut self) {
        *self = Self {
            tag: self.tag,
            delimiter: self.delimiter,
            copying: if self.copying == Copying::Stdin {
                Copying::Data
            } else {
                Copying::None
            },
            ..Self::default()
        };
    }

    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut reader = Reader {
            state: self,
            line: line.as_bytes(),
            at: 0,
            piece,
        };
        if reader.state.copying == Copying::Data {
            reader.data();
        } else {
            reader.code();
        }
    }
}

#[cfg(test)]
mod tests;
