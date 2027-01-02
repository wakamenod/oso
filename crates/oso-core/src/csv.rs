//! Text in columns read line by line (ADR 0384): which separator parts a file's fields, and what each
//! piece of a line is, for highlighting and the table to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's
//! text at a time.
//!
//! - A line is read from the [`State`] the line before left. Its size is fixed, and no byte is read
//!   twice, so a pass costs what the text's length does, however the text is crafted.
//! - **RFC 4180's quotes:** a `"` that starts a field opens it, `""` in it is one `"`, and it goes on over
//!   lines until the next one alone. Any other `"` is a character, as in `5" pipe`.
//! - It checks nothing and changes nothing: rows may have any number of fields.

use std::ops::Range;

mod cells;
mod guess;
mod listing;
mod number;
mod order;
mod place;
#[cfg(test)]
mod tests;
mod words;
mod written;

pub(crate) use cells::{Cell, Cells, value};
pub use guess::{GUESS_BYTES, guess};
pub use listing::NotListed;
pub(crate) use listing::{Grouped, Listed, Wanted, is_same_row};
pub(crate) use order::Direction;
pub(crate) use place::Place;
use words::Words;
pub(crate) use written::{place_in_field, read_value, write_value};

/// Whether `field`, its quotes included if it has any, is a number in a text of this `separator`.
pub(crate) fn is_number(field: &[u8], separator: Separator) -> bool {
    let inner = (field.strip_prefix(b"\"")).and_then(|field| field.strip_suffix(b"\""));
    number::is_number(inner.unwrap_or(field), separator.byte())
}

/// What parts the fields of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Separator {
    Comma,
    Semicolon,
    Tab,
    Bar,
}

impl Separator {
    /// Each separator once.
    pub const ALL: [Self; 4] = [Self::Comma, Self::Semicolon, Self::Tab, Self::Bar];

    /// Its byte in a file.
    pub const fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
            Self::Bar => b'|',
        }
    }

    /// Its name in a prompt and in the header.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Comma => "comma",
            Self::Semicolon => "semicolon",
            Self::Tab => "tab",
            Self::Bar => "bar",
        }
    }

    /// The separator with exactly this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|separator| separator.name() == name)
    }
}

/// How a text in columns is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Form {
    pub separator: Separator,
    /// Whether the first row names the columns.
    pub header: bool,
}

/// What a piece of a line is. The other text of a field is given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// The line `sep=;` that a file may start with, which names its separator.
    Names,
    /// A separator, or a quote that opens or closes a field.
    Mark,
    /// A field's text in the first row, where it names the columns.
    Header,
    /// A field that is a number.
    Number,
}

/// Where in the text a line is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    /// At its first line.
    #[default]
    Start,
    /// In the row that names the columns, or before it.
    Header,
    Rows,
}

/// What a line leaves for the next, in a text whose separator is the byte `SEPARATOR` and whose first
/// row names its columns if `HEADER`. The start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State<const SEPARATOR: u8, const HEADER: bool> {
    part: Part,
    /// Whether a quoted field goes on.
    quoted: bool,
}

impl<const SEPARATOR: u8, const HEADER: bool> State<SEPARATOR, HEADER> {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as
    /// the next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Token)) {
        let line = without_break(line);
        let text = line.as_bytes();
        if self.part == Part::Start {
            self.part = if HEADER { Part::Header } else { Part::Rows };
            if named_separator(line).is_some() {
                piece(0..text.len(), Token::Names);
                return;
            }
        }
        // A blank line is no row.
        if text.is_empty() {
            return;
        }
        let header = self.part == Part::Header;
        let mut give = |range: Range<usize>, token: Token| {
            if !range.is_empty() {
                piece(range, token);
            }
        };
        let mut at = 0;
        loop {
            let goes_on = std::mem::take(&mut self.quoted);
            if goes_on || text.get(at) == Some(&b'"') {
                let start = if goes_on { at } else { at + 1 };
                if !goes_on {
                    give(at..start, Token::Mark);
                }
                let close = closing_quote(text, start);
                let end = close.unwrap_or(text.len());
                if header {
                    give(start..end, Token::Header);
                } else if !goes_on
                    && close.is_some()
                    && number::is_number(&text[start..end], SEPARATOR)
                {
                    give(start..end, Token::Number);
                }
                if close.is_none() {
                    self.quoted = true;
                    return;
                }
                give(end..end + 1, Token::Mark);
                at = end + 1;
                // What follows a closing quote belongs to the field, though no quote should have it.
                let end = next(text, at, SEPARATOR);
                if header {
                    give(at..end, Token::Header);
                }
                at = end;
            } else {
                let end = next(text, at, SEPARATOR);
                if header {
                    give(at..end, Token::Header);
                } else if number::is_number(&text[at..end], SEPARATOR) {
                    give(at..end, Token::Number);
                }
                at = end;
            }
            if at == text.len() {
                break;
            }
            give(at..at + 1, Token::Mark);
            at += 1;
        }
        self.part = Part::Rows;
    }
}

/// `line` without its line break, `\n` or `\r\n`.
pub(crate) fn without_break(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// The separator that `line`, a text's first, names, as `sep=;` does.
pub(crate) fn named_separator(line: &str) -> Option<Separator> {
    let (word, named) = line.split_at_checked(4)?;
    let &[byte] = named.as_bytes() else {
        return None;
    };
    (Separator::ALL.into_iter())
        .find(|separator| separator.byte() == byte && word.eq_ignore_ascii_case("sep="))
}

/// Where the next `byte` is from `at` on, or the line's end.
fn next(text: &[u8], at: usize, byte: u8) -> usize {
    let found = text[at..].iter().position(|&one| one == byte);
    found.map_or(text.len(), |found| at + found)
}

/// Where the quote is that closes a field whose text goes on at `at`, if it is in the line.
fn closing_quote(text: &[u8], mut at: usize) -> Option<usize> {
    loop {
        at = next(text, at, b'"');
        if at == text.len() {
            return None;
        }
        if text.get(at + 1) != Some(&b'"') {
            return Some(at);
        }
        at += 2;
    }
}
