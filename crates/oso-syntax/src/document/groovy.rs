//! Groovy as a line reader's language ([`super::line_reader`], ADR 0363): `oso_core::groovy`'s
//! reader, what its pieces are drawn as, and the names of Groovy in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::groovy::State;
use oso_core::groovy::{Definition, Kind, Token};
use oso_core::syntax::{Defun, DefunKind, Highlight};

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
    type Kind = (Kind, u32, bool);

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

    fn kind(&self) -> Self::Kind {
        self.read_so_far()
    }

    fn listed(self) -> Option<Self> {
        Definition::listed(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: match self.kind {
                Kind::Type => DefunKind::Type,
                Kind::Interface => DefunKind::Interface,
                Kind::Method => DefunKind::Method,
                Kind::Block => DefunKind::Block,
            },
        }
    }
}

/// What a piece is drawn as, as in Java and Kotlin: names and signs as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::String => Highlight::String,
        Token::Keyword => Highlight::Keyword,
        Token::Number | Token::Constant => Highlight::Constant,
        Token::Annotation => Highlight::Macro,
        Token::Type => Highlight::Type,
        Token::Call => Highlight::Function,
        Token::Property | Token::Key => Highlight::Property,
        Token::Name
        | Token::Interpolation
        | Token::Open(_)
        | Token::Close(_)
        | Token::Semicolon
        | Token::Comma
        | Token::Equals
        | Token::Operator => return None,
    })
}

/// Whether `name`, a fence's or an Org block's language in lower case, names Groovy.
pub(super) fn names(name: &[u8]) -> bool {
    matches!(name, b"groovy" | b"gradle" | b"jenkinsfile")
}

#[cfg(test)]
mod tests;
