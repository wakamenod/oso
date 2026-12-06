//! What an Org buffer shows around a cursor (ADR 0228, step 10e), as Org 9.8 with its
//! defaults: the context a jump and a search's end show (`org-fold-show-context`), and the
//! check before typing or deleting at a fold (`org-fold-catch-invisible-edits`, `smart`).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.
//!
//! - Org's context reads the outline, on the UI thread for a buffer of
//!   [`ORG_OUTLINE_LIMIT`] bytes or fewer, and only where a cursor is at a fold. A larger
//!   buffer shows every fold over the cursor, as other modes do (ADR 0229, 5).
//! - The edit check reads only the folds at each cursor: O(c log f) for c cursors and f folds,
//!   and nothing more where no fold is.

use super::doc::key;
use super::{ELLIPSIS, ORG_OUTLINE_LIMIT};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::org::{Detail, Hidden, Outline, show_context};
use crate::sum_tree::Bias;

/// What Org says when it shows a fold before an edit it lets through.
const UNFOLDING: &str = "Unfolding invisible region around point before editing";

/// What Org says when it shows a fold and refuses the edit.
const ABORTED: &str = "Edit in invisible region aborted, repeat to confirm with text visible";

/// Which kind of edit a command makes, as Org's `org-fold-catch-invisible-edits-commands`
/// names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrgEdit {
    /// Typing and `RET`.
    Insert,
    /// `C-d`.
    Delete,
    /// `DEL`.
    DeleteBackward,
}

impl Editor {
    /// Checks an edit of `kind` at the current window's cursors before it is made, as Org's
    /// `org-fold-check-before-invisible-edit` does with its default `smart`: where the
    /// character at a cursor or before it is folded, the entry there shows, with the next
    /// heading's line. An insertion or `DEL` with only the character at the cursor folded, at
    /// a folded heading's end, then goes on, saying so; any other is refused. Nothing in a
    /// buffer of another mode or with no fold at a cursor.
    ///
    /// # Errors
    ///
    /// Org's, when a cursor's edit is refused: the folds show, and the command makes no edit.
    pub fn org_check_edit(&mut self, kind: OrgEdit) -> Result<(), String> {
        let (window, buffer) = self.current();
        if buffer.mode() != Mode::Org {
            return Ok(());
        }
        let id = window.buffer();
        let display = buffer.display();
        let len = display.len();
        let mut places = Vec::new();
        let mut refused = false;
        for at in window.selections.iter().map(|selection| selection.cursor) {
            // The character before the cursor, as Emacs's `(1- (point))`.
            let previous = (at > 0).then(|| buffer.text().clip_offset(at - 1, Bias::Left));
            let here = at < len && display.is_folded(at);
            let before = previous.filter(|&previous| display.is_folded(previous));
            if !here && before.is_none() {
                continue;
            }
            refused |= before.is_some() || kind == OrgEdit::Delete;
            places.push(at);
            places.extend(before);
        }
        if places.is_empty() {
            return Ok(());
        }
        for at in places {
            self.org_reveal(id, at, Detail::Local);
        }
        if refused {
            return Err(ABORTED.into());
        }
        self.message(UNFOLDING);
        Ok(())
    }

    /// Shows `detail` around `at` in Org buffer `id`, as Org's `org-fold-show-set-visibility`
    /// does; for a buffer larger than [`ORG_OUTLINE_LIMIT`], every fold over the character at
    /// `at`.
    pub(in crate::editor) fn org_reveal(&mut self, id: BufferId, at: usize, detail: Detail) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let text = buffer.text().clone();
        if text.len() > ORG_OUTLINE_LIMIT {
            // The outermost first, then those that come out of it.
            while self
                .buffer(id)
                .is_some_and(|buffer| buffer.display().is_folded(at))
            {
                if !self.unfold(id, at..at) {
                    break;
                }
            }
            return;
        }
        let outline = Outline::new(&text);
        let hidden = Hidden::of(&outline, buffer.display().every_fold());
        let shown = show_context(&text, &outline, &hidden, at, detail);
        if shown.range.is_empty() {
            return;
        }
        let mut kept = hidden.other;
        kept.retain(|fold| !shown.opened.contains(fold));
        kept.sort_by_key(key);
        self.refold(
            id,
            shown.range,
            |fold| kept.binary_search_by_key(&key(fold), key).is_ok(),
            &shown.folds,
            ELLIPSIS,
        );
    }

    /// Whether buffer `id` shows Org's context around a cursor in place of every fold over it:
    /// an Org buffer whose outline is read on the UI thread.
    pub(in crate::editor) fn org_reveals_context(&self, id: BufferId) -> bool {
        self.buffer(id).is_some_and(|buffer| {
            buffer.mode() == Mode::Org && buffer.text().len() <= ORG_OUTLINE_LIMIT
        })
    }
}

#[cfg(test)]
mod tests;
