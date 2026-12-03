//! The `end` that `RET` adds in Ruby after a line that opens a block (ADR 0217), as Vim's
//! endwise does: which cursors it goes after and at what column, by the rules' lexer.
//!
//! Must not depend on: `command` or `keymap`; `RET` calls this.

use super::newline::Break;
use super::{SCAN, text_of};
use crate::buffer::Mode;
use crate::indent::{self, Budget, Settings};
use crate::rope::Rope;

/// The word `RET` closes a block with.
pub(super) const END: &str = "end";

/// For each of `cursors`, ascending, where `RET` breaks the line at it (`spots`), the column
/// of the `end` it adds on a line of its own after the new one, or none: in Ruby, at a cursor
/// with only spaces and tabs after it on its line, after text that opens a block with no `end`
/// of its own yet. Within `budget`.
pub(super) fn ends(
    rope: &Rope,
    settings: Settings,
    mode: Mode,
    cursors: &[usize],
    spots: &[Break],
    budget: &mut Budget,
) -> Vec<Option<usize>> {
    let mut ends = vec![None; cursors.len()];
    if mode != Mode::Ruby {
        return ends;
    }
    let ends_line = |at: usize| matches!(rope.byte_at(at), None | Some(b'\n' | b'\r'));
    let (asked, offsets): (Vec<usize>, Vec<usize>) = cursors
        .iter()
        .zip(spots)
        .enumerate()
        .filter(|(_, (at, spot))| {
            !spot.between && ends_line(spot.range.end) && may_open(rope, **at)
        })
        .map(|(index, (&at, _))| (index, at))
        .unzip();
    if offsets.is_empty() {
        return ends;
    }
    let columns = indent::ruby_ends(rope, settings, &offsets, budget);
    for (index, column) in asked.into_iter().zip(columns) {
        ends[index] = column;
    }
    ends
}

/// Whether the text before `at` on its line, its last [`SCAN`] bytes, holds a word that may
/// open a block: a line with none needs no pass. An opener further back on a longer line is
/// not looked for.
fn may_open(rope: &Rope, at: usize) -> bool {
    let start = rope.line_start(rope.offset_to_point(at).row);
    let from = rope.clip_offset(
        at.saturating_sub(SCAN).max(start),
        crate::sum_tree::Bias::Right,
    );
    indent::ruby_may_open(text_of(rope, from..at).as_bytes())
}
