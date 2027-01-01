//! SCSS read line by line (ADR 0386): what each piece of a line is, and where its rules, mixins and functions
//! start and end, for highlighting and the outline to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's text at a
//! time, and knows no list of properties.
//!
//! - A line is read from the [`State`] the line before left: the comment or string that is open, the `#{…}` it
//!   is in, how deep in braces it is, and what its statement is. Its size is fixed, and nothing looks past the
//!   line, so a pass costs what the text's length does.
//! - Whether a statement is a selector or a property is told by what ends it on its line: `a:hover {` against
//!   `color: red;`. Where nothing does, by a blank after its `:` and the signs before it.
//! - A statement goes on to its `;`, `{` or `}`, as in SCSS, so a `;` that is missing spoils the one after.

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
    Comment,
    /// A string with its quotes, up to a `#{`, or the address in `url(…)`.
    String,
    /// `#{`, or the `}` that ends it.
    Interpolation,
    /// A number with its unit, or a colour: `#fff`.
    Number,
    /// `@word`, `!default`, and the words of an at-rule's head.
    Keyword,
    /// `true`, `false` or `null`.
    Constant,
    /// A tag in a selector.
    Tag,
    /// A class, an id, a placeholder, a pseudo-class or an attribute in a selector.
    Class,
    Property,
    /// `$name`.
    Variable,
    /// A function's name, or a mixin's.
    Call,
    /// Any other name.
    Name,
    /// `{`, and how many it is in.
    Open(u32),
    /// `}`, and how many the one it ends is in.
    Close(u32),
    Semicolon,
    Sign,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    Comment,
    String(u8),
}

/// What the statement at hand is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    /// One starts here.
    #[default]
    Start,
    /// An `@word` or a `$name` that starts one.
    Head,
    /// The head of `@mixin` or the like, whose name comes.
    Names,
    /// Another at-rule's head.
    Words,
    Selector,
    /// A property's name, before its `:`.
    Property,
    Value,
}

/// The most `#{…}`, one in another, that are followed: a further one is text.
const MAX_HOLES: usize = 4;

/// A `#{…}` the code is in, and what it goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hole {
    /// The quote of the string it is in.
    quote: Option<u8>,
    place: Place,
    brackets: u32,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    holes: [Option<Hole>; MAX_HOLES],
    place: Place,
    /// How many `(` and `[` are open in the statement at hand.
    brackets: u32,
    /// How many braces are open.
    depth: u32,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as the
    /// next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    /// A statement starts.
    fn starts(&mut self) {
        self.place = Place::Start;
        self.brackets = 0;
    }

    fn is_in_hole(&self) -> bool {
        self.holes[0].is_some()
    }
}
