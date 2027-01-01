//! HCL as a line reader's language ([`super::line_reader`], ADR 0387): `oso_core::hcl`'s reader, and what its pieces are
//! drawn as.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::hcl::State;
use oso_core::hcl::{Definition, Token};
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
    type Kind = ();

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

    fn kind(&self) -> Self::Kind {}

    fn listed(self) -> Option<Self> {
        Some(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: DefunKind::Block,
        }
    }
}

/// What a piece is drawn as: what is referred to, and signs, as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::String | Token::Label | Token::Heredoc => Highlight::String,
        Token::Number | Token::Constant => Highlight::Constant,
        Token::Keyword | Token::Block => Highlight::Keyword,
        Token::Key => Highlight::Property,
        Token::Call => Highlight::Function,
        Token::Interpolation
        | Token::Name
        | Token::Attribute
        | Token::Open(_)
        | Token::Close(_)
        | Token::Sign => return None,
    })
}

#[cfg(test)]
mod tests;
