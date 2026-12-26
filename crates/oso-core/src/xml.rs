//! XML read line by line, in any vocabulary (ADR 0362): what each piece of a line is, and where the
//! elements that name themselves start and end, for highlighting, the outline and indentation to
//! share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads one
//! line's text at a time, and knows no schema.
//!
//! - A line is read from the [`State`] the line before left: what is open, and how many elements
//!   the line is in. Its size is fixed, and nothing looks past the line, so a pass costs what the
//!   text's length does, whatever is open or how deep.
//! - It checks nothing, and does not compare an end tag's name with its start tag's: the language
//!   server says what is wrong.
//! - A `<` in a tag starts the next tag, in an attribute's value too, where XML allows none. So a
//!   tag or a quote being typed changes nothing past the next tag.

use std::ops::Range;

mod definitions;
mod reader;

pub use definitions::{Definition, Kind};
use reader::Reader;

/// What a piece of a line is. Blanks are given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// A comment's part in this line, with its `<!--` and `-->`.
    Comment,
    /// The `<` of a start tag.
    Open,
    /// The `</` of an end tag.
    Close,
    /// An element's name, with its prefix, in either tag.
    ElementName,
    /// The name `key` where a property list has its keys, right in its outer dictionary.
    KeyName,
    /// An attribute's name, with its prefix, and whether its value may name the element.
    AttributeName(Names),
    Equals,
    /// An attribute's value, or its part in this line, with its quotes.
    Value,
    /// The `>` of a start tag, and how many elements that one is in.
    Opened(u32),
    /// The `/>` of an element with nothing in it.
    Emptied,
    /// The `>` of an end tag, and how many elements the one it ends is in.
    Closed(u32),
    /// An element's text, without the blanks around it.
    Text,
    /// A character's name or number: `&lt;`, `&#10;`.
    Entity,
    /// `<![CDATA[` or `]]>`.
    CdataMark,
    /// What is between them.
    Cdata,
    /// `<?` with the name after it, or `?>`.
    InstructionMark,
    /// `<!DOCTYPE`, `<!ENTITY` and the like, and `SYSTEM` or `PUBLIC` in one.
    Declaration,
    /// A quoted text in a declaration, or its part in this line.
    Quoted,
    /// Anything else.
    Punctuation,
}

/// How well an attribute's value names its element: the best one does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Names {
    #[default]
    Not,
    /// `key`.
    Key,
    /// `id`.
    Id,
    /// `name`.
    Name,
}

/// What a line starts inside of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Text,
    Comment,
    Cdata,
    Instruction,
    StartTag,
    EndTag,
    Declaration,
}

/// Where a document type's declaration is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Doctype {
    #[default]
    Outside,
    /// In `<!DOCTYPE …>`, not in its `[…]`.
    Head,
    /// In its `[…]`.
    Subset,
}

/// What a line leaves for the next: the start of a text's is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    inside: Inside,
    doctype: Doctype,
    /// The quote that is open in a tag or a declaration, or 0.
    quote: u8,
    /// Whether an attribute's `=` was just read.
    after_equals: bool,
    /// How many elements are open.
    depth: u32,
}

impl State {
    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives each piece's bytes in the line, ascending and apart, and
    /// what it is.
    pub fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Token)) {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        Reader {
            state: self,
            line: line.as_bytes(),
            at: 0,
            piece,
        }
        .line();
    }

    /// Whether the next line starts in a comment.
    pub(crate) fn is_in_comment(&self) -> bool {
        self.inside == Inside::Comment
    }

    /// Whether it starts in a quoted value.
    pub(crate) fn is_in_value(&self) -> bool {
        self.quote != 0
    }

    /// Whether it starts in what is read as it stands: a comment, a CDATA section, an instruction or
    /// a quoted value.
    pub(crate) fn is_inside(&self) -> bool {
        let verbatim = matches!(
            self.inside,
            Inside::Comment | Inside::Cdata | Inside::Instruction
        );
        verbatim || self.is_in_value()
    }

    /// Whether it starts in a tag, past its name.
    pub(crate) fn is_in_tag(&self) -> bool {
        matches!(self.inside, Inside::StartTag | Inside::EndTag)
    }

    /// Whether it starts in a document type's declaration.
    pub(crate) fn is_in_doctype(&self) -> bool {
        self.doctype != Doctype::Outside
    }
}

#[cfg(test)]
mod tests;
