//! What the rules of braces read of GraphQL (ADR 0388): brackets, and a definition's list of types or places over lines.
//!
//! Must not depend on: `buffer`; it reads one line's text at a time.

use std::ops::Range;

use super::{Braces, Inside, Piece};
use crate::graphql::{State, Token};

pub(in crate::indent) struct Graphql;

impl Braces for Graphql {
    type State = State;

    fn read(state: &mut State, line: &str, mut piece: impl FnMut(Range<usize>, Piece)) {
        state.read(line, |range, token| {
            let what = match token {
                Token::Open(_) => Piece::Open,
                Token::Close(_) => Piece::Close,
                Token::Comment => Piece::Comment,
                // Something follows each of these: `:`, `=`, `|` and `&`.
                Token::Sign
                    if matches!(line.as_bytes()[range.start], b':' | b'=' | b'|' | b'&') =>
                {
                    Piece::Colon
                }
                _ => Piece::Other,
            };
            piece(range, what);
        });
    }

    fn inside(state: &State) -> Inside {
        if state.is_in_text() {
            Inside::String
        } else if state.is_in_head() {
            Inside::Statement
        } else if state.is_in_brackets() {
            Inside::Brackets
        } else {
            Inside::Code
        }
    }

    /// `| Ship`, `& Node` and `@key(…)`, and what follows such a sign; and a new line after one of them that is indented.
    fn goes_on(head: Option<u8>, last: Piece, is_indented: bool) -> bool {
        match head {
            Some(byte) => matches!(byte, b'|' | b'&' | b'@') || last == Piece::Colon,
            None => is_indented || last == Piece::Colon,
        }
    }

    /// A field's directive.
    fn adds_to_the_line_before(head: u8) -> bool {
        head == b'@'
    }

    /// The end of a definition. A definition's first words may be a description's too, as in `type of a ship`.
    fn is_anchor(line: &[u8]) -> bool {
        line.first() == Some(&b'}')
    }
}
