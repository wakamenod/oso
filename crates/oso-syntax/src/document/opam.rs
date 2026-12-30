//! opam's files as a line reader's language ([`super::line_reader`], ADR 0378, step 6): `oso_core::opam`'s
//! reader, what its pieces are drawn as, and its name in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::opam::State;
use oso_core::opam::{Item, ItemKind, Token};
use oso_core::syntax::{Defun, DefunKind, Highlight};

use super::line_reader;

impl line_reader::Reader for State {
    type Definition = Item;

    fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Highlight)) {
        State::read(self, line, |range, token| piece(range, class(token)));
    }

    fn read_definitions(
        &mut self,
        line: (usize, &str),
        open: &mut Vec<Item>,
        mut defined: impl FnMut(Item),
    ) {
        State::read_items(self, line, open, |ended| {
            if let Some(ended) = line_reader::Definition::listed(ended) {
                defined(ended);
            }
        });
    }
}

impl line_reader::Definition for Item {
    type Kind = ItemKind;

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

    fn kind(&self) -> ItemKind {
        self.kind
    }

    /// Sections and top fields both: most files have one section, or none.
    fn listed(self) -> Option<Self> {
        Some(self)
    }

    fn defun(&self) -> Defun {
        Defun {
            range: self.range.clone(),
            name: self.name.clone(),
            kind: match self.kind {
                ItemKind::Field => DefunKind::Field,
                ItemKind::Section => DefunKind::Block,
            },
        }
    }
}

/// What a piece is drawn as.
fn class(token: Token) -> Highlight {
    match token {
        Token::Comment => Highlight::Comment,
        Token::Keyword => Highlight::Keyword,
        Token::Field => Highlight::Property,
        Token::Constant => Highlight::Constant,
        Token::Variable => Highlight::Macro,
        Token::String => Highlight::String,
    }
}

/// Whether `name`, a fence's or an Org block's language in lower case, names opam's files.
pub(super) fn names(name: &[u8]) -> bool {
    name == b"opam"
}

#[cfg(test)]
mod tests;
