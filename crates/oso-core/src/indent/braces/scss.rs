//! What the rules of braces read of SCSS (ADR 0386).
//!
//! Must not depend on: `buffer`; it reads one line's text at a time.

use std::ops::Range;

use super::super::nesting::{Css, Language as _};
use super::{Braces, Inside, Piece};
use crate::scss::{GoesOn, State, Token};

pub(in crate::indent) struct Scss;

impl Braces for Scss {
    type State = State;

    fn read(state: &mut State, line: &str, mut piece: impl FnMut(Range<usize>, Piece)) {
        state.read(line, |range, token| {
            let what = match token {
                Token::Open(_) => Piece::Open,
                Token::Close(_) => Piece::Close,
                Token::Comment => Piece::Comment,
                Token::Sign => match line.as_bytes()[range.start] {
                    b'(' | b'[' => Piece::Open,
                    b')' | b']' => Piece::Close,
                    b',' => Piece::Comma,
                    b':' => Piece::Colon,
                    _ => Piece::Other,
                },
                // `#{` holds what it does as a bracket.
                Token::Interpolation if line[range.clone()].starts_with('#') => Piece::Open,
                Token::Interpolation => Piece::Close,
                _ => Piece::Other,
            };
            piece(range, what);
        });
    }

    fn inside(state: &State) -> Inside {
        match state.goes_on() {
            GoesOn::No => Inside::Code,
            GoesOn::Brackets => Inside::Brackets,
            GoesOn::Selector => Inside::List,
            GoesOn::Statement => Inside::Statement,
            GoesOn::Comment => Inside::Comment,
            GoesOn::String => Inside::String,
        }
    }

    /// CSS's, and a variable or a placeholder.
    fn is_anchor(line: &[u8]) -> bool {
        matches!(line.first(), Some(b'$' | b'%')) || Css::is_anchor(line)
    }
}
