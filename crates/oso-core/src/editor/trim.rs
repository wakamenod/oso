//! Whitespace cleanup (ADR 0113): on save, of the lines edited since the file was read or
//! saved or of the whole buffer, as the setting says; and `delete-trailing-whitespace`, of a
//! whole buffer or its regions. Each gives its ranges to one cleanup, [`Editor::trim`].
//!
//! Must not depend on: `command` or `keymap`, or the host's threads. Past
//! [`TRIM_ON_THE_UI_THREAD`] of work, the scan is a [`TrimJob`] the host runs on a thread of
//! its own, and what waited for it goes on in [`Editor::trim_reported`].

use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};

use super::Editor;
use super::save::{Elsewhere, SaveRefused, TrimOnSave};
use crate::buffer::{
    Buffer, BufferId, EditError, Mode, Reads, Tracking, Trim, TrimRules, as_spans,
    trailing_whitespace,
};
use crate::rope::Rope;

/// The most work a cleanup does on the UI thread, in bytes of text, as isearch's budget for
/// a key (ADR 0082): the ranges' text, [`PER_RANGE`] for each range, and what it reads back
/// over. Past it, the scan runs on a thread.
pub(crate) const TRIM_ON_THE_UI_THREAD: usize = 256 * 1024;

/// What a range costs besides its text, in bytes of text: a seek, and a window read back.
const PER_RANGE: usize = 64;

/// Past this many deletions, a cleanup goes in as a few replacements of spans, built off the
/// UI thread when the scan ran on one, rather than as a splice each.
const MANY_DELETIONS: usize = 4096;

#[cfg(test)]
mod as_is_tests;
mod cleaned;
mod deletions;

pub(super) use cleaned::{Cleaned, Reindented, Trimmed, UndoMark};
use deletions::after_deletions;

/// Names a scan, so that its report goes to what waits for it, however many wait for one
/// buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimId(Tracking);

/// A scan for whitespace to clean, over an O(1) snapshot, for the host to run on a thread of
/// its own. It has no `Debug` of what it holds, which can say something of the text.
pub struct TrimJob {
    id: TrimId,
    buffer: BufferId,
    revision: u64,
    text: Rope,
    ranges: Vec<Range<usize>>,
    keep: Vec<usize>,
    rules: TrimRules,
}

impl fmt::Debug for TrimJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrimJob")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl TrimJob {
    /// The scan it is, for [`Editor::trim_failed`] if its thread cannot start.
    pub fn id(&self) -> TrimId {
        self.id
    }

    /// The buffer it scans.
    pub fn buffer(&self) -> BufferId {
        self.buffer
    }

    /// Finds what to delete. It takes time in the text it looks at, so not on the UI thread.
    #[must_use]
    pub fn run(self) -> TrimReport {
        let trim = self.find(&mut Reads::unbounded()).unwrap_or_default();
        let spans =
            (trim.deletions.len() > MANY_DELETIONS).then(|| as_spans(&self.text, &trim.deletions));
        TrimReport {
            id: self.id,
            revision: self.revision,
            trim,
            spans,
        }
    }

    fn find(&self, reads: &mut Reads) -> Result<Trim, crate::buffer::TooLong> {
        trailing_whitespace(&self.text, &self.ranges, &self.keep, self.rules, reads)
    }
}

/// What a [`TrimJob`] found, for [`Editor::trim_reported`]. `Debug` gives no offsets.
pub struct TrimReport {
    id: TrimId,
    revision: u64,
    trim: Trim,
    /// The deletions as spans to replace, when there are many.
    spans: Option<Vec<(Range<usize>, String)>>,
}

impl fmt::Debug for TrimReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrimReport")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// What waits for a scan.
#[derive(Clone, Debug)]
pub(super) enum Then {
    /// A save, which the person agreed may go over a file changed on disk if `over`,
    /// and that makes no file that is gone again if `only_if_there` (ADR 0368).
    Save { over: bool, only_if_there: bool },
    /// A write to a new place (ADR 0087), whose name says whether it is Markdown.
    Write { path: PathBuf, elsewhere: Elsewhere },
    /// `delete-trailing-whitespace`, which saves nothing. Its ranges follow the edits in the
    /// buffer, tracked under the scan's id.
    Command,
}

/// A scan under way, and what waits for it.
#[derive(Debug)]
struct Waiting {
    id: TrimId,
    buffer: BufferId,
    then: Then,
    /// The agent channel ran what waits, so the save is the agent's.
    for_agent: bool,
    /// What the save reindented (ADR 0216), and the undo state after it: the cleanup joins
    /// that step if nothing came between.
    reindented: Option<(Reindented, UndoMark)>,
}

/// The setting, the scans to run and what waits for them.
#[derive(Debug, Default)]
pub(super) struct Trims {
    on_save: TrimOnSave,
    next_id: Tracking,
    jobs: Vec<TrimJob>,
    waiting: Vec<Waiting>,
    /// Buffers whose agent's save began to wait for a scan, not yet taken by the host.
    agent_saves: Vec<BufferId>,
    /// Scans that reported while an undo or a redo went on in their buffer: each scans again
    /// once it has ended (ADR 0119).
    set_aside: Vec<TrimId>,
}

/// How what waited for a scan went on, for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimOutcome {
    /// The buffer scanned.
    pub buffer: BufferId,
    /// The agent channel ran what waited, so a save it queued is the agent's.
    pub for_agent: bool,
    /// A save or a write that waited queued no job, for this reason. `None` for the command,
    /// and for a save that queued its job.
    pub refused: Option<SaveRefused>,
}

/// Whether a write under the new name `path` makes a Markdown file: the mode that name gives
/// (ADR 0111).
fn names_markdown(path: &Path) -> bool {
    Mode::for_path(path) == Mode::Markdown
}

/// Whether `buffer` is Markdown: its major mode, which a visit takes from the name and a
/// command can set by hand (ADR 0113).
fn is_markdown(buffer: &Buffer) -> bool {
    buffer.mode() == Mode::Markdown
}

impl Editor {
    /// A new id for ranges tracked in a buffer, shared by cleanup commands and query-replace.
    pub(super) fn next_tracking(&mut self) -> Tracking {
        self.trims.next_id += 1;
        self.trims.next_id
    }

    /// Sets what a save cleans. It applies from the next save.
    pub fn set_trim_whitespace(&mut self, on_save: TrimOnSave) {
        self.trims.on_save = on_save;
    }

    /// The ranges of `buffer` a save cleans, as the setting says: none, the lines edited since
    /// its file was read or saved, or the whole text. None for one saved as it
    /// is, `to` being the new place it is written to, if any.
    fn save_ranges(&self, buffer: &Buffer, to: Option<&Path>) -> Vec<Range<usize>> {
        if buffer.is_saved_as_typed(to) {
            return Vec::new();
        }
        match self.trims.on_save {
            TrimOnSave::Off => Vec::new(),
            TrimOnSave::Edited => buffer.edited_ranges(),
            TrimOnSave::All => std::iter::once(0..buffer.text().len()).collect(),
        }
    }

    /// Deletes the trailing spaces and tabs of the selected window's regions, if they show,
    /// or of its whole buffer, and the blank lines at its end if what it covers reaches
    /// them. Returns whether the text changed. Past [`TRIM_ON_THE_UI_THREAD`] it scans on a
    /// thread, and changes the text when [`Editor::trim_reported`] takes the answer.
    ///
    /// # Errors
    ///
    /// [`EditError::ReadOnly`], and nothing changes.
    pub fn delete_trailing_whitespace(&mut self) -> Result<bool, EditError> {
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let selections = &window.selections;
        let mut ranges: Vec<Range<usize>> = if selections.mark_active().is_active() {
            selections
                .iter()
                .map(|selection| selection.range())
                .collect()
        } else {
            std::iter::once(0..buffer.text().len()).collect()
        };
        ranges.sort_unstable_by_key(|range| range.start);
        let id = window.buffer();
        let markdown = is_markdown(buffer);
        match self.trim(id, ranges, Vec::new(), markdown, Then::Command, None) {
            Trimmed::Done { changed, .. } => Ok(changed),
            Trimmed::Waiting => Ok(false),
        }
    }

    /// With `reindent`, reindents `id` as `[save] indent` says (ADR 0216), by its mode as it
    /// is, before a write to a new name too; then cleans what `trim-whitespace` says of it,
    /// the lines edited since its file was read or saved or the whole text, for `then`, a
    /// save. The scan sees the reindented text, and a cleanup that waits for it joins the
    /// reindent's undo step. The cursors of the windows showing it keep what is before them on
    /// their lines. The save forgets where the buffer was edited once it takes the text. A
    /// save its server formatted gives the undo state `before` it, whose step the cleanup joins
    /// too (ADR 0343).
    pub(super) fn trim_for_save(
        &mut self,
        id: BufferId,
        then: Then,
        reindent: bool,
        before: Option<UndoMark>,
    ) -> Trimmed {
        let to = match &then {
            Then::Write { path, .. } => Some(path.as_path()),
            Then::Save { .. } | Then::Command => None,
        };
        let as_is = self
            .buffer(id)
            .is_some_and(|buffer| buffer.is_saved_as_typed(to));
        let reindented = if reindent && !as_is {
            self.reindent_for_save(id)
        } else {
            None
        };
        let reindented = before.map_or(reindented, |before| Some(Reindented { before, lines: 0 }));
        let lines = reindented.map_or(0, |reindented| reindented.lines);
        let Some(buffer) = self.buffer(id) else {
            return Trimmed::NOTHING;
        };
        let ranges = self.save_ranges(buffer, to);
        if ranges.is_empty() {
            return Trimmed::Done {
                changed: reindented.is_some(),
                cleaned: Cleaned {
                    kept: Vec::new(),
                    reindented: lines,
                },
            };
        }
        // A write to a new place follows the rule of the name it takes.
        let markdown = match &then {
            Then::Write { path, .. } => names_markdown(path),
            Then::Save { .. } | Then::Command => is_markdown(buffer),
        };
        let keep = self.cursors_of(id);
        match self.trim(id, ranges, keep, markdown, then, reindented) {
            Trimmed::Done { changed, cleaned } => Trimmed::Done {
                changed: changed || reindented.is_some(),
                cleaned: Cleaned {
                    reindented: lines,
                    ..cleaned
                },
            },
            Trimmed::Waiting => {
                if let Some(buffer) = self.buffer_mut(id) {
                    // A second save is refused while this one waits, as while one runs (ADR
                    // 0059).
                    buffer.set_saving(true);
                }
                Trimmed::Waiting
            }
        }
    }

    /// Cleans `ranges` of `id`, at once within the budget or else through a scan on a thread,
    /// which `then` waits for, after a reindent from the undo state `reindented` if it did.
    fn trim(
        &mut self,
        id: BufferId,
        ranges: Vec<Range<usize>>,
        keep: Vec<usize>,
        markdown: bool,
        then: Then,
        reindented: Option<Reindented>,
    ) -> Trimmed {
        let scan = TrimId(self.next_tracking());
        let Some(buffer) = self.buffer(id) else {
            return Trimmed::NOTHING;
        };
        let job = TrimJob {
            id: scan,
            buffer: id,
            revision: buffer.revision(),
            text: buffer.text().clone(),
            ranges,
            keep,
            rules: TrimRules {
                markdown,
                final_lines: true,
            },
        };
        let cost = job
            .ranges
            .iter()
            .map(|range| range.len().saturating_add(PER_RANGE))
            .fold(0, usize::saturating_add);
        let found = (cost <= TRIM_ON_THE_UI_THREAD)
            .then(|| {
                job.find(&mut Reads::at_most(TRIM_ON_THE_UI_THREAD - cost))
                    .ok()
            })
            .flatten();
        let Some(trim) = found else {
            self.wait_for(job, then, reindented);
            return Trimmed::Waiting;
        };
        let changed = self.delete_ranges(id, &trim.deletions, None);
        Trimmed::Done {
            changed,
            cleaned: Cleaned {
                kept: after_deletions(trim.kept, &trim.deletions),
                reindented: 0,
            },
        }
    }

    /// Leaves `job` for the host, with `then` waiting for it, after a reindent from the undo
    /// state `reindented` if it did, which the cleanup joins.
    fn wait_for(&mut self, job: TrimJob, then: Then, reindented: Option<Reindented>) {
        let (id, buffer) = (job.id, job.buffer);
        // Nothing has edited the buffer since the reindent.
        let after = self.buffer(buffer).map(Buffer::undo_mark);
        let reindented = reindented.zip(after);
        let for_agent = self.runs_for_agent();
        if for_agent && !matches!(then, Then::Command) {
            self.trims.agent_saves.push(buffer);
        }
        if matches!(then, Then::Command)
            && let Some(buffer) = self.buffer_mut(buffer)
        {
            buffer.track(id.0, job.ranges.clone());
        }
        self.trims.jobs.push(job);
        self.trims.waiting.push(Waiting {
            id,
            buffer,
            then,
            for_agent,
            reindented,
        });
        self.message("Cleaning up whitespace…");
    }

    /// The cursors of every window showing `id`, ascending.
    pub(super) fn cursors_of(&self, id: BufferId) -> Vec<usize> {
        let mut cursors: Vec<usize> = self
            .windows
            .iter()
            .filter(|window| window.buffer() == id)
            .flat_map(|window| window.selections.iter().map(|selection| selection.cursor))
            .collect();
        cursors.sort_unstable();
        cursors
    }

    /// The buffers whose save, run for the agent channel, waits for a scan since the last
    /// call: the agent's reply waits for that save's end, as for any save of its own.
    pub fn take_agent_trim_saves(&mut self) -> Vec<BufferId> {
        std::mem::take(&mut self.trims.agent_saves)
    }

    /// The scans to run, once each, for the host.
    pub fn take_trim_jobs(&mut self) -> Vec<TrimJob> {
        if self.crossing().is_none() {
            for scan in std::mem::take(&mut self.trims.set_aside) {
                let found = self.trims.waiting.iter().position(|w| w.id == scan);
                if let Some(index) = found {
                    self.trim_again(index);
                }
            }
        }
        std::mem::take(&mut self.trims.jobs)
    }

    /// Whether a scan is under way for `id`.
    #[cfg(test)]
    pub(crate) fn trim_waits(&self, id: BufferId) -> bool {
        self.trims
            .waiting
            .iter()
            .any(|waiting| waiting.buffer == id)
    }

    /// Takes in what a scan found, and goes on with what waited for it, in an undo step of
    /// its own: the cleanup, then for a save its final newline and its job. If the text
    /// changed since the scan began, it scans again, and the host runs the new job; while an
    /// undo or a redo goes on in the buffer, which the cleanup would abandon, it scans again
    /// once that has ended (ADR 0119). Returns,
    /// once what waited has gone on, how it went: whether a save it queued is the agent's,
    /// for the host to start it as such, or why a save queued nothing.
    pub fn trim_reported(&mut self, report: TrimReport) -> Option<TrimOutcome> {
        let index = self
            .trims
            .waiting
            .iter()
            .position(|waiting| waiting.id == report.id)?;
        let id = self.trims.waiting[index].buffer;
        let Some(buffer) = self.buffer(id) else {
            self.trims.waiting.swap_remove(index);
            self.save_some_dropped(id);
            return None;
        };
        if self.crossing_buffer() == Some(id) {
            self.trims.set_aside.push(report.id);
            return None;
        }
        if buffer.revision() != report.revision {
            self.trim_again(index);
            return None;
        }
        let mark = buffer.undo_mark();
        let Waiting {
            id: scan,
            buffer: id,
            then,
            for_agent,
            reindented,
        } = self.trims.waiting.swap_remove(index);
        // The reindent's step, if nothing came after it.
        let joins = reindented
            .filter(|(_, after)| mark == *after)
            .map(|(reindented, _)| reindented);
        let Trim { deletions, kept } = report.trim;
        self.begin_undo_group();
        self.delete_ranges(id, &deletions, report.spans);
        // After an edit or an undo meanwhile, nobody knows what of it the text still has.
        let cleaned = Cleaned {
            kept: after_deletions(kept, &deletions),
            reindented: joins.map_or(0, |reindented| reindented.lines),
        };
        let went = match then {
            Then::Command => {
                if let Some(buffer) = self.buffer_mut(id) {
                    buffer.untrack(scan.0);
                }
                Ok(false)
            }
            Then::Save {
                over,
                only_if_there,
            } => {
                if let Some(buffer) = self.buffer_mut(id) {
                    buffer.set_saving(false);
                }
                self.save_after_trim(id, (over, only_if_there), cleaned)
            }
            Then::Write { path, elsewhere } => {
                if let Some(buffer) = self.buffer_mut(id) {
                    buffer.set_saving(false);
                }
                self.write_after_trim(id, path, elsewhere, cleaned)
            }
        };
        self.end_undo_group();
        if let Some(Reindented { before, .. }) = joins
            && let Some(buffer) = self.buffer_mut(id)
        {
            buffer.join_undo_since(before, None);
        }
        let refused = went.err();
        if let Some(refused) = refused {
            self.error(format!("Not saved: {refused}"));
            self.save_some_dropped(id);
        }
        Some(TrimOutcome {
            buffer: id,
            for_agent,
            refused,
        })
    }

    /// The scan `scan` could not run: what waited for it is dropped, and a save of it does
    /// not happen, which the echo area says.
    pub fn trim_failed(&mut self, scan: TrimId) {
        let Some(index) = self
            .trims
            .waiting
            .iter()
            .position(|waiting| waiting.id == scan)
        else {
            return;
        };
        let waiting = self.trims.waiting.swap_remove(index);
        let buffer = self.buffer_mut(waiting.buffer);
        if matches!(waiting.then, Then::Command) {
            if let Some(buffer) = buffer {
                buffer.untrack(scan.0);
            }
            self.error("Whitespace not cleaned: the scan could not start");
            return;
        }
        if let Some(buffer) = buffer {
            buffer.set_saving(false);
        }
        self.error("Not saved: the whitespace scan could not start");
        self.save_some_dropped(waiting.buffer);
    }

    /// Scans the waiting entry at `index` again, over the text as it is now: what the setting
    /// says, for a save, or its own ranges as the edits moved them, for the command.
    fn trim_again(&mut self, index: usize) {
        let Waiting {
            id: scan,
            buffer: id,
            then,
            ..
        } = &self.trims.waiting[index];
        let (scan, id) = (*scan, *id);
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        let (ranges, markdown) = match then {
            Then::Command => (
                buffer.tracked(scan.0).unwrap_or_default(),
                is_markdown(buffer),
            ),
            Then::Save { .. } => (self.save_ranges(buffer, None), is_markdown(buffer)),
            Then::Write { path, .. } => {
                (self.save_ranges(buffer, Some(path)), names_markdown(path))
            }
        };
        let keep = if matches!(then, Then::Command) {
            Vec::new()
        } else {
            self.cursors_of(id)
        };
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        self.trims.jobs.push(TrimJob {
            id: scan,
            buffer: id,
            revision: buffer.revision(),
            text: buffer.text().clone(),
            ranges,
            keep,
            rules: TrimRules {
                markdown,
                final_lines: true,
            },
        });
    }
}
