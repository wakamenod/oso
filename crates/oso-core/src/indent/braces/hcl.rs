//! What the rules of braces read of HCL (ADR 0387), as `terraform fmt` indents: by brackets alone.
//!
//! Must not depend on: `buffer`; it reads one line's text at a time.

use std::ops::Range;

use super::{Braces, Inside, Piece};
use crate::hcl::{GoesOn, State, Token, starts_block};

/// The blocks a Terraform file is made of.
const OUTER: &[&[u8]] = &[
    b"check",
    b"data",
    b"ephemeral",
    b"import",
    b"locals",
    b"module",
    b"moved",
    b"output",
    b"provider",
    b"removed",
    b"resource",
    b"terraform",
    b"variable",
];

pub(in crate::indent) struct Hcl;

impl Braces for Hcl {
    type State = State;

    fn read(state: &mut State, line: &str, mut piece: impl FnMut(Range<usize>, Piece)) {
        state.read(line, |range, token| {
            let what = match token {
                Token::Open(_) => Piece::Open,
                Token::Close(_) => Piece::Close,
                Token::Comment => Piece::Comment,
                _ => Piece::Other,
            };
            piece(range, what);
        });
    }

    fn inside(state: &State) -> Inside {
        match state.goes_on() {
            GoesOn::No => Inside::Brackets,
            GoesOn::Comment => Inside::Comment,
            GoesOn::String => Inside::String,
        }
    }

    /// An outer block of Terraform's. Any other word may stand so in a heredoc, as `server {` does.
    fn is_anchor(line: &[u8]) -> bool {
        let word = line.split(|byte| !byte.is_ascii_lowercase()).next();
        word.is_some_and(|word| OUTER.contains(&word)) && starts_block(line)
    }
}
