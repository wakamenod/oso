//! LaTeX as a line reader's language ([`super::line_reader`], ADR 0389): `oso_core::latex`'s reader, and what its pieces are
//! drawn as.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::latex::State;
use oso_core::latex::{Definition, Token};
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
    /// Its level, and whether its title goes on: a key may change either.
    type Kind = (u8, bool);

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
        (self.level, self.titling)
    }

    fn listed(self) -> Option<Self> {
        Some(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: DefunKind::Section,
        }
    }
}

/// What a piece is drawn as. Math is no string, as the moves by expression would take its brackets for text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::Command => Highlight::Function,
        Token::Begin | Token::End | Token::Section(_) => Highlight::Keyword,
        Token::Environment => Highlight::Type,
        Token::Title => Highlight::Heading,
        Token::Math => Highlight::Constant,
        Token::Verbatim => Highlight::String,
        Token::Key => Highlight::Link,
        Token::TitleStart | Token::TitleEnd | Token::Open | Token::Close => return None,
    })
}

#[cfg(test)]
mod tests;
