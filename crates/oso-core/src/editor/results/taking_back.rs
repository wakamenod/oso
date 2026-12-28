//! Taking back what the last apply of a list changed (ADR 0368, step 8).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O. The host asks the
//! person, has one file taken back a turn, saves them and runs [`ResultsTakeBack::finish`], which
//! goes over whole texts, on a thread.
//!
//! - A list keeps, for the last apply alone that changed a buffer, which state each buffer was in before its changes and
//!   after its save. The text is in the buffers' undo, and nowhere else.
//! - A buffer is taken back only if it holds the state after, so not if anyone edited it since; it
//!   is judged at the start, for the question, and again right before its turn.
//! - The apply's change is one undo step and its save may add some, so a buffer is undone to a
//!   state, and not by one step. Its redo brings the change back.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::super::Editor;
use super::applying::{
    PlacedFile, ResultOutcome, ResultsApplied, ResultsChanged, ResultsRequest, settle,
};
use super::editing::EDITED;
use super::page::{ResultLine, ResultsPage, Rows, counted, order_of};
use super::place::{LineHasher, line_text};
use crate::buffer::{Buffer, BufferId, ContentId};
use crate::project::LineQuery;
use crate::rope::Rope;

/// The most undo steps between a file's states: the change, and what a save may add to it.
const MOST_STEPS: usize = 4;

/// Why a file is not taken back.
const SINCE: &str = "its file was edited since the change";
const CLOSED: &str = "its file's buffer was closed";
const TOO_FAR: &str = "its undo no longer reaches the change";

/// What the last apply of a list did, by buffer: what can be taken back.
#[derive(Clone, Default)]
pub(super) struct Applied(Vec<AppliedIn>);

/// What an apply did in one buffer.
#[derive(Clone)]
pub(super) struct AppliedIn {
    pub(super) buffer: BufferId,
    /// Its revision when the apply was done with it.
    pub(super) revision: u64,
    before: Option<ContentId>,
    /// The state it was left in: `None` if it was edited before the list was written.
    after: Option<ContentId>,
    /// Whether the apply saved it.
    saved: bool,
    /// The list's lines that stand in it, by their indexes, each with its line there, from 0.
    landed: Vec<(usize, usize)>,
    /// Those of them that changed.
    changed: Vec<usize>,
}

impl Applied {
    /// What `changed` came to, in a list that will hold `lines`, in any order now.
    pub(super) fn of(changed: &[ResultsChanged], lines: &[ResultLine]) -> Self {
        // Where each line goes.
        let mut now = vec![0; lines.len()];
        for (at, index) in order_of(lines).into_iter().enumerate() {
            now[index] = at;
        }
        let of = |changed: &ResultsChanged| AppliedIn {
            buffer: changed.placed.buffer,
            revision: changed.revision,
            before: changed.placed.before,
            after: None,
            saved: changed.unsaved.is_none(),
            landed: (changed.placed.landed.iter())
                .map(|&(index, row)| (now[index], row))
                .collect(),
            changed: (changed.placed.outcomes.iter())
                .filter(|(_, outcome)| *outcome == ResultOutcome::Changed)
                .map(|&(index, _)| now[index])
                .collect(),
        };
        Self(changed.iter().map(of).collect())
    }

    /// With the state each buffer is in, if it was not edited since the apply was done with it.
    pub(super) fn left_in(mut self, editor: &Editor) -> Self {
        for applied in self.0.iter_mut().filter(|applied| applied.after.is_none()) {
            applied.after = (editor.buffer(applied.buffer))
                .filter(|buffer| buffer.revision() == applied.revision)
                .map(Buffer::content_id);
        }
        self
    }
}

/// What to take back: a snapshot of the list, shared with the host's threads. `Debug` says how many
/// files it is of only.
#[derive(Clone)]
pub struct ResultsTakeBack(Arc<TakeBack>);

struct TakeBack {
    list: BufferId,
    revision: u64,
    rows: Arc<Rows>,
    text: Rope,
    hasher: LineHasher,
    query: Arc<LineQuery>,
    applied: Applied,
}

impl std::fmt::Debug for ResultsTakeBack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsTakeBack")
            .field("files", &self.0.applied.0.len())
            .finish_non_exhaustive()
    }
}

impl ResultsTakeBack {
    /// The list once each file was taken back or refused: `outcomes` of the lines the apply changed,
    /// and the buffers taken back, each with its text after. Linear in the list and those texts, so
    /// not for the UI thread.
    pub fn finish(
        &self,
        outcomes: &[(usize, ResultOutcome)],
        changed: &[ResultsChanged],
    ) -> ResultsApplied {
        let back = &*self.0;
        let mut lines = back.rows.lines(&back.text);
        let mut notes = HashMap::new();
        for changed in changed {
            settle(&back.rows, &back.hasher, (&mut lines, &mut notes), changed);
            for &(index, row) in &changed.placed.landed {
                lines[index].reads(&line_text(&changed.text, row));
            }
        }
        let mut refused = 0;
        for &(index, outcome) in outcomes {
            if let ResultOutcome::Refused(why) = outcome {
                refused += 1;
                lines[index].stays(why);
            }
        }
        let mut title = if changed.is_empty() {
            "Nothing taken back".to_owned()
        } else {
            format!(
                "Took back {}",
                counted(outcomes.len() - refused, changed.len())
            )
        };
        for (count, what) in [(refused, "refused"), (notes.len(), "not saved")] {
            if count > 0 {
                title.push_str(&format!(", {count} {what}"));
            }
        }
        // The files refused can be tried again; their lines stand where they did.
        let went: HashSet<BufferId> = changed.iter().map(|it| it.placed.buffer).collect();
        let mut applied = back.applied.clone();
        (applied.0).retain(|applied| !went.contains(&applied.buffer));
        ResultsApplied {
            page: ResultsPage::titled(&title, lines, &notes, &back.query),
            typed: Vec::new(),
            applied: Some(applied),
        }
    }
}

impl PlacedFile {
    /// Whether the apply this takes back saved the file: `None` for a change of an apply.
    pub fn was_saved(&self) -> Option<bool> {
        self.back.as_ref().map(|back| back.saved)
    }
}

impl Editor {
    /// Asks the host to take back what the last apply of the selected window's list did. It says why
    /// not, as it knows of an apply that runs.
    ///
    /// # Errors
    ///
    /// The window shows no list, to say.
    pub fn request_taking_back(&mut self) -> Result<(), &'static str> {
        let list = self.shown_results()?.buffer;
        self.request_results(ResultsRequest::TakeBack(list));
        Ok(())
    }

    /// What the last apply of the list in `list` did, to take back.
    ///
    /// # Errors
    ///
    /// Why nothing can be, to say.
    pub fn results_to_take_back(&self, list: BufferId) -> Result<ResultsTakeBack, &'static str> {
        let shown = (self.results_list(list)).zip(self.buffer(list));
        let (kept, buffer) = shown.ok_or("Not in a list of search results")?;
        if self.results_differ(list) {
            return Err(EDITED);
        }
        if kept.applied.0.is_empty() {
            return Err("No change was applied from this list since it was made");
        }
        Ok(ResultsTakeBack(Arc::new(TakeBack {
            list,
            revision: buffer.revision(),
            rows: Arc::clone(&kept.rows),
            text: buffer.text().clone(),
            hasher: self.results.hasher.clone(),
            query: Arc::clone(&kept.query),
            applied: kept.applied.clone(),
        })))
    }

    /// The files of `back`, for [`Editor::apply_results_to`], those refused already that cannot be
    /// taken back now.
    pub fn judge_taking_back(&self, back: &ResultsTakeBack) -> Vec<PlacedFile> {
        (back.0.applied.0.iter())
            .map(|applied| {
                let files: BTreeSet<usize> = (applied.landed.iter())
                    .map(|&(index, _)| back.0.rows.file_of(index))
                    .collect();
                let (landed, changed) = (applied.landed.clone(), &applied.changed);
                let files = files.into_iter().collect();
                let mut placed = PlacedFile::back(applied.clone(), files, landed, changed);
                if let Err(why) = self.undos_of(applied) {
                    placed.refused(why);
                }
                placed
            })
            .collect()
    }

    /// How many undos take `applied` back, or why it cannot be.
    fn undos_of(&self, applied: &AppliedIn) -> Result<usize, &'static str> {
        let buffer = self.buffer(applied.buffer).ok_or(CLOSED)?;
        if buffer.is_secret() {
            return Err("its file may hold secrets");
        }
        if buffer.read_only().is_some() {
            return Err("its file cannot be edited");
        }
        if applied.after != Some(buffer.content_id()) {
            return Err(SINCE);
        }
        if buffer.is_saving() {
            return Err("its file is being saved");
        }
        (applied.before)
            .and_then(|before| buffer.undos_to(before, MOST_STEPS))
            .ok_or(TOO_FAR)
    }

    /// Before the first buffer is taken back: the list takes no typing until
    /// [`Editor::results_taken_back`]. `false` if it changed since, so that nothing may be.
    pub fn hold_results_to_take_back(&mut self, back: &ResultsTakeBack) -> bool {
        let list = back.0.list;
        let there = (self.buffer(list)).is_some_and(|it| it.revision() == back.0.revision);
        if there {
            self.hold_list(list);
        }
        there
    }

    /// Undoes what an apply did in the buffer of `placed`, unless that was edited since: then its
    /// lines are refused. Returns its revision and text after, if it was taken back.
    pub(super) fn take_back_in(&mut self, placed: &mut PlacedFile) -> Option<(u64, Rope)> {
        let changes = |&(_, outcome): &(usize, ResultOutcome)| outcome == ResultOutcome::Changed;
        if !placed.outcomes.iter().any(changes) {
            return None;
        }
        // Judged right here, its undo cannot fail part way: the buffer takes edits, its history holds
        // the steps, and going back over them lets go of none, only of what a redo would cross.
        let judged = (placed.back.as_ref()).map_or(Err(SINCE), |applied| self.undos_of(applied));
        let undone = judged.and_then(|undos| {
            (self.undo_in(placed.buffer, undos)).map_err(|_| "it could not be undone")
        });
        if let Err(why) = undone {
            placed.refused(why);
            return None;
        }
        self.follow_buffer_windows(placed.buffer);
        let buffer = self.buffer(placed.buffer)?;
        Some((buffer.revision(), buffer.text().clone()))
    }

    /// Shows the list after `back`, as `applied` has it, read-only, unless it was made anew or
    /// killed since.
    pub fn results_taken_back(&mut self, back: &ResultsTakeBack, applied: ResultsApplied) {
        self.put_applied(back.0.list, back.0.revision, applied);
    }

    /// The taking back of `back` ended with the list not written again: it is read-only as before.
    pub fn release_results_taken_back(&mut self, back: &ResultsTakeBack) {
        if self.results_unmoved(back.0.list, back.0.revision) {
            self.stop_results_editing(back.0.list);
        }
    }
}

#[cfg(test)]
mod tests;
