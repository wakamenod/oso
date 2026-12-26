//! XML as a line reader's language ([`super::line_reader`], ADR 0362): `oso_core::xml`'s reader, what
//! its pieces are drawn as, and the names of XML in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

use oso_core::syntax::{Defun, DefunKind, Highlight};
pub(super) use oso_core::xml::State;
use oso_core::xml::{Definition, Kind, Token};

use super::line_reader;

impl line_reader::Reader for State {
    type Definition = Definition;

    fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Highlight)) {
        State::read(self, line, |range, token| {
            if let Some(class) = class(token) {
                piece(range, class);
            }
        });
    }

    fn read_definitions(
        &mut self,
        line: (usize, &str),
        open: &mut Vec<Definition>,
        defined: impl FnMut(Definition),
    ) {
        State::read_definitions(self, line, open, defined);
    }
}

impl line_reader::Definition for Definition {
    type Kind = Kind;

    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn range_mut(&mut self) -> &mut Range<usize> {
        &mut self.range
    }

    fn name(&self) -> &Range<usize> {
        &self.name
    }

    fn name_mut(&mut self) -> &mut Range<usize> {
        &mut self.name
    }

    fn kind(&self) -> Kind {
        self.kind
    }

    fn listed(self) -> Option<Self> {
        Definition::listed(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: DefunKind::Element,
        }
    }
}

/// What a piece is drawn as, as in HTML (ADR 0157): text and signs as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::ElementName | Token::KeyName => Highlight::Function,
        Token::AttributeName(_) => Highlight::Property,
        Token::Value | Token::Quoted => Highlight::String,
        Token::Entity => Highlight::Constant,
        Token::InstructionMark | Token::Declaration | Token::CdataMark => Highlight::Keyword,
        Token::Open
        | Token::Close
        | Token::Opened(_)
        | Token::Emptied
        | Token::Closed(_)
        | Token::Equals
        | Token::Text
        | Token::Cdata
        | Token::Punctuation => return None,
    })
}

/// Whether `name`, a fence's or an Org block's language in lower case, names XML.
pub(super) fn names(name: &[u8]) -> bool {
    matches!(name, b"xml" | b"svg" | b"plist" | b"xsd" | b"xsl" | b"xslt")
}

#[cfg(test)]
mod tests;
