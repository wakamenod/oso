//! Applying the changes typed in a list of results to its files' buffers (ADR 0368, "Applying").
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O. The host opens the
//! files, judges them and asks the person; [`ResultsApply::place`] and [`ResultsApply::finish`] go
//! over whole texts, so its threads run them.
//!
//! - An apply is a snapshot of the list, O(1) but for telling which lines changed.
//! - Each line's place is found in a snapshot of its file's buffer. A buffer at another revision
//!   by the time its change goes in is not changed.
//! - A buffer's changes are one undo step, and replace only what differs in a line.
//! - The list takes no typing from the first buffer's change to the last.
//! - Afterwards the list holds each file's lines as they read and stand now, so that it can be
//!   edited and applied again; a line refused keeps what was typed.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use super::super::Editor;
use super::file::ListedFile;
use super::page::{ResultLine, ResultSource, ResultsPage, Rows, counted};
use super::place::{LineHasher, Placed, Sought, line_text, neighbours, places};
use super::taking_back::{Applied, AppliedIn};
use crate::buffer::{Buffer, BufferId, ContentId, Fields, FileStamp, Replacement, differing};
use crate::project::LineQuery;
use crate::rope::Rope;

/// Why a line that stands nowhere as it was found is refused.
const CHANGED: &str = "the line changed since the search";
/// Why one whose place cannot be told is.
const TWICE: &str = "the line stands there more than once";
/// Why one changed in two ways, under two paths of one file, is.
const TWO_WAYS: &str = "the line was changed in two ways, under two paths of its file";
/// Why a buffer edited since its lines were placed is not changed.
const MOVED: &str = "its buffer changed meanwhile";

/// What an apply came to for a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultOutcome {
    Changed,
    /// It read as typed already.
    Done,
    Refused(&'static str),
}

impl ResultOutcome {
    /// Why the line was refused, if it was.
    pub fn refused(self) -> Option<&'static str> {
        match self {
            Self::Refused(why) => Some(why),
            Self::Changed | Self::Done => None,
        }
    }
}

/// A list's changes to apply: a snapshot, shared with the host's threads. `Debug` says how many
/// lines changed only.
#[derive(Clone)]
pub struct ResultsApply(Arc<Apply>);

struct Apply {
    list: BufferId,
    /// The list's revision, to tell whether it was edited since.
    revision: u64,
    root: PathBuf,
    /// The one file it lists the lines of, if it is not a project's.
    file: Option<ListedFile>,
    rows: Arc<Rows>,
    /// The list's text as its lines were found, and as it reads now.
    found: Rope,
    typed: Rope,
    hasher: LineHasher,
    query: Arc<LineQuery>,
    /// The lines changed, by their indexes, ascending.
    changed: Vec<usize>,
}

impl std::fmt::Debug for ResultsApply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsApply")
            .field("changed", &self.0.changed.len())
            .finish_non_exhaustive()
    }
}

/// What a list's commands ask of the host's apply.
#[derive(Debug)]
pub enum ResultsRequest {
    Apply(ResultsApply),
    /// The `y` of the question about lines refused.
    Confirm,
    /// Takes back what the last apply of the list in this buffer changed.
    TakeBack(BufferId),
    /// `C-g` while it waits for its files.
    Cancel,
}

/// A file with changed lines: its index in the list, its path, and how many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultsFile {
    pub file: usize,
    pub path: PathBuf,
    pub changes: usize,
}

/// A buffer whose lines to place: its text at a revision, what its file was if it is not
/// modified, and the list's files it holds, more than one if two paths lead to it.
#[derive(Clone)]
pub struct ResultsTarget {
    pub buffer: BufferId,
    pub revision: u64,
    pub text: Rope,
    pub stamp: Option<FileStamp>,
    pub files: Vec<usize>,
}

/// Where the lines of a [`ResultsTarget`] stand, and the edits that change them.
pub struct PlacedFile {
    pub buffer: BufferId,
    pub(super) revision: u64,
    pub(super) files: Vec<usize>,
    edits: Vec<(Range<usize>, String)>,
    /// What each changed line comes to, by its index.
    pub outcomes: Vec<(usize, ResultOutcome)>,
    /// The line of the text, from 0, that each of its lines stands on.
    pub(super) landed: Vec<(usize, usize)>,
    /// What the buffer held before its changes went in.
    pub(super) before: Option<ContentId>,
    /// What an apply did to it, if this takes that back.
    pub(super) back: Option<AppliedIn>,
}

/// The list after an apply, for [`Editor::results_applied`].
pub struct ResultsApplied {
    pub(super) page: ResultsPage,
    /// What was typed in each line refused, to put back.
    pub(super) typed: Vec<(Range<usize>, String)>,
    /// What can be taken back now: `None` if no buffer changed, and what could be still can.
    pub(super) applied: Option<Applied>,
}

/// A buffer an apply changed, once it was saved or not.
pub struct ResultsChanged {
    pub placed: PlacedFile,
    /// Its revision and text after the change and its save.
    pub revision: u64,
    pub text: Rope,
    /// Why it was not saved, if it was not.
    pub unsaved: Option<&'static str>,
}

impl ResultsApply {
    /// The list it is of.
    pub fn list(&self) -> BufferId {
        self.0.list
    }

    /// The directory that was searched.
    pub fn root(&self) -> &std::path::Path {
        &self.0.root
    }

    /// The open file it lists the lines of, if it is not a project's list.
    pub fn listed_file(&self) -> Option<&ListedFile> {
        self.0.file.as_ref()
    }

    /// How many lines changed.
    pub fn changes(&self) -> usize {
        self.0.changed.len()
    }

    /// The files with changed lines, in the list's order.
    pub fn files(&self) -> Vec<ResultsFile> {
        let mut files: Vec<ResultsFile> = Vec::new();
        for &index in &self.0.changed {
            let file = self.0.rows.file_of(index);
            match files.last_mut().filter(|last| last.file == file) {
                Some(last) => last.changes += 1,
                None => files.extend(self.0.rows.file(file).map(|(path, _)| ResultsFile {
                    file,
                    path: self.0.root.join(&**path),
                    changes: 1,
                })),
            }
        }
        files
    }

    /// Every changed line of the file `file`, refused for `why`.
    pub fn refuse(&self, file: usize, why: &'static str) -> Vec<(usize, ResultOutcome)> {
        (self.0.changed.iter())
            .filter(|&&index| self.0.rows.file_of(index) == file)
            .map(|&index| (index, ResultOutcome::Refused(why)))
            .collect()
    }

    /// Finds the place of each line of `target`'s files, changed or not, in its text. Linear in the
    /// text, so not for the UI thread.
    pub fn place(&self, target: &ResultsTarget) -> PlacedFile {
        let Apply { rows, hasher, .. } = &*self.0;
        let mut placed = PlacedFile {
            buffer: target.buffer,
            revision: target.revision,
            files: target.files.clone(),
            edits: Vec::new(),
            outcomes: Vec::new(),
            landed: Vec::new(),
            before: None,
            back: None,
        };
        // What each line of the text is to read, by the first changed line that stands there.
        let mut wanted: HashMap<usize, (String, Vec<usize>, bool)> = HashMap::new();
        for &file in &target.files {
            let same = match rows.file(file).map(|(_, source)| source) {
                Some(ResultSource::File(stamp)) => {
                    target.stamp.is_some_and(|now| now.same_file(stamp))
                }
                Some(ResultSource::Buffer(buffer, revision)) => {
                    (buffer, revision) == (target.buffer, target.revision)
                }
                Some(ResultSource::Unknown) | None => false,
            };
            let indexes: Vec<usize> = rows.whole_lines_of(file).collect();
            let sought: Vec<Sought<'_>> = (indexes.iter())
                .map(|&index| {
                    let (line, near) = rows.stands(index);
                    Sought {
                        line,
                        found: rows.text_of(&self.0.found, index).into(),
                        typed: rows.text_of(&self.0.typed, index).into(),
                        near,
                    }
                })
                .collect();
            let at = places(&target.text, hasher, same, &sought);
            for ((index, sought), at) in indexes.into_iter().zip(sought).zip(at) {
                let changed = sought.found != sought.typed;
                let refused = match at {
                    Placed::At(row) => {
                        placed.landed.push((index, row));
                        if changed {
                            let typed = sought.typed.into_owned();
                            let (reads, by, agreed) = (wanted.entry(row))
                                .or_insert_with(|| (typed.clone(), Vec::new(), true));
                            *agreed &= *reads == typed;
                            by.push(index);
                        }
                        continue;
                    }
                    Placed::Done => ResultOutcome::Done,
                    Placed::Changed => ResultOutcome::Refused(CHANGED),
                    Placed::Twice => ResultOutcome::Refused(TWICE),
                };
                if changed {
                    placed.outcomes.push((index, refused));
                }
            }
        }
        for (row, (reads, by, agreed)) in wanted {
            let outcome = if agreed {
                let text = &target.text;
                let start = text.line_start(row);
                let now: String = text.chunks_in_range(start..text.line_end(row)).collect();
                placed.edits.push(differing(start, &now, &reads));
                ResultOutcome::Changed
            } else {
                ResultOutcome::Refused(TWO_WAYS)
            };
            placed
                .outcomes
                .extend(by.into_iter().map(|index| (index, outcome)));
        }
        placed.edits.sort_by_key(|(range, _)| range.start);
        placed.outcomes.sort_by_key(|(index, _)| *index);
        placed
    }

    /// The list once every change went in or was refused: `outcomes` of the changed lines, and the
    /// buffers changed, each with its text after. Linear in the list and those texts, so not for
    /// the UI thread.
    pub fn finish(
        &self,
        outcomes: &[(usize, ResultOutcome)],
        changed: &[ResultsChanged],
    ) -> ResultsApplied {
        let Apply {
            rows,
            hasher,
            found,
            typed,
            ..
        } = &*self.0;
        let mut lines = rows.lines(found);
        let mut notes = HashMap::new();
        for changed in changed {
            settle(rows, hasher, (&mut lines, &mut notes), changed);
        }
        let (mut went, mut done, mut refused, mut files) = (0, 0, 0, HashSet::new());
        for &(index, outcome) in outcomes {
            match outcome {
                ResultOutcome::Changed => {
                    went += 1;
                    files.insert(rows.file_of(index));
                }
                ResultOutcome::Done => done += 1,
                ResultOutcome::Refused(_) => refused += 1,
            }
            lines[index].came_to(outcome, rows.text_of(typed, index).into());
        }
        // What its save cleaned at a line's end is gone from the list too.
        for changed in changed {
            for &(index, row) in &changed.placed.landed {
                lines[index].reads(&line_text(&changed.text, row));
            }
        }
        let mut title = if went == 0 {
            "Nothing changed".to_owned()
        } else {
            format!("Changed {}", counted(went, files.len()))
        };
        let so = if done == 1 {
            "reads so already"
        } else {
            "read so already"
        };
        for (count, what) in [(done, so), (refused, "refused"), (notes.len(), "not saved")] {
            if count > 0 {
                title.push_str(&format!(", {count} {what}"));
            }
        }
        let applied = (!changed.is_empty()).then(|| Applied::of(changed, &lines));
        let page = ResultsPage::titled(&title, lines, &notes, &self.0.query);
        let text = &page.text.snapshot.text;
        let typed = (page.rows.typed(text).into_iter())
            .map(|(range, typed)| {
                let now: String = text.chunks_in_range(range.clone()).collect();
                differing(range.start, &now, typed)
            })
            .collect();
        ResultsApplied {
            page,
            typed,
            applied,
        }
    }
}

/// Gives the lines of `rows` that stand in the buffer of `changed` their places there now, and notes
/// by its files' paths why it was not saved.
pub(super) fn settle(
    rows: &Rows,
    hasher: &LineHasher,
    (lines, notes): (&mut [ResultLine], &mut HashMap<Arc<str>, &'static str>),
    changed: &ResultsChanged,
) {
    let ResultsChanged {
        placed,
        revision,
        text,
        unsaved,
    } = changed;
    if let Some(why) = unsaved {
        let paths = placed.files.iter().filter_map(|&file| rows.file(file));
        notes.extend(paths.map(|(path, _)| (Arc::clone(path), *why)));
    }
    let landed: HashSet<usize> = placed.landed.iter().map(|(index, _)| *index).collect();
    // Its numbers hold for all of a file's lines, or for none.
    let all = |file: &usize| {
        rows.whole_lines_of(*file)
            .all(|index| landed.contains(&index))
    };
    let known: Vec<usize> = placed.files.iter().copied().filter(all).collect();
    for &(index, row) in &placed.landed {
        let source = if known.contains(&rows.file_of(index)) {
            ResultSource::Buffer(placed.buffer, *revision)
        } else {
            ResultSource::Unknown
        };
        lines[index].landed(row + 1, source, neighbours(text, hasher, row));
    }
}

/// The fields of a list whose lines are `rows` and read as found in `text`.
pub(super) fn fields_of(rows: &Rows, text: &Rope) -> Fields {
    let places = (rows.editable())
        .map(|(line, column)| (column, (line, text.line_len(line) - column, None)));
    Fields::at_columns(text, places)
}

impl PlacedFile {
    /// Refuses its changes, as `why` says, once its lines were placed.
    pub(super) fn refused(&mut self, why: &'static str) {
        self.edits.clear();
        for (_, outcome) in &mut self.outcomes {
            if *outcome == ResultOutcome::Changed {
                *outcome = ResultOutcome::Refused(why);
            }
        }
    }

    /// Whether it changes its buffer.
    pub fn changes(&self) -> bool {
        !self.edits.is_empty()
    }

    /// One that takes back what an apply did, `back`, in the list's `files`, whose lines `landed` and
    /// among them `changed`.
    pub(super) fn back(
        back: AppliedIn,
        files: Vec<usize>,
        landed: Vec<(usize, usize)>,
        changed: &[usize],
    ) -> Self {
        Self {
            buffer: back.buffer,
            revision: back.revision,
            files,
            edits: Vec::new(),
            outcomes: (changed.iter())
                .map(|&index| (index, ResultOutcome::Changed))
                .collect(),
            landed,
            before: None,
            back: Some(back),
        }
    }
}

impl Editor {
    /// The changes typed in the selected window's list, to apply: `None` if no line changed.
    ///
    /// # Errors
    ///
    /// The window shows no list being edited, to say.
    pub fn results_to_apply(&self) -> Result<Option<ResultsApply>, &'static str> {
        let (_, buffer) = self.current();
        let list = self.shown_results()?;
        let fields = (buffer.fields()).ok_or("The list is not being edited")?;
        let changed: Vec<usize> = (fields.changed(buffer.text()).into_iter())
            .filter_map(|changed| list.rows.index_at(changed.line))
            .collect();
        let Some((found, _)) = list.found.as_ref().filter(|_| !changed.is_empty()) else {
            return Ok(None);
        };
        Ok(Some(ResultsApply(Arc::new(Apply {
            list: list.buffer,
            revision: buffer.revision(),
            root: list.root.clone(),
            file: list.file.clone(),
            rows: Arc::clone(&list.rows),
            found: found.snapshot.text.clone(),
            typed: buffer.text().clone(),
            hasher: self.results.hasher.clone(),
            query: Arc::clone(&list.query),
            changed,
        }))))
    }

    /// Asks the host for `request`.
    pub fn request_results(&mut self, request: ResultsRequest) {
        self.results.requests.push(request);
    }

    /// What was asked of an apply, once.
    pub fn take_results_requests(&mut self) -> Vec<ResultsRequest> {
        std::mem::take(&mut self.results.requests)
    }

    /// The apply ended with the list not written again: it takes typing as before
    /// [`Editor::hold_results`], if it was held.
    pub fn release_results(&mut self, apply: &ResultsApply) {
        if !self.results_unmoved(apply.0.list, apply.0.revision) {
            return;
        }
        let Apply {
            list, rows, found, ..
        } = &*apply.0;
        let fields = fields_of(rows, found);
        if let Some(buffer) = self.buffer_mut(*list) {
            buffer.set_fields(Some(fields));
        }
    }

    /// Before the first buffer changes: the list `apply` is of takes no typing until
    /// [`Editor::results_applied`], as what was typed meanwhile would be of lines that move. `false`
    /// if it was edited or ended since, so that nothing may be applied.
    pub fn hold_results(&mut self, apply: &ResultsApply) -> bool {
        let unmoved = self.results_unmoved(apply.0.list, apply.0.revision);
        if unmoved {
            self.hold_list(apply.0.list);
        }
        unmoved
    }

    /// Changes the buffer of `placed`, as one undo step, unless it cannot be edited or is at another
    /// revision than its lines were placed in: then they are refused. Returns its revision and text
    /// after, if it changed.
    ///
    /// One that takes an apply back undoes it instead, if its buffer still holds what that left.
    pub fn apply_results_to(&mut self, placed: &mut PlacedFile) -> Option<(u64, Rope)> {
        if placed.back.is_some() {
            return self.take_back_in(placed);
        }
        let there = (self.buffer(placed.buffer)).is_some_and(|buffer| {
            buffer.revision() == placed.revision
                && buffer.read_only().is_none()
                && !buffer.is_secret()
        });
        if !there {
            placed.refused(MOVED);
            return None;
        }
        if !placed.changes() {
            return None;
        }
        let edits: Vec<Replacement<'_>> = (placed.edits.iter())
            .map(|(range, text)| Replacement {
                range: range.clone(),
                text,
            })
            .collect();
        placed.before = (self.buffer(placed.buffer)).map(Buffer::content_id);
        self.begin_undo_group();
        self.keep_undo_step_apart();
        let applied = self.apply_edits(placed.buffer, &edits);
        self.end_undo_group();
        if applied.is_err() {
            placed.refused(MOVED);
            return None;
        }
        let buffer = self.buffer(placed.buffer)?;
        Some((buffer.revision(), buffer.text().clone()))
    }

    /// Shows the list after `apply`, as `applied` has it, unless it was edited or killed since. It
    /// is read-only again, or if some lines were refused, still being edited, with what was typed
    /// in them.
    pub fn results_applied(&mut self, apply: &ResultsApply, applied: ResultsApplied) {
        self.put_applied(apply.0.list, apply.0.revision, applied);
    }

    /// Shows `applied` in the list in `id`, unless that is no longer at `revision`.
    pub(super) fn put_applied(&mut self, id: BufferId, revision: u64, applied: ResultsApplied) {
        let at = (self.results.lists.iter()).position(|list| list.buffer == id);
        let Some(at) = at.filter(|_| self.results_unmoved(id, revision)) else {
            return self.free_on_the_worker(Box::new(applied));
        };
        let ResultsApplied {
            page,
            typed,
            applied,
        } = applied;
        let applied = applied.map(|applied| applied.left_in(self));
        let old = self.buffer(id).map(|buffer| buffer.text().clone());
        self.stop_results_editing(id);
        let text = page.text.snapshot.text.clone();
        let list = &mut self.results.lists[at];
        // With no buffer changed no line got another number, so the indexes kept still hold.
        if let Some(applied) = applied {
            list.applied = applied;
        }
        let before = std::mem::replace(&mut list.rows, Arc::new(page.rows));
        let found = (list.found).replace((page.text.clone(), page.highlights.clone()));
        let rows = Arc::clone(&list.rows);
        self.put_results_text(id, page.text, page.highlights);
        for window in (self.windows.iter_mut()).filter(|window| window.buffer() == id) {
            let cursor = window.selections.primary().cursor;
            let place = (old.as_ref())
                .and_then(|old| before.place(old.offset_to_point(cursor.min(old.len())).row));
            let target = (place.and_then(|place| rows.nearest(&text, &place)))
                .or_else(|| rows.first(&text))
                .unwrap_or(0);
            window.selections = crate::selection::SelectionSet::new(target);
        }
        if !typed.is_empty() {
            let fields = fields_of(&rows, &text);
            if let Some(buffer) = self.buffer_mut(id) {
                buffer.set_fields(Some(fields));
                buffer.mark_saved(buffer.content_id());
            }
            let edits: Vec<Replacement<'_>> = (typed.iter())
                .map(|(range, text)| Replacement {
                    range: range.clone(),
                    text,
                })
                .collect();
            // Inside the fields it just got, so it goes in whole.
            let _ = self.apply_edits(id, &edits);
        }
        self.follow_buffer_windows(id);
        self.free_on_the_worker(Box::new((before, found, old)));
    }
}

#[cfg(test)]
pub(super) mod tests;
