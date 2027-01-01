//! GraphQL read line by line, schemas and operations (ADR 0388): what each piece of a line is, and where its definitions
//! start and end, for highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's text at a
//! time, and knows no schema.
//!
//! - A line is read from the [`State`] the line before left: the `"""` text that is open, the definition it is in, and
//!   what the next name is. Its size is fixed, and nothing looks past the line, so a pass costs what the text's
//!   length does.
//! - A `"…"` ends with its line at the latest, so one being typed changes nothing past it. A line that starts at column
//!   0 as a definition does is one, whatever is still open before it.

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
    /// A string's text in this line, with its quotes, or a description's.
    String,
    Number,
    /// `type`, `query`, `on` and the like, where they mean that. The first of a definition is [`Self::Definition`].
    Keyword,
    /// The word a definition starts with.
    Definition,
    /// The name a definition gives: `User` in `type User`, `@auth` in `directive @auth`.
    Defined,
    /// `true`, `false`, `null`, or a value of an enum.
    Constant,
    Type,
    /// A field, or the name before its `:` in a selection.
    Field,
    /// An argument, or a key of an input object.
    Argument,
    /// `$name`.
    Variable,
    /// `@name`.
    Directive,
    /// The fragment a `...` spreads.
    Fragment,
    /// `{`, `[` or `(`, and how many brackets it is in.
    Open(u32),
    /// `}`, `]` or `)`, and how many brackets the one it ends is in.
    Close(u32),
    Sign,
}

/// What a definition's braces hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Body {
    /// What is asked for: an operation's, a fragment's, or `{` alone.
    #[default]
    Selection,
    /// Fields with their types: a type's, an interface's, an input's, a schema's.
    Fields,
    /// An enum's values.
    Values,
}

/// What the next name is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Next {
    /// A definition's word, or what is asked of the place: a field, a value of an enum, an argument.
    #[default]
    Name,
    /// The name of the definition.
    Defined,
    /// The `@name` that `directive` defines.
    DefinedDirective,
    /// A type, or several: after a `:`, `on`, `implements` or a union's `=`.
    Type,
    /// A value, after an argument's `:` or a default's `=`.
    Value,
    /// Where a directive may stand: `FIELD_DEFINITION | OBJECT`.
    Place,
}

/// What the parentheses at hand hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arguments {
    /// Names with their types, `(id: ID! = 1)`.
    Typed,
    /// Names with their values, `(id: 1)`.
    Given,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Whether a `"""` text is open.
    text: bool,
    body: Body,
    next: Next,
    /// What the `(` that is open holds.
    arguments: Option<Arguments>,
    /// How many `{` and `[` of a value are open, and of the innermost 64 whether each is a list, the innermost lowest.
    nested: u32,
    lists: u64,
    /// How many brackets are open in all.
    depth: u32,
    /// Whether what comes is past a definition's word, and so in its head or its braces.
    in_definition: bool,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as the
    /// next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    /// Whether a `"""` text is open.
    pub(crate) fn is_in_text(&self) -> bool {
        self.text
    }

    /// Whether it is in a definition and outside its brackets: what has none ends only with the next one.
    pub(crate) fn is_in_head(&self) -> bool {
        self.depth == 0 && self.in_definition
    }

    pub(crate) fn is_in_brackets(&self) -> bool {
        self.depth > 0
    }

    fn is_in_list(&self) -> bool {
        self.nested > 0 && self.lists & 1 == 1
    }
}

/// Whether `text`, a line from column 0 on, starts a definition: `type User {`.
pub(crate) fn starts_definition(text: &[u8]) -> bool {
    reader::starts_definition(text)
}
