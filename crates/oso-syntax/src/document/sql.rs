//! SQL as a line reader's language ([`super::line_reader`], ADR 0348): `oso_core::sql`'s reader,
//! what its pieces are drawn as, and the names of SQL in a fence or an Org block.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use std::ops::Range;

pub(super) use oso_core::sql::State;
use oso_core::sql::{Defines, Definition, Token};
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
        // A statement holds no other.
        let mut one = open.pop();
        State::read_definitions(self, line, &mut one, |_, _| {}, defined);
        open.extend(one);
    }
}

impl line_reader::Definition for Definition {
    type Kind = (Defines, bool);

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
        defun(self)
    }
}

fn defun(definition: &Definition) -> Defun {
    Defun {
        range: definition.range.clone(),
        name: definition.name.clone(),
        kind: match definition.defines {
            Defines::Table => DefunKind::Table,
            Defines::View => DefunKind::View,
            Defines::Index => DefunKind::Index,
            Defines::Trigger => DefunKind::Trigger,
            Defines::Routine => DefunKind::Function,
            Defines::Type | Defines::Other => DefunKind::Type,
        },
    }
}

/// What a piece is drawn as: names, signs and data as plain text.
fn class(token: Token) -> Option<Highlight> {
    Some(match token {
        Token::Comment => Highlight::Comment,
        Token::String => Highlight::String,
        Token::Number | Token::Constant | Token::Parameter => Highlight::Constant,
        Token::Keyword | Token::Create | Token::Defines(_) | Token::Directive => Highlight::Keyword,
        Token::Type | Token::Table => Highlight::Type,
        Token::Function | Token::DefinitionName => Highlight::Function,
        Token::Member => Highlight::Property,
        Token::DollarQuote => Highlight::Macro,
        Token::Name | Token::QuotedName | Token::Terminator | Token::Punctuation | Token::Data => {
            return None;
        }
    })
}

/// Whether `name`, a fence's or an Org block's language in lower case, names SQL.
pub(super) fn names(name: &[u8]) -> bool {
    matches!(
        name,
        b"sql"
            | b"sqlite"
            | b"postgresql"
            | b"postgres"
            | b"pgsql"
            | b"psql"
            | b"mysql"
            | b"mariadb"
            | b"plpgsql"
    )
}

#[cfg(test)]
mod tests;
