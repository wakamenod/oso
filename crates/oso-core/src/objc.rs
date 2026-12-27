//! Objective-C read line by line, with the C and the C++ around it (ADR 0364): what each piece of
//! a line is, and where its classes, methods, functions and types start and end, for highlighting,
//! the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one
//! line's text at a time, and knows no framework and no macro's meaning.
//!
//! - A line is read from the [`State`] the line before left: the comment, the string or the
//!   directive that goes on, and the brackets that are open. Its size is fixed, and nothing looks
//!   past the line, so a pass costs what the text's length does.
//! - A string ends with its line, but for one whose line ends with `\` and C++'s `R"(…)"`, so one
//!   being typed changes nothing past it.
//! - Each branch of an `#if` starts with the brackets that were open at the `#if`, and a class starts
//!   with none, so that one of those missing does not spoil the rest of a file.
//! - A name's kind is told by its shape and by what is beside it.

use std::ops::Range;

mod definitions;
mod reader;
#[cfg(test)]
mod tests;
mod words;

pub use definitions::{Definition, Kind, Read};
use reader::Reader;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// A comment's part in this line, or the text of a `#pragma mark`.
    Comment,
    /// A string's or a character's part in this line with its quotes and its `@`, or an
    /// `#import`'s `<…>`.
    String,
    Number,
    /// A keyword, those with an `@` among them: `@interface`.
    Keyword,
    /// `#import` or another directive, or the name it defines or asks for.
    Directive,
    /// `YES`, `nil` or the like, or a name in capitals: `MAX_SIZE`.
    Constant,
    /// A type's keyword, or any other name that starts with a capital letter.
    Type,
    /// A name with arguments after it, a part of a method's name, or what a message says.
    Call,
    /// A name after a `.` or `->`.
    Property,
    /// Any other name.
    Name,
    /// `(`, `[` or `{`, and how many brackets it is in.
    Open(u32),
    /// `)`, `]` or `}`, and how many brackets the one it ends is in.
    Close(u32),
    Semicolon,
    Comma,
    Equals,
    /// Any other sign, and a directive's brackets.
    Operator,
}

/// The longest word between the `"` and the `(` of a `R"…(`, as C++ has it.
const MAX_WORD: usize = 16;

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Comment,
    /// A string whose line ended with `\`, by its quote.
    String(u8),
    /// A `R"…(`, by its word and that word's length.
    Raw([u8; MAX_WORD], u8),
}

/// The most `#if`s, one in another, whose branches are followed.
const MAX_BRANCHES: usize = 8;

/// The brackets that are open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Brackets {
    depth: u32,
    /// Which of the innermost 64 are `[`, a bit for each, the innermost the lowest.
    squares: u64,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    brackets: Brackets,
    /// The brackets at each `#if` that is open, the outermost first.
    branches: [Brackets; MAX_BRANCHES],
    /// How many `#if`s are open, those too deep to be followed among them.
    ifs: u32,
    /// Whether a directive goes on, its line before having ended with `\`.
    directive: bool,
    /// Whether a method's head goes on, up to its `{` or `;`.
    method: bool,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }
}
