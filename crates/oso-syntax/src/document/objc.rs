//! Objective-C as a line reader's language ([`super::line_reader`], ADR 0364): `oso_core::objc`'s
//! reader, what its pieces are drawn as, and the names of Objective-C in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::objc::State;
use oso_core::objc::{Definition, Kind, Read, Token};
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
    type Kind = (Kind, u32, Read, bool, usize);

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
                Kind::Class | Kind::Type => DefunKind::Type,
                Kind::Implementation => DefunKind::Implementation,
                Kind::Protocol => DefunKind::Interface,
                Kind::Method => DefunKind::Method,
                Kind::Function => DefunKind::Function,
                Kind::Namespace => DefunKind::Module,
            },
        }
    }
}

/// What a piece is drawn as, as in C and C++: names and signs as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::String => Highlight::String,
        Token::Keyword => Highlight::Keyword,
        Token::Number | Token::Constant => Highlight::Constant,
        Token::Directive => Highlight::Macro,
        Token::Type => Highlight::Type,
        Token::Call => Highlight::Function,
        Token::Property => Highlight::Property,
        Token::Name
        | Token::Open(_)
        | Token::Close(_)
        | Token::Semicolon
        | Token::Comma
        | Token::Equals
        | Token::Operator => return None,
    })
}

/// Whether `name`, a fence's or an Org block's language in lower case, names Objective-C.
pub(super) fn names(name: &[u8]) -> bool {
    matches!(
        name,
        b"objc"
            | b"objective-c"
            | b"objectivec"
            | b"obj-c"
            | b"objc++"
            | b"objcpp"
            | b"objective-c++"
    )
}

#[cfg(test)]
mod tests;
