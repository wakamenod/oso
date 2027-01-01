//! LaTeX read line by line (ADR 0389): what each piece of a line is, and where its sections start and end, for
//! highlighting, the outline and indentation to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one line's text at a
//! time, and follows no macro.
//!
//! - TeX has no fixed syntax: a macro may change it. This reads what nearly every document has: commands, environments,
//!   math, comments and text that is taken as it stands.
//! - A line is read from the [`State`] the line before left. Its size is fixed, and nothing looks past the line, so a
//!   pass costs what the text's length does.
//! - Math between `$` signs ends with the braces it stands in, and it and a section's title end at a blank line at the
//!   latest, as in TeX. So one being typed spoils its own paragraph alone, and one half in a macro that macro.

use std::ops::Range;

mod definitions;
mod reader;
#[cfg(test)]
mod tests;

pub use definitions::Definition;
use reader::Reader;

/// What a piece of a line is. Text in none is given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Comment,
    /// `\name`, or a `\` and a sign: `\%`.
    Command,
    /// `\begin`.
    Begin,
    /// `\end`.
    End,
    /// The name of an environment, in its braces.
    Environment,
    /// A command that starts a section, and how deep its kind is: 0 is a part.
    Section(u8),
    /// The brace that opens a section's title, and the one that ends it.
    TitleStart,
    TitleEnd,
    /// A title's text in this line.
    Title,
    /// Math, with the signs around it.
    Math,
    /// Text taken as it stands: that of `verbatim` and the like, and `\verb|…|`.
    Verbatim,
    /// What a command names: a label, a source, a file, a package, an address.
    Key,
    /// A `{` or a `}` of the text, but for those around what is given as a piece.
    Open,
    Close,
}

/// The most environments a document defines that are known: a further one is read as text.
const MAX_DEFINED: usize = 32;

/// What an environment takes what it holds for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Takes {
    Text,
    Math,
    AsItStands,
}

/// What math ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Math {
    Dollar,
    Dollars,
    Parenthesis,
    Bracket,
    Environment,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Text,
    Math(Math),
    /// An environment of text as it stands, by the hash of its name.
    Verbatim(u64),
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    /// How many braces are open in math.
    braces: u8,
    /// How many braces of a `\text{…}` in math are open.
    boxed: u8,
    /// How many braces of a section's title are open.
    title: u8,
    /// The environments of text as it stands that the document defined, by the hashes of their names; 0 is none.
    defined: [u64; MAX_DEFINED],
    /// Between `\ExplSyntaxOn` and `\ExplSyntaxOff`, where `_` and `:` are letters.
    expl: bool,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it leaves as the
    /// next line's. Gives each piece's bytes in the line, ascending and apart, and what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        Reader::new(self, line, piece).line();
    }

    /// Takes what the document defined up to `before`.
    pub(crate) fn knows(&mut self, before: &Self) {
        self.defined = before.defined;
    }

    /// What the environment `name` takes what it holds for, as far as the text before says.
    pub(crate) fn takes(&self, name: &str) -> Takes {
        reader::takes(self, name.as_bytes())
    }

    pub(crate) fn is_as_it_stands(&self) -> bool {
        matches!(self.inside, Inside::Verbatim(_))
    }

    /// Whether it is in math that stands on lines of its own, and not in a paragraph's.
    pub(crate) fn is_in_displayed_math(&self) -> bool {
        matches!(
            self.inside,
            Inside::Math(Math::Dollars | Math::Bracket | Math::Environment)
        )
    }
}

/// Whether `text`, a line from column 0 on, starts a section: `\section{`.
pub(crate) fn starts_section(text: &[u8]) -> bool {
    reader::starts_section(text)
}
