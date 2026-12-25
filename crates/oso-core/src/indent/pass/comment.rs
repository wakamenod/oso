//! Where a line of a block comment goes when the command moves the line the comment opens on
//! (ADR 0115): as far, so that a drawing or a list in it keeps its shape and stays by its code.
//!
//! Must not depend on: `buffer`, `motion` or `search`; it reads a rope.
//!
//! - Only the lines the mode's rules keep move so: those that start with `*` have a place of
//!   their own. None goes past column 0.
//! - A command that asks about a comment's lines but not about the one it opens on moves none,
//!   and so does one that leaves that line where it is: a second run changes nothing.

use super::{Lexer, Pass, lead};
use crate::indent::{Answer, Settings};
use crate::rope::Rope;

/// The column of the line that `pass` is at, inside a block comment.
pub(super) fn moved<L: Lexer>(rope: &Rope, settings: Settings, pass: &Pass<'_, L>) -> Answer {
    let line = rope.chunks_in_range(pass.reader.at..rope.len());
    let (_, column) = lead(line, settings.tab_width());
    Answer::Column(column.saturating_add_signed(pass.moved))
}
