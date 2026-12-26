//! A taken-over session's earlier turns, put in above its live rows (ADR 0341, step 7.4).
//!
//! Must not depend on: a process, threads or how the turns were read.
//!
//! - The rows are kept free before anything live is drawn, and take no bytes. No live row's number changes.
//! - The turns are drawn in the slices of `past.rs`, the newest first. The text in view and the point stay where
//!   they are, at the buffer's start too.

use std::ops::Range;

use super::super::Native;
use crate::sessions::native::past::{Past, sent_before};

/// The rows kept free: as many as the most events read, with room for the notes about them.
pub(in crate::app::sessions::hosting::native) const FREE: usize = 4_100;

/// Keeps [`FREE`] rows free after what `native` holds, before anything live is drawn.
pub(in crate::app::sessions::hosting::native) fn keep_free(native: &mut Native) -> Range<usize> {
    let free = native.rows.keep_free(FREE);
    let end = native.placed.end();
    for row in free.clone() {
        native.placed.put(row, end..end, 0);
    }
    free
}

/// Puts the turns of `past` in the rows `free`, to be drawn slice by slice, with the notes of what they are and of
/// what did not read.
pub(in crate::app::sessions::hosting::native) fn fill(
    native: &mut Native,
    free: Range<usize>,
    past: Past,
) {
    if past.said.is_empty() {
        return;
    }
    let mut turns = native.rows.beside();
    let (after, cut, left_out) = (past.after(), past.cut, past.prompts_left_out);
    turns.past_at(past.said, &past.at, !cut);
    for note in after {
        turns.note(&note);
    }
    // One place is the note's before them.
    let filled = (native.rows).fill_free(free.start + 1..free.end, turns);
    let left_out = left_out + filled.prompts_left_out;
    let from = filled.rows.start - 1;
    native.rows.fill_note(
        from,
        &sent_before(cut || filled.prompts_left_out > 0, left_out),
    );
    // Before what else waits, which is newer.
    (native.earlier.waiting).insert(0, from..filled.rows.end);
    native.earlier.above = from..filled.rows.end;
}

/// Says `text` in the last of the rows `free`, right above the live ones.
pub(in crate::app::sessions::hosting::native) fn say(
    native: &mut Native,
    free: Range<usize>,
    text: &str,
) {
    let at = free.end - 1;
    native.rows.fill_note(at, text);
    (native.earlier.waiting).insert(0, at..free.end);
    native.earlier.above = at..free.end;
}

#[cfg(test)]
mod tests;
