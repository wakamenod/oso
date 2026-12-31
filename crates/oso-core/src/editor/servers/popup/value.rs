//! An item that stands on a value and takes it in (ADR 0379): after `c.size.`, a row `match` puts in
//! `match c.size {}`, and one of its edits besides its own takes the value away.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O.
//!
//! - An item is one by its edits alone: one of them takes away text that ends where the item's own edit
//!   starts, inside a line. An added `use` or `#include` line does not.
//! - It goes in at the primary cursor only, as the server took the value from there, and whole: its
//!   name alone would lose the value.

use std::ops::Range;

use super::super::super::Editor;
use super::CompletionPopup;
use super::text::moved_to;

/// What an item replaces.
pub(super) struct Own {
    /// At the primary cursor first, then the word at each other cursor that gets the item, ascending.
    pub(super) ranges: Vec<Range<usize>>,
    /// Where the value it takes in starts.
    pub(super) value: Option<usize>,
}

impl Editor {
    /// Where the value starts that `popup`'s item `item` takes in, if it does: before `own`, what the
    /// item replaces at the primary cursor.
    pub(super) fn value_start(
        &self,
        popup: &CompletionPopup,
        item: usize,
        own: &Range<usize>,
    ) -> Option<usize> {
        let (revision, extra) = popup.extras.get(item)?.as_ref()?;
        let buffer = self.current().1;
        let text = buffer.text();
        if text.line_start(text.offset_to_point(own.start).row) == own.start {
            return None;
        }
        extra.iter().find_map(|(range, _)| {
            let start = moved_to(buffer, *revision, range.start)?;
            let end = moved_to(buffer, *revision, range.end)?;
            (start < own.start && end == own.start).then_some(start)
        })
    }
}

#[cfg(test)]
mod tests;
