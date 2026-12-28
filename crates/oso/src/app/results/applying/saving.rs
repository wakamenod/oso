//! Saving the buffers a list's changes went into (ADR 0368, step 5): through the saves there are,
//! at most eight at a time, once every buffer has changed.
//!
//! Must not depend on: key presses or how a frame is drawn. The saver's threads write, never this.
//!
//! - A buffer with unsaved changes from before the apply is not saved, nor one edited since its
//!   change: those are the person's.
//! - A file that is gone is not made again, and one that changed on disk is not written over.
//! - A save that failed stops no other, and nothing is taken back.

use std::collections::{HashMap, VecDeque};

use oso_core::buffer::BufferId;
use oso_core::editor::{ResultOutcome, ResultsChanged, SaveRefused};

use super::super::super::App;
use super::{ApplyStep, Outcomes, Stage};

/// The most saves at a time.
const AT_ONCE: usize = 8;

const EDITED: &str = "not saved: it was edited meanwhile";
const NOT_STARTED: &str = "not saved: *Messages* says why";

/// The saves of an apply. Its numbers are places in `changed`.
#[derive(Default)]
pub(super) struct Saving {
    pub(super) changed: Vec<ResultsChanged>,
    waiting: VecDeque<usize>,
    running: Vec<usize>,
    /// How the saves that ended went: why nothing was written, or nothing.
    ended: HashMap<BufferId, Option<&'static str>>,
}

/// Why a buffer an apply changes is not saved, if it is not: whether it had unsaved changes before
/// (the author, 2026-12-26).
pub(super) fn left_unsaved(had_unsaved: bool) -> Option<&'static str> {
    had_unsaved.then_some("not saved: it had unsaved changes before")
}

impl Saving {
    pub(super) fn of(changed: Vec<ResultsChanged>) -> Self {
        let waiting = (0..changed.len())
            .filter(|&at| changed[at].unsaved.is_none())
            .collect();
        Self {
            changed,
            waiting,
            ..Self::default()
        }
    }

    /// The next to save, if one may start.
    fn next(&mut self) -> Option<usize> {
        (self.running.len() < AT_ONCE).then(|| self.waiting.pop_front())?
    }
}

/// The words that tell what an apply came to, or taking one back.
pub(super) struct Said {
    /// Before how many lines, and with none.
    done: &'static str,
    nothing: &'static str,
    /// It is of a list of one file's lines, and says itself why that was not saved.
    one: bool,
}

impl Said {
    pub(super) const TAKEN_BACK: Self = Self {
        done: "Took back",
        nothing: "Nothing taken back",
        one: false,
    };

    /// With `one`, of a list of one file's lines.
    pub(super) const fn applied(one: bool) -> Self {
        Self {
            done: "Changed",
            nothing: "Nothing changed",
            one,
        }
    }
}

/// What the apply came to, for the echo area.
pub(super) fn said(outcomes: &Outcomes, changed: &[ResultsChanged], words: &Said) -> String {
    let one = words.one;
    let count = |what: fn(&ResultOutcome) -> bool| {
        (outcomes.iter())
            .filter(|(_, outcome)| what(outcome))
            .count()
    };
    let s = |count: usize| if count == 1 { "" } else { "s" };
    let lines = count(|outcome| *outcome == ResultOutcome::Changed);
    let done = count(|outcome| *outcome == ResultOutcome::Done);
    let refused = count(|outcome| outcome.refused().is_some());
    let files = changed.len();
    let mut said = if lines == 0 {
        words.nothing.to_owned()
    } else {
        format!(
            "{} {lines} line{} in {files} file{}",
            words.done,
            s(lines),
            s(files)
        )
    };
    let why = (changed.iter()).find_map(|it| it.unsaved.filter(|_| one));
    let unsaved = changed.iter().filter(|it| it.unsaved.is_some() && !one);
    let unsaved = unsaved.count();
    let so = if done == 1 {
        "reads so already"
    } else {
        "read so already"
    };
    for (count, what) in [(done, so), (refused, "refused"), (unsaved, "not saved")] {
        if count > 0 {
            said.push_str(&format!("; {count} {what}"));
        }
    }
    if refused + unsaved > 0 {
        said.push_str(", as the list says");
    }
    if let Some(why) = why {
        said.push_str(&format!("; {why}"));
    }
    said
}

impl App {
    /// The save of `buffer` ended, and `why` says why nothing was written, if so.
    pub(in crate::app) fn apply_save_ended(&mut self, buffer: BufferId, why: Option<&'static str>) {
        if let Some(Stage::Saving(saving)) = self.applying.running.as_mut().map(|it| &mut it.stage)
            && (saving.running.iter()).any(|&at| saving.changed[at].placed.buffer == buffer)
        {
            saving.ended.insert(buffer, why);
        }
    }

    /// Takes in the saves that ended, starts the next, and once none is left has the list written
    /// again.
    pub(super) fn step_saving(&mut self) {
        let Some(mut running) = self.applying.running.take() else {
            return;
        };
        let Stage::Saving(saving) = &mut running.stage else {
            self.applying.running = Some(running);
            return;
        };
        let App { editor, .. } = self;
        saving.running.retain(|&at| {
            let changed = &mut saving.changed[at];
            let buffer = editor.buffer(changed.placed.buffer);
            // Also while its whitespace is looked for, which may end with no save.
            if buffer.is_some_and(|buffer| buffer.is_saving()) {
                return true;
            }
            let ended = saving.ended.remove(&changed.placed.buffer);
            changed.unsaved = ended.unwrap_or(Some(NOT_STARTED));
            // Its text as saved, unless it was edited since.
            if let Some(buffer) = buffer.filter(|buffer| !buffer.is_modified()) {
                changed.revision = buffer.revision();
                changed.text = buffer.text().clone();
            }
            false
        });
        let mut started = false;
        while let Some(at) = saving.next() {
            let changed = &mut saving.changed[at];
            let id = changed.placed.buffer;
            // Taken back to what its file holds.
            if (editor.buffer(id)).is_some_and(|buffer| !buffer.is_modified()) {
                continue;
            }
            if (editor.buffer(id)).is_none_or(|buffer| buffer.revision() != changed.revision) {
                changed.unsaved = Some(EDITED);
                continue;
            }
            match editor.start_save_if_there(id) {
                Ok(_) => {
                    // With what was cleaned, and the line break at the end.
                    if let Some(buffer) = editor.buffer(id) {
                        changed.revision = buffer.revision();
                        changed.text = buffer.text().clone();
                    }
                    saving.running.push(at);
                    started = true;
                }
                Err(SaveRefused::ChangedOnDisk) => {
                    changed.unsaved = Some("not saved: the file changed on disk since it was read");
                }
                Err(refused) => {
                    editor.error(format!("Not saved: {refused}"));
                    changed.unsaved = Some(NOT_STARTED);
                }
            }
        }
        if !saving.running.is_empty() {
            self.applying.running = Some(running);
            if started {
                self.spawn_saves(false);
                self.start_trims();
            }
            return;
        }
        let changed = std::mem::take(&mut saving.changed);
        running.stage = Stage::Writing;
        let (job, outcomes) = (running.job.clone(), running.outcomes.clone());
        self.applying.running = Some(running);
        self.editor.message(said(&outcomes, &changed, &job.words()));
        self.on_apply_thread(move || ApplyStep::Written(Box::new(job.finish(&outcomes, &changed))));
        self.request_redraw();
    }
}
