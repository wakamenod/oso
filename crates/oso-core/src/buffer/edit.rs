//! Editing a buffer in two steps (ADR 0053): an edit is made on clones of the rope and the
//! display map, both O(1) to clone, and then committed by moves that cannot panic, with its
//! undo record. An undo or a redo is staged the same way, over several turns (`crossing`).
//!
//! Must not depend on: `window`, `editor` or `command`; the editor maps cursors between the two
//! steps.

use std::mem;
use std::ops::Range;
use std::slice;

use super::highlighting::StagedHighlighting;
use super::splice::{SpliceText, apply_marking, normalized, offset_edit};
use super::{Buffer, EditError, ReadOnly, Replacement};
use crate::display_map::wrap_map::Splice as WrapSplice;
use crate::display_map::{DisplayMap, DisplaySnapshot, EditKind};
use crate::rope::Rope;
use crate::selection::{OffsetEdit, SelectionSet};
#[cfg(test)]
use crate::undo::History;
use crate::undo::{Batch, ContentId, Direction, Group, Opening, Side, Splice};

/// What the windows' wraps follow of a change (ADR 0100, ADR 0102).
pub(crate) enum Rewrap {
    /// Its splices, each with the display before and after it, in the order they applied;
    /// none while the buffer does not wrap.
    Splices(Vec<WrapSplice>),
    /// A whole new text with a display map of its own, from which no row carries over.
    Whole,
}

/// An edit made on clones, not yet in the buffer. Dropping it changes nothing.
pub(crate) struct StagedEdit {
    pub(super) text: Rope,
    pub(super) display: DisplayMap,
    pub(super) edits: Vec<OffsetEdit>,
    pub(super) undo: Batch,
    pub(super) changed: Vec<Range<usize>>,
    pub(super) rewrap: Rewrap,
    /// What it does to highlighting, made on clones too (ADR 0111).
    pub(super) highlighting: StagedHighlighting,
}

impl StagedEdit {
    /// What the windows' wraps follow.
    pub(crate) fn rewrap(&self) -> &Rewrap {
        &self.rewrap
    }

    pub(crate) fn display(&self) -> DisplaySnapshot {
        self.display.snapshot()
    }

    /// [`Buffer::drawn`], for the windows' views.
    pub(crate) fn drawn(&self) -> DisplaySnapshot {
        self.display.drawn()
    }

    /// What cursors follow, batch by batch.
    pub(crate) fn steps(&self) -> &[Vec<OffsetEdit>] {
        slice::from_ref(&self.edits)
    }

    /// Where cursors may no longer be at a cluster's start, afterwards (ADR 0091).
    pub(crate) fn changed(&self) -> &[Range<usize>] {
        &self.changed
    }
}

impl Buffer {
    pub(super) fn new_content(&mut self) -> ContentId {
        let id = ContentId(self.next_content);
        self.next_content += 1;
        id
    }

    /// Makes `edits` on clones, unless the buffer is read-only. `None` if all
    /// are empty. Folds follow them as a deletion and then an insertion each.
    #[cfg(test)]
    pub(crate) fn stage_edits(
        &self,
        edits: &[Replacement<'_>],
    ) -> Result<Option<StagedEdit>, EditError> {
        self.stage_edits_as(edits, EditKind::Spliced)
    }

    /// [`Buffer::stage_edits`] with the folds following as `kind` says (ADR 0229, 4).
    pub(crate) fn stage_edits_as(
        &self,
        edits: &[Replacement<'_>],
        kind: EditKind,
    ) -> Result<Option<StagedEdit>, EditError> {
        if let Some(reason) = self.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        // While it has fields, nothing outside them changes (ADR 0134, "Editing names").
        if !self.edits_in_fields(edits) {
            return Err(EditError::ReadOnly(ReadOnly::Field));
        }
        let splices = normalized(&self.text, edits);
        Ok((!splices.is_empty()).then(|| self.stage_splices_as(&splices, kind)))
    }

    pub(super) fn stage_splices<T: SpliceText>(&self, splices: &[Splice<T>]) -> StagedEdit {
        self.stage_splices_as(splices, EditKind::Spliced)
    }

    fn stage_splices_as<T: SpliceText>(&self, splices: &[Splice<T>], kind: EditKind) -> StagedEdit {
        let mut text = self.text.clone();
        let mut display = self.display.clone();
        let mut changed = Vec::new();
        let mut wraps = Vec::new();
        let collect = self.keeps_rows().then_some(&mut wraps);
        let undo = apply_marking(
            splices,
            &mut text,
            &mut display,
            &mut changed,
            collect,
            kind,
        );
        let edits: Vec<OffsetEdit> = splices.iter().map(offset_edit).collect();
        let highlighting = self.stage_highlighting(slice::from_ref(&edits), text.len());
        StagedEdit {
            text,
            display,
            edits,
            undo,
            changed,
            rewrap: Rewrap::Splices(wraps),
            highlighting,
        }
    }

    /// Puts a staged edit in the buffer, with its undo record and the cursors
    /// `after` it. Nothing here can panic part way.
    pub(crate) fn commit_edit(
        &mut self,
        staged: StagedEdit,
        opening: Opening,
        after: Option<SelectionSet>,
    ) {
        let before = self.content;
        self.content = self.new_content();
        let old = mem::replace(&mut self.text, staged.text);
        self.display = staged.display;
        self.revision += 1;
        self.edited.follow(&staged.edits);
        self.follow_conflicts(&staged.edits);
        self.follow_table(&staged.edits, &old);
        self.breaks_edited(&staged.edits, &old);
        self.follow_diagnostics(staged.highlighting.batch(), &staged.edits);
        self.highlighting.commit(self.revision, staged.highlighting);
        self.guess_typed_columns();
        if self.no_history {
            return;
        }
        let after = Side {
            content: self.content,
            selections: after,
        };
        self.history.record(staged.undo, opening, before, after);
    }

    /// The group the next undo or redo crosses, if the buffer allows one.
    pub(crate) fn next_crossing(&self, direction: Direction) -> Result<&Group, EditError> {
        if let Some(reason) = self.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        self.history.next(direction).ok_or(match direction {
            Direction::Undo => EditError::NoUndo,
            Direction::Redo => EditError::NoRedo,
        })
    }

    /// How many undos bring back the state `content`, if one of the next `most` does.
    pub(crate) fn undos_to(&self, content: ContentId, most: usize) -> Option<usize> {
        self.history.undos_to(content, most)
    }

    /// Whether an undo was made that a redo would take back, which an edit would forget.
    pub(crate) fn can_redo(&self) -> bool {
        self.history.next(Direction::Redo).is_some()
    }

    /// Whether a command that starts with cursors `selections` may join the
    /// newest undo group.
    pub(crate) fn can_join_undo(&self, selections: Option<&SelectionSet>) -> bool {
        self.history.can_join(self.content, selections)
    }

    /// Joins the undo groups made since the state `before` into one, which goes back to
    /// `selections` if given (ADR 0113). Returns
    /// whether it joined any.
    pub(crate) fn join_undo_since(
        &mut self,
        (before, evicted): (ContentId, u64),
        selections: Option<SelectionSet>,
    ) -> bool {
        self.history.join_since(before, selections, evicted)
    }

    /// Where the undo history stands, for [`Buffer::join_undo_since`] later: this state, and
    /// how many groups the limit has dropped so far.
    pub(crate) fn undo_mark(&self) -> (ContentId, u64) {
        (self.content, self.history.evicted())
    }

    /// Sets the cursors the newest undo group ends with.
    pub(crate) fn set_undo_after(&mut self, selections: SelectionSet) {
        self.history.set_after(selections);
    }

    #[cfg(test)]
    pub(crate) fn set_undo_limit(&mut self, limit: usize) {
        self.history = History::new(limit);
    }

    #[cfg(test)]
    pub(crate) fn undo_lens(&self) -> (usize, usize) {
        self.history.lens()
    }
}
