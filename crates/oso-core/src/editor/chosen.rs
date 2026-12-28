//! The names in a session's composer that the person chose from their list (ADR 0373), as ranges
//! that follow each edit, as the composer keeps no log of edits the host could read later.
//!
//! Must not depend on: `command` or `keymap`, or what the names mean, which is the host's.
//!
//! - An edit that goes into a range drops it. Text put in at either end stays outside: whether the
//!   name still ends there is for the host to see, as it reads the text again.
//! - An undo or a redo drops every range in its buffer, as the steps are not kept.

use std::ops::Range;

use super::Editor;
use crate::buffer::BufferId;
use crate::selection::OffsetEdit;

/// The chosen ranges, each in its buffer.
#[derive(Debug, Default)]
pub(super) struct Chosen(Vec<(BufferId, Range<usize>)>);

impl Chosen {
    /// Moves the ranges in `buffer` through an edit's `steps`, each ascending in the text before it.
    pub(super) fn follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        self.0.retain_mut(|(of, range)| {
            *of != buffer
                || steps.iter().all(|edits| {
                    let moved = through(range, edits);
                    *range = moved.clone().unwrap_or_default();
                    moved.is_some()
                })
        });
    }

    /// Drops the ranges in `buffer`.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        self.0.retain(|(of, _)| *of != buffer);
    }
}

impl Editor {
    /// Notes that the person chose the name at `range` of `buffer`.
    pub fn mark_chosen(&mut self, buffer: BufferId, range: Range<usize>) {
        if !range.is_empty() && !self.is_chosen(buffer, &range) {
            self.chosen.0.push((buffer, range));
        }
    }

    /// Whether what is at `range` of `buffer`, exactly, was chosen and not changed since.
    pub fn is_chosen(&self, buffer: BufferId, range: &Range<usize>) -> bool {
        (self.chosen.0.iter()).any(|(of, chosen)| *of == buffer && chosen == range)
    }

    /// Forgets every name chosen in `buffer`, whose text the host replaces.
    pub fn forget_chosen(&mut self, buffer: BufferId) {
        self.chosen.forget(buffer);
    }
}

/// Where `range` is after `edits`, or `None` if one goes into it.
fn through(range: &Range<usize>, edits: &[OffsetEdit]) -> Option<Range<usize>> {
    let (mut added, mut removed) = (0, 0);
    for edit in edits {
        if edit.start >= range.end {
            break;
        }
        if edit.start + edit.old_len > range.start {
            return None;
        }
        added += edit.new_len;
        removed += edit.old_len;
    }
    Some(range.start + added - removed..range.end + added - removed)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::buffer::{Buffer, Replacement};

    fn composer(text: &str) -> (Editor, BufferId) {
        let mut editor = Editor::default();
        let id = editor.add_buffer(Buffer::from_text("*compose: x*", text));
        editor.show(id);
        (editor, id)
    }

    fn edit(editor: &mut Editor, id: BufferId, range: Range<usize>, text: &str) {
        editor
            .apply_edits(id, &[Replacement { range, text }])
            .unwrap();
    }

    #[test]
    fn text_typed_at_either_end_keeps_the_name_chosen() {
        let (mut editor, id) = composer("a @cursor");
        editor.mark_chosen(id, 2..9);
        edit(&mut editor, id, 9..9, " fails");
        assert!(editor.is_chosen(id, &(2..9)));
        edit(&mut editor, id, 2..2, "so ");
        assert!(editor.is_chosen(id, &(5..12)));
        edit(&mut editor, id, 0..5, "");
        assert!(editor.is_chosen(id, &(0..7)));
        assert!(!editor.is_chosen(id, &(0..6)), "the range exactly");
    }

    #[test]
    fn an_edit_that_goes_into_the_name_drops_it_alone() {
        for range in [0..1, 3..4, 6..7, 0..7, 2..2, 5..9] {
            let (mut editor, id) = composer("@cursor @cursor");
            editor.mark_chosen(id, 0..7);
            editor.mark_chosen(id, 8..15);
            edit(&mut editor, id, range.clone(), "x");
            let first = (0..16).any(|end| editor.is_chosen(id, &(0..end)));
            assert!(!first, "{range:?}");
            let len = editor.buffer(id).unwrap().text().len();
            assert_eq!(editor.is_chosen(id, &(len - 7..len)), range.end <= 8);
        }
    }

    #[test]
    fn another_buffer_an_undo_and_a_text_replaced_keep_nothing() {
        let (mut editor, id) = composer("@cursor");
        let other = editor.add_buffer(Buffer::from_text("other", "@cursor"));
        editor.mark_chosen(id, 0..7);
        assert!(!editor.is_chosen(other, &(0..7)));
        edit(&mut editor, other, 0..7, "");
        assert!(editor.is_chosen(id, &(0..7)));
        edit(&mut editor, id, 7..7, "x");
        editor.undo().unwrap();
        assert!(!editor.is_chosen(id, &(0..7)));
        editor.mark_chosen(id, 0..7);
        editor.forget_chosen(id);
        assert!(!editor.is_chosen(id, &(0..7)));
    }

    proptest! {
        /// A range kept still holds the text it was chosen with.
        #[test]
        fn what_is_kept_is_what_was_chosen(
            cuts in prop::collection::vec((0usize..24, 0usize..6, "[a-c@]{0,4}"), 1..8),
        ) {
            const NAME: &str = "@cursor";
            let (mut editor, id) = composer("0123 @cursor 56789");
            editor.mark_chosen(id, 5..12);
            for (start, len, text) in cuts {
                let max = editor.buffer(id).unwrap().text().len();
                let start = start.min(max);
                edit(&mut editor, id, start..(start + len).min(max), &text);
                let whole = editor.buffer(id).unwrap().text().to_string();
                for (_, range) in &editor.chosen.0 {
                    prop_assert_eq!(&whole[range.clone()], NAME);
                }
            }
        }
    }
}
