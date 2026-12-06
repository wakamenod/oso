//! `TAB` at an empty heading's end or on an empty plain list item in an Org buffer (ADR 0228,
//! Org's `TAB` indentation): the heading's level or the item's place in its list changes, as
//! Org 9.8's `org-cycle` does before it cycles anything, with
//! `org-cycle-level-after-item/entry-creation` at its default.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.
//!
//! - The primary cursor decides: if it is at an empty heading's end or on an empty item, every
//!   cursor that is moves too, one after the other on the text the ones before left; any
//!   other `TAB` goes on as before. One `TAB`'s edits are one step, each the changed part of
//!   a changed line, so marks and folds elsewhere stay.
//! - Org's error at any cursor refuses the command, and nothing changes.
//! - Costs the document's length for each cursor that moves: its text is read again after
//!   the one before.

use super::OrgDone;
use super::doc::Doc;
use crate::buffer::Replacement;
use crate::editor::Editor;
use crate::org::{ItemCycle, Outline, cycle_item_indentation, cycle_level, line_edits};
use crate::rope::Rope;

impl Editor {
    /// `TAB` at the cursors in Org buffer `doc` when the primary one is at an empty heading's
    /// end or on an empty item; `None` when it is not. `repeated` says that the last command
    /// was `TAB`, and `items` where each cursor's cycle of an empty item started then.
    pub(super) fn org_tab_level(
        &mut self,
        doc: &Doc<'_>,
        repeated: bool,
        items: Vec<Option<ItemCycle>>,
    ) -> Option<Result<OrgDone, String>> {
        let set = &self.window().selections;
        let primary = set.primary_index();
        let mut cursors: Vec<usize> = set.iter().map(|selection| selection.cursor).collect();
        // A cycle goes on only right after a `TAB` that moved items at as many cursors.
        let items = if repeated && items.len() == cursors.len() {
            items
        } else {
            vec![None; cursors.len()]
        };
        let original: String = doc.text.chunks().collect();
        let mut text = original.clone();
        let mut states = vec![None; cursors.len()];
        let mut moved_items = false;
        let mut order: Vec<usize> = (0..cursors.len()).collect();
        // The primary first: it decides.
        order.retain(|&index| index != primary);
        order.insert(0, primary);
        for index in order {
            let rope;
            let outline;
            let (rope, outline) = if text == original {
                (doc.text, doc.outline)
            } else {
                rope = Rope::from(text.as_str());
                outline = Outline::new(&rope);
                (&rope, &outline)
            };
            if let Some(change) = cycle_level(rope, outline, cursors[index]) {
                let shift = change.text.len().cast_signed() - change.range.len().cast_signed();
                for (other, cursor) in cursors.iter_mut().enumerate() {
                    if other != index && *cursor >= change.range.end {
                        *cursor = (cursor.cast_signed() + shift).cast_unsigned();
                    } else if other != index && *cursor > change.range.start {
                        *cursor = change.range.start;
                    }
                }
                text.replace_range(change.range, &change.text);
                cursors[index] = change.cursor;
                continue;
            }
            match cycle_item_indentation(rope, outline, &cursors, index, items[index].as_ref()) {
                Some(Ok(moved)) => {
                    for (range, new) in moved.edits.iter().rev() {
                        text.replace_range(range.clone(), new);
                    }
                    cursors = moved.cursors;
                    states[index] = moved.state;
                    moved_items = true;
                }
                Some(Err(error)) => return Some(Err(error.to_owned())),
                None if index == primary => return None,
                None => {}
            }
        }
        let edits = line_edits(&original, &text);
        let replacements: Vec<Replacement<'_>> = edits
            .iter()
            .map(|(range, new)| Replacement {
                range: range.clone(),
                text: new,
            })
            .collect();
        if let Err(error) = self.apply_edits(doc.id, &replacements) {
            return Some(Err(error.to_string()));
        }
        // Where Org leaves each cursor; the edits moved the marks.
        let mut placed = cursors.iter();
        let _ = self.current_mut().0.selections.update(|selection| {
            if let Some(&cursor) = placed.next() {
                selection.cursor = cursor;
                selection.goal = None;
            }
            Ok::<(), ()>(())
        });
        if moved_items {
            self.org_state(doc.id).items = states;
        }
        Some(Ok(OrgDone::Done))
    }
}
