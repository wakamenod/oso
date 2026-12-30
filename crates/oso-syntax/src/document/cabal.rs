//! `.cabal` files as a line reader's language ([`super::line_reader`], ADR 0375, step 6): `oso_core::cabal`'s
//! reader, what its pieces are drawn as, and its name in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::cabal::State;
use oso_core::cabal::{Section, Token};
use oso_core::syntax::{Defun, DefunKind, Highlight};

use super::line_reader;

impl line_reader::Reader for State {
    type Definition = Section;

    fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Highlight)) {
        State::read(self, line, |range, token| piece(range, class(token)));
    }

    fn read_definitions(
        &mut self,
        line: (usize, &str),
        open: &mut Vec<Section>,
        defined: impl FnMut(Section),
    ) {
        State::read_sections(self, line, open, defined);
    }
}

impl line_reader::Definition for Section {
    /// How far in it stands.
    type Kind = usize;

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

    fn kind(&self) -> usize {
        self.indent()
    }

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

/// What a piece is drawn as.
fn class(token: Token) -> Highlight {
    match token {
        Token::Comment => Highlight::Comment,
        Token::Keyword => Highlight::Keyword,
        Token::Name | Token::Asked => Highlight::Function,
        Token::Field => Highlight::Property,
        Token::Constant => Highlight::Constant,
        Token::String => Highlight::String,
    }
}

/// Whether `name`, a fence's or an Org block's language in lower case, names Cabal's files.
pub(super) fn names(name: &[u8]) -> bool {
    name == b"cabal"
}

#[cfg(test)]
mod tests;
