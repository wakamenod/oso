//! Org mode's tangle in the app (ADR 0228, "Tangle: reach and the one-time question"): what
//! `org-babel-tangle` and `org-tangle-forget` ask, the question that lists an Org file's
//! targets, the record of the files the person said yes to, and the report.
//!
//! Must not depend on: how a frame is drawn.
//!
//! - A tangle takes the buffer's text as it is, and its thread (`work`) plans it, looks at each
//!   target, and later writes them, so that the UI thread never parses or touches a file.
//! - A refusal comes before any question: the plan's, with its line, or a target's that is a
//!   directory, not a regular file, read-only or the Org file itself, and nothing is written.
//! - The person is asked unless the file's whole target set is the one they said yes to
//!   (`remembered`). The question lists the set, marking the paths new since that yes; `y`
//!   writes and remembers it, `n` or `C-g` writes nothing and remembers nothing. With `C-u` or
//!   `C-u C-u`, the set asked about is still the whole file's. If only the scope can tangle,
//!   as the rest of the file is refused, the question lists the scope's targets and says why
//!   the rest cannot, and its yes writes but is not remembered.
//! - A target a buffer with unsaved changes visits is skipped, as a conflict; the others are
//!   written, and buffers visiting them read them again by ADR 0083's rules.
//! - The echo area says how it went (`report`), and `*Tangle*` lists each target of the latest
//!   run.
//! - A buffer an agent or something outside oso changed since its last yes asks again
//!   (ADR 0228, Q11), and each `.org` file the person saves tangles after the save (`saved`).

pub(super) mod outline;
mod question;
mod remembered;
mod report;
mod saved;
pub(super) mod work;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use oso_core::buffer::{BufferId, ChangedBy, Mode};
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, TangleRequest};
use oso_core::org::tangle::{Scope, Target};

use super::{App, Waker};
use crate::commands::org::{FORGET_ANSWER, FORGET_HISTORY};
use work::{Done, Job, Planned, Row};

/// The tangle's state in the app.
#[derive(Default)]
pub(super) struct Tangle {
    /// The Org files whose targets the person said yes to.
    remembered: remembered::Remembered,
    /// The thread's jobs, once one was sent.
    jobs: Option<Sender<Job>>,
    /// The number of the latest tangle the command asked: what an older one found is dropped.
    number: u64,
    /// The number the latest job of either the command or a save took.
    last: u64,
    /// The buffer the command's latest tangle was asked of, and how it was then.
    asked: Option<Asked>,
    /// What a save after which an Org file tangles needs, from its start to its end, by buffer.
    saving: std::collections::HashMap<BufferId, saved::Saving>,
    /// The tangles saves started and not yet ended, by number, with who changed the text saved.
    after_saves: std::collections::HashMap<u64, Option<ChangedBy>>,
    /// Saves' plans that wait for the record to be read.
    saves_waiting: Vec<Planned>,
    /// The Org files opened before the record was read, which are judged once it is.
    unjudged: Vec<saved::Opened>,
    /// When an exit that waits for the tangles saves started goes anyway.
    exit_held: Option<std::time::Instant>,
    /// A plan that waits for the record to be read.
    waiting: Option<Box<Planned>>,
    /// The question open, and the plan it asks about.
    asking: Option<question::Asking>,
    /// `*Tangle*`, once a run was reported, the Org file's home, and the path of each of its
    /// rows, the second line's first.
    report: Option<BufferId>,
    rows: Vec<PathBuf>,
}

impl Tangle {
    /// The tangle, with the record read from the state directory's `org/`, the thread waking
    /// the loop through `waker` once it has read. Never a test's: a test must not touch the
    /// person's state directory.
    pub(super) fn new(waker: &Waker) -> Self {
        let directory = (!cfg!(test))
            .then(oso_platform::privacy::state_dir)
            .flatten()
            .map(|state| state.join(crate::app::agent::sites::TANGLE_FILES.directory));
        let waker = waker.clone();
        Self {
            remembered: remembered::Remembered::start(directory, move || {
                let _ = waker.send(super::UserEvent::Tangle(Done::Read));
            }),
            ..Self::default()
        }
    }
}

/// The buffer the command's tangle was asked of, who other than the person changed it then,
/// and its revision then: its yes vouches for that text and no later one.
#[derive(Clone, Copy, Debug)]
struct Asked {
    buffer: BufferId,
    changed_by: Option<ChangedBy>,
    revision: u64,
}

impl Tangle {
    /// The number of the next job.
    fn next_number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }
}

impl App {
    /// Carries out what the tangle commands asked since the last event, then closes a question
    /// answered `n` or taken away.
    pub(super) fn sync_tangle(&mut self) {
        self.tangle.remembered.take_read();
        for request in self.editor.take_tangle_requests() {
            match request {
                TangleRequest::Tangle { buffer, scope } => self.start_tangle(buffer, scope),
                TangleRequest::Confirmed => self.tangle_confirmed(),
                TangleRequest::ForgetPrompt => self.tangle_forget_prompt(),
                TangleRequest::Forget(file) => self.tangle_forget(&file),
                TangleRequest::Visit { buffer, line } => self.tangle_visit(buffer, line),
            }
        }
        if let Some(asking) = &self.tangle.asking
            && !asking.open(&self.editor)
        {
            let asking = self.tangle.asking.take();
            question::close(&mut self.editor, asking);
        }
    }

    /// The thread found something.
    pub(super) fn tangle_done(&mut self, event_loop: &super::shell::Loop<'_>, done: Done) {
        match done {
            Done::Read => {
                self.tangle.remembered.take_read();
                self.judge_unjudged();
                if let Some(planned) = self.tangle.waiting.take() {
                    self.tangle_planned(planned);
                }
                for planned in std::mem::take(&mut self.tangle.saves_waiting) {
                    self.save_planned(Box::new(planned));
                }
            }
            Done::Planned(planned) if self.tangle.after_saves.contains_key(&planned.number) => {
                self.save_planned(planned);
            }
            Done::Planned(planned) if planned.number == self.tangle.number => {
                self.tangle_planned(planned);
            }
            Done::Said { number, said } if self.tangle.after_saves.remove(&number).is_some() => {
                self.editor.message(said);
            }
            Done::Said { number, said } if number == self.tangle.number => {
                self.editor.message(said);
            }
            Done::Untangled { number } => {
                self.tangle.after_saves.remove(&number);
            }
            Done::Written { number, name, rows } => {
                self.tangle.after_saves.remove(&number);
                self.tangle_written(&name, &rows);
            }
            Done::Planned(_) | Done::Said { .. } => {}
        }
        self.exit_after_tangles(event_loop);
        self.request_redraw();
    }

    /// Asks the thread to plan `buffer`'s text for `scope`, as it is now.
    fn start_tangle(&mut self, buffer: BufferId, scope: Scope) {
        let Some(shown) = self.editor.buffer(buffer) else {
            return;
        };
        let (Some(source), true) = (shown.path(), shown.mode() == Mode::Org) else {
            return self.editor.message("Not an Org buffer visiting a file");
        };
        let source = std::path::absolute(source).unwrap_or_else(|_| source.to_path_buf());
        let text = shown.text().clone();
        let asked = Asked {
            buffer,
            changed_by: shown.changed_by(),
            revision: shown.revision(),
        };
        // A tangle asked again replaces one not yet answered.
        self.tangle.number = self.tangle.next_number();
        self.tangle.asked = Some(asked);
        self.tangle.waiting = None;
        let asking = self.tangle.asking.take();
        question::close(&mut self.editor, asking);
        let job = Job::Plan {
            number: self.tangle.number,
            text,
            source,
            scope,
            quiet: false,
        };
        self.send_tangle(job);
    }

    /// Sends `job` to the thread, starting it first if it is not running.
    fn send_tangle(&mut self, job: Job) {
        if self.tangle.jobs.is_none() {
            self.tangle.jobs = work::start(self.waker.clone());
        }
        let sent = (self.tangle.jobs.as_ref()).is_some_and(|jobs| jobs.send(job).is_ok());
        if !sent {
            self.tangle.jobs = None;
            self.editor
                .message("Nothing was tangled: the tangle's thread is not running");
        }
    }

    /// A plan came: written at once if its set is the one the person said yes to and no one
    /// else changed the buffer since, else asked about. One that comes before the record was
    /// read waits for it.
    fn tangle_planned(&mut self, mut planned: Box<Planned>) {
        if !self.tangle.remembered.ready() {
            self.tangle.waiting = Some(planned);
            return;
        }
        planned.changed_by = self.tangle.asked.and_then(|asked| asked.changed_by);
        let before = match next(&self.tangle.remembered, &planned) {
            Next::Ask(before) => before,
            // The same set, after someone else changed the buffer: asked, with nothing new.
            Next::Write if planned.changed_by.is_some() => Some(planned.set.paths().to_vec()),
            Next::Write => {
                let Planned {
                    number,
                    name,
                    targets,
                    ..
                } = *planned;
                return self.write_targets(number, name, targets);
            }
        };
        match question::ask(&mut self.editor, planned, before.as_deref()) {
            Ok(asking) => self.tangle.asking = Some(asking),
            Err(said) => self.editor.message(said),
        }
    }

    /// The person said yes: the set is remembered, unless only a part could tangle, and the
    /// targets are written.
    fn tangle_confirmed(&mut self) {
        let Some(asking) = self.tangle.asking.take() else {
            return self
                .editor
                .message("Nothing was tangled: the question was no longer open");
        };
        let planned = question::close(&mut self.editor, Some(asking));
        let Some(planned) = planned else {
            return;
        };
        if planned.number != self.tangle.number {
            return;
        }
        let asked = self.tangle.asked.take();
        let stamp = (asked.and_then(|asked| self.editor.buffer(asked.buffer)))
            .and_then(|buffer| buffer.baseline()?.file);
        match remember_yes(&mut self.tangle.remembered, &planned, stamp) {
            Some(false) => self.editor.message(format!(
                "{}'s targets cannot be remembered, so its next tangle asks again",
                planned.name
            )),
            // The person vouched for the text they saw: the mark goes, unless it changed since.
            Some(true) => {
                if let Some(asked) = asked
                    && let Some(buffer) = self.editor.buffer_mut(asked.buffer)
                    && buffer.revision() == asked.revision
                {
                    buffer.forget_changed_by();
                }
            }
            None => {}
        }
        let Planned {
            number,
            name,
            targets,
            ..
        } = *planned;
        self.write_targets(number, name, targets);
    }

    /// Writes `targets` on the thread, skipping each that a buffer with unsaved changes visits.
    fn write_targets(&mut self, number: u64, name: String, targets: Vec<Target>) {
        let targets = (targets.into_iter())
            .map(|target| {
                let skipped = unsaved_visit(&self.editor, &target.path);
                (target, skipped)
            })
            .collect();
        self.send_tangle(Job::Write {
            number,
            name,
            targets,
        });
    }

    /// The targets were written: says how, lists them in `*Tangle*`, and has the buffers
    /// visiting them look at their files again.
    fn tangle_written(&mut self, name: &str, rows: &[Row]) {
        let home = oso_platform::privacy::home().unwrap_or_default();
        self.editor.message(report::said(rows, &home));
        let buffer = match self.tangle.report {
            Some(id) if self.editor.buffer(id).is_some() => id,
            _ => {
                let id = self.editor.add_internal_buffer("*Tangle*", Mode::Tangle);
                if let Some(shown) = self.editor.buffer_mut(id) {
                    shown.withhold_from_agents();
                }
                id
            }
        };
        self.tangle.report = Some(buffer);
        self.editor
            .set_internal_text(buffer, &report::text(name, rows, &home));
        self.tangle.rows = rows.iter().map(|row| row.path.clone()).collect();
        self.files_written();
    }

    /// Reads which remembered Org file to forget, the current buffer's first.
    fn tangle_forget_prompt(&mut self) {
        self.tangle.remembered.take_read();
        if !self.tangle.remembered.ready() {
            return self
                .editor
                .message("The Org files that tangle unasked are still being read");
        }
        let current = self.editor.current().1.path().map(Path::to_path_buf);
        let mut files: Vec<&Path> = self.tangle.remembered.files().collect();
        if files.is_empty() {
            return self
                .editor
                .message("No Org file tangles unasked: none was answered yes");
        }
        if let Some(current) = &current
            && let Some(at) = files.iter().position(|file| file == current)
        {
            let file = files.remove(at);
            files.insert(0, file);
        }
        let items: Arc<[Candidate]> = (files.iter())
            .map(|file| Candidate::new(file.to_string_lossy().as_ref(), "", ""))
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        self.dispatcher
            .read_for_host(&mut self.editor, FORGET_ANSWER, |editor| {
                editor.open_completion_as("Forget tangle approval: ", FORGET_HISTORY, items, style)
            });
    }

    /// Forgets the Org file `file`, as the prompt gave it.
    fn tangle_forget(&mut self, file: &str) {
        self.tangle.remembered.take_read();
        let path = Path::new(file);
        let name = path.file_name().map_or_else(
            || file.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        if self.tangle.remembered.forget(path) {
            self.editor
                .message(format!("Forgot {name}: its next tangle asks again"));
        } else {
            self.editor.message(format!("{name} was not remembered"));
        }
    }

    /// Visits the target of `*Tangle*`'s row at `line`.
    fn tangle_visit(&mut self, buffer: BufferId, line: usize) {
        if self.tangle.report != Some(buffer) {
            return;
        }
        let Some(path) = line
            .checked_sub(1)
            .and_then(|row| self.tangle.rows.get(row))
            .cloned()
        else {
            return self.editor.message("No target on this line");
        };
        self.editor.request_visit(path, oso_core::load::UNASKED);
        self.serve_files();
    }
}

/// What a plan comes to.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Written at once: its set is the whole file's, and the one the person said yes to.
    Write,
    /// Asked about, with the set the person said yes to before, if any.
    Ask(Option<Vec<PathBuf>>),
}

/// What `planned` comes to, by the record `remembered`, which must have been read.
fn next(remembered: &remembered::Remembered, planned: &Planned) -> Next {
    let before = (planned.canonical.as_deref()).and_then(|file| remembered.targets(file));
    if planned.partial.is_none() && before == Some(planned.set.paths()) {
        Next::Write
    } else {
        Next::Ask(before.map(<[PathBuf]>::to_vec))
    }
}

/// Remembers the set of `planned`, which the person said yes to, with its file's `stamp`:
/// whether it was, or `None` when only a part of its file could tangle, whose yes is never
/// remembered.
fn remember_yes(
    remembered: &mut remembered::Remembered,
    planned: &Planned,
    stamp: Option<oso_core::buffer::FileStamp>,
) -> Option<bool> {
    if planned.partial.is_some() {
        return None;
    }
    let kept = (planned.canonical.as_deref())
        .is_some_and(|file| remembered.remember(file, planned.set.paths(), stamp));
    Some(kept)
}

/// Whether a buffer with unsaved changes visits `path`, by its path or where it was found:
/// a target it visits is not written over them (ADR 0228, ADR 0083).
fn unsaved_visit(editor: &oso_core::editor::Editor, path: &Path) -> bool {
    editor.buffers().any(|(_, buffer)| {
        let visits = buffer.path() == Some(path)
            || (buffer.baseline()).is_some_and(|baseline| baseline.location == path);
        visits && buffer.is_modified()
    })
}

#[cfg(test)]
mod tests;
