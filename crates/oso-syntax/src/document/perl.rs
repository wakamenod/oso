//! Perl as a line reader's language ([`super::line_reader`], ADR 0391): `oso_core::perl`'s reader, and what its pieces are
//! drawn as.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::perl::State;
use oso_core::perl::{Definition, Kind, Token};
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
    /// What it is, and how much of its head was read: a key may change either.
    type Kind = (Kind, bool, u32);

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
        Some(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: match self.kind {
                Kind::Package => DefunKind::Module,
                Kind::Sub => DefunKind::Function,
                Kind::Heading(_) => DefunKind::Section,
            },
        }
    }
}

/// What a piece is drawn as: variables, signs and names that may be anything as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment | Token::Pod => Highlight::Comment,
        Token::Heading(_) => Highlight::Heading,
        Token::String | Token::Heredoc => Highlight::String,
        Token::Number | Token::Constant => Highlight::Constant,
        Token::Keyword | Token::Definition => Highlight::Keyword,
        Token::Defined | Token::Function => Highlight::Function,
        Token::Package | Token::Type => Highlight::Type,
        Token::Key => Highlight::Property,
        Token::Variable | Token::Open(_) | Token::Close(_) | Token::Sign => return None,
    })
}

#[cfg(test)]
mod tests;
