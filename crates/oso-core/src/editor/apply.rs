//! Applying edits to a buffer as one step, with the cursors of every window that shows it, the
//! marks, the views and the gutter following.
//!
//! Must not depend on: `command` or `keymap`; commands call it with the edits they made.

use super::{Editor, Selected};
use crate::buffer::{BufferId, EditError, Replacement};
use crate::display_map::EditKind;

impl Editor {
    /// Applies `edits` to the buffer `id` as one step, and moves the cursors of
    /// every window showing it. All of it happens, or none of it does.
    ///
    /// `edits` are usually one per cursor, in any order. They are applied in descending offset
    /// order, so all their ranges are offsets in the text as it is now. Ranges that overlap,
    /// and insertions at one offset, become their union, replaced by their texts joined in
    /// offset order; ranges that only touch stay apart. Empty edits do nothing.
    ///
    /// In the selected window, a cursor at the start of an edit or inside its replaced text
    /// ends after the new text, so a command that inserts at each cursor need not move them,
    /// though it may move them afterward. In other windows such a cursor stays before the new
    /// text, as an Emacs marker. Cursors are then clipped to a display cluster, since a
    /// combining mark can move the boundaries: to its start, or to its end for a selected
    /// cursor just after new text that joined what follows, so typed text stays before the
    /// cursor. Cursors that met merge.
    ///
    /// # Errors
    ///
    /// [`EditError::ReadOnly`] for a read-only buffer, and
    /// [`EditError::NoSuchBuffer`]. Nothing changes.
    pub fn apply_edits(
        &mut self,
        id: BufferId,
        edits: &[Replacement<'_>],
    ) -> Result<(), EditError> {
        self.apply_edits_as(id, edits, EditKind::Spliced)
    }

    /// [`Editor::apply_edits`] of replacements, as Emacs's `replace-match` makes them for
    /// query-replace: a fold keeps the text that replaced its own (ADR 0229, 4).
    ///
    /// # Errors
    ///
    /// As [`Editor::apply_edits`]'s.
    pub(crate) fn apply_replacements(
        &mut self,
        id: BufferId,
        edits: &[Replacement<'_>],
    ) -> Result<(), EditError> {
        self.apply_edits_as(id, edits, EditKind::Replaced)
    }

    fn apply_edits_as(
        &mut self,
        id: BufferId,
        edits: &[Replacement<'_>],
        kind: EditKind,
    ) -> Result<(), EditError> {
        let buffer = self.buffer(id).ok_or(EditError::NoSuchBuffer)?;
        let Some(staged) = buffer.stage_edits_as(edits, kind)? else {
            return Ok(());
        };
        let opening = self.opening(id, buffer);
        let moved = self.moved_selections(
            id,
            &staged.display(),
            staged.steps(),
            staged.changed(),
            Selected::Edited,
        );
        let after = moved
            .iter()
            .find_map(|(index, set)| (*index == self.selected).then(|| set.clone()));
        let views = self.moved_views(id, &staged.drawn(), staged.steps(), staged.rewrap());
        // Nothing past this point can panic part way.
        self.marks_follow(id, staged.steps());
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.commit_edit(staged, opening, after);
        }
        for (index, set) in moved {
            self.windows[index].selections = set;
        }
        self.commit_views(id, views);
        self.show_stop_again();
        self.note_edited(id);
        // The line count may have another digit (ADR 0097).
        self.fit_gutter();
        Ok(())
    }
}
