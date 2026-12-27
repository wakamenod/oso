//! Applying a list's changes to its files (ADR 0368, "Applying"), on the UI thread: opening the
//! files no buffer holds, judging each, asking once, and changing the buffers one a turn of the
//! loop, then saving them (`saving`).
//!
//! Must not depend on: key presses or how a frame is drawn. The lines' places are found, and the
//! list written again, on a thread of their own, `oso-apply`; the saver's threads write the files.
//!
//! - Nothing changes before every file is open and judged, every line placed, and the person
//!   asked, if some lines are refused. A refusal is a line's or a file's, not the whole apply's.
//! - A file opened for it shows nowhere, and starts no language server until a window shows it. It
//!   is closed again if it was not changed, unless the person showed it meanwhile.
//! - One apply runs at a time; `C-g` stops it until its first buffer changes.

mod saving;

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::thread;

use oso_core::buffer::{Buffer, BufferId, Verdict};
use oso_core::editor::{
    Editor, PlacedFile, ResultOutcome, ResultsApplied, ResultsApply, ResultsChanged,
    ResultsRequest, ResultsTarget,
};
use oso_core::minibuffer::PromptId;

use super::super::loads::opened::{Held, found_elsewhere, held_elsewhere};
use super::super::{App, UserEvent};
use saving::{Saving, left_unsaved};

/// The most files with changed lines in one apply: each stays open, and costs a little at every key
/// (ADR 0062).
const MAX_FILES: usize = 200;

/// The largest file opened for an apply.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The most files loading at a time.
const AT_ONCE: usize = 8;

/// Changed lines and what became of them.
type Outcomes = Vec<(usize, ResultOutcome)>;

/// What `oso-apply` did, or a turn of the loop taken between two buffers.
pub(crate) enum ApplyStep {
    Placed(Vec<PlacedFile>, Outcomes),
    Turn,
    Written(Box<ResultsApplied>),
    /// The thread panicked.
    Failed,
}

impl std::fmt::Debug for ApplyStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Placed(..) => "Placed",
            Self::Turn => "Turn",
            Self::Written(_) => "Written",
            Self::Failed => "Failed",
        })
    }
}

/// The apply that runs, and the files opened for one that no window has shown.
#[derive(Default)]
pub(in crate::app) struct Applying {
    running: Option<Running>,
    /// How many applies began: the number of the one that runs.
    begun: u64,
    unshown: HashSet<BufferId>,
}

impl Applying {
    /// Whether the apply `number` is the one that runs.
    fn takes(&self, number: u64) -> bool {
        self.running.is_some() && number == self.begun
    }

    /// A file a window shows is the person's: it stays open, and starts what its open would.
    /// Returns whether one was shown or closed since the last call.
    fn forget_shown(&mut self, editor: &Editor) -> bool {
        if self.unshown.is_empty() {
            return false;
        }
        let shown: HashSet<BufferId> = editor.windows().map(|window| window.buffer()).collect();
        let before = self.unshown.len();
        (self.unshown).retain(|id| !shown.contains(id) && editor.buffer(*id).is_some());
        if let Some(running) = &mut self.running {
            running.opened.retain(|id| !shown.contains(id));
        }
        self.unshown.len() < before
    }
}

struct Running {
    apply: ResultsApply,
    outcomes: Outcomes,
    /// The buffers opened for it that the person has not shown.
    opened: Vec<BufferId>,
    stage: Stage,
}

enum Stage {
    Opening {
        waiting: VecDeque<(usize, PathBuf)>,
        /// Each file in a buffer, and whether it was opened for this.
        open: Vec<(usize, PathBuf, BufferId, bool)>,
    },
    Placing,
    Asking(PromptId, Vec<PlacedFile>),
    Changing {
        waiting: VecDeque<PlacedFile>,
        changed: Vec<ResultsChanged>,
    },
    Saving(Saving),
    Writing,
}

const OUTSIDE: &str = "its file is outside the directory searched";
const MOVED: &str = "its path leads to another file now";

/// Why the file at `path` is refused by its path alone, under the searched directory `root`.
fn refused_by_path(root: &Path, path: &Path) -> Option<&'static str> {
    let git = Component::Normal(".git".as_ref());
    let Ok(under) = path.strip_prefix(root) else {
        return Some(OUTSIDE);
    };
    if under.components().any(|part| part == Component::ParentDir) {
        Some(OUTSIDE)
    } else if under.components().any(|part| part == git) {
        Some("its file is in a .git directory")
    } else if Buffer::name_may_hold_secrets(path) {
        Some("its file may hold secrets")
    } else {
        None
    }
}

/// Whether `buffer` is not judged or read yet.
fn waits(buffer: &Buffer) -> bool {
    buffer.verdict() == Verdict::Unjudged || (!buffer.is_secret() && buffer.loading().is_some())
}

/// The buffer that holds the file at `path`, whose own is `id`, opened for this if `ours`; or why
/// its lines are refused. Another buffer than `id` where `path` is a link to that one's file.
fn judge(
    editor: &Editor,
    path: &Path,
    (id, ours): (BufferId, bool),
) -> Result<BufferId, &'static str> {
    let buffer = editor.buffer(id).ok_or("its file could not be opened")?;
    if buffer.agent_pending() {
        return Err("its file is still opening for the agent");
    }
    if buffer.is_secret() {
        return Err("its file may hold secrets");
    }
    if buffer.read_only().is_some() {
        return Err("its file cannot be edited");
    }
    if !ours {
        return Ok(id);
    }
    // A link to a file of another name is judged by where that leads, once the root is known.
    if buffer
        .baseline()
        .is_none_or(|baseline| baseline.file.is_none())
    {
        return Err(found_elsewhere(buffer, path.file_name()).unwrap_or("its file is not there"));
    }
    let Some(held) = held_elsewhere(editor, id) else {
        return Ok(id);
    };
    let there = |id| {
        editor
            .buffer(id)
            .and_then(|buffer| Some(&buffer.baseline()?.location))
    };
    match held {
        Held::Same(other) if there(other) == there(id) => judge(editor, path, (other, false)),
        Held::Same(_) | Held::Stale => Err("its file is open under another name"),
    }
}

/// Puts `target` among `targets`, or its file with the one whose buffer or file at `place` is the
/// same: where a file and a link to it were both opened, each is found to be held by the other.
fn group(targets: &mut Vec<(ResultsTarget, PathBuf)>, target: ResultsTarget, place: PathBuf) {
    let same = (targets.iter_mut())
        .find(|(other, there)| other.buffer == target.buffer || *there == place);
    match same {
        Some((other, _)) => other.files.extend(target.files),
        None => targets.push((target, place)),
    }
}

/// The question before a change of only some lines.
fn question_of(outcomes: &Outcomes) -> Option<String> {
    let all = outcomes.len();
    let refused = (outcomes.iter())
        .filter(|(_, outcome)| outcome.refused().is_some())
        .count();
    let can = all - refused;
    (refused > 0 && can > 0).then(|| {
        let s = if can == 1 { "" } else { "s" };
        format!("{can} of {all} lines can be changed, {refused} cannot: apply the {can} line{s}?")
    })
}

/// Why the lines of `target`, whose file is at `place`, links followed, are refused, if they are:
/// it is outside the directory of `apply`, which leads to `root`. The one file of a list of its
/// lines is the buffer that was listed, wherever it is, or once that was killed, what is at its
/// place still.
fn refused_by_place(
    apply: &ResultsApply,
    root: Option<&Path>,
    (target, place): (&ResultsTarget, &Path),
) -> Option<&'static str> {
    if let Some(file) = apply.listed_file() {
        return (target.buffer != file.buffer && *place != *file.place).then_some(MOVED);
    }
    // As the root is spelled, or as its links lead.
    let roots = [Some(apply.root()), root];
    let root = (roots.into_iter().flatten()).find(|root| place.starts_with(root));
    root.map_or(Some(OUTSIDE), |root| refused_by_path(root, place))
}

/// Places the lines of `targets`, each with the real place of its file, refusing those outside
/// `apply`'s directory, links followed.
fn place(apply: &ResultsApply, targets: &[(ResultsTarget, PathBuf)]) -> ApplyStep {
    let root = fs::canonicalize(apply.root()).ok();
    let (mut placed, mut outcomes) = (Vec::new(), Vec::new());
    for (target, place) in targets {
        match refused_by_place(apply, root.as_deref(), (target, place)) {
            None => placed.push(apply.place(target)),
            Some(why) => {
                outcomes.extend(
                    target
                        .files
                        .iter()
                        .flat_map(|&file| apply.refuse(file, why)),
                );
            }
        }
    }
    ApplyStep::Placed(placed, outcomes)
}

impl App {
    /// After an event: what the lists' commands asked of an apply, and its next step, if that waits
    /// for no thread.
    pub(super) fn sync_applying(&mut self) {
        if self.applying.forget_shown(&self.editor) {
            self.starting.ask();
        }
        for request in self.editor.take_results_requests() {
            match request {
                ResultsRequest::Apply(apply) => self.begin_applying(apply),
                ResultsRequest::Confirm => self.confirm_applying(),
                ResultsRequest::Cancel => self.stop_applying("Stopped: nothing changed"),
            }
        }
        self.step_opening();
        self.step_saving();
        // Closed with no yes, which would have taken it first.
        if let Some(Stage::Asking(question, _)) = self.stage()
            && !self
                .editor
                .prompts()
                .iter()
                .any(|prompt| prompt.id() == *question)
        {
            self.stop_applying("Nothing changed");
        }
    }

    fn stage(&self) -> Option<&Stage> {
        self.applying.running.as_ref().map(|running| &running.stage)
    }

    /// Whether buffer `id` opened for an apply that runs: its load shows and says nothing.
    fn opened_for_an_apply(&self, id: BufferId) -> bool {
        (self.applying.running.as_ref()).is_some_and(|running| running.opened.contains(&id))
    }

    /// Whether a server's edit or an apply opened `id`, which says itself what came of it.
    pub(in crate::app) fn opened_unshown(&self, id: BufferId) -> bool {
        self.opened_for_an_edit(id) || self.opened_for_an_apply(id)
    }

    /// Whether buffer `id` opened for an apply and no window has shown it: it starts no server.
    pub(in crate::app) fn unshown_since_an_apply(&self, id: BufferId) -> bool {
        self.applying.unshown.contains(&id)
    }

    fn begin_applying(&mut self, apply: ResultsApply) {
        self.request_redraw();
        if self.applying.running.is_some() {
            return self.editor.message("Changes are being applied already");
        }
        if self.server_edit_waits() {
            return self
                .editor
                .error("A language server's edit waits: answer it first");
        }
        let files = apply.files();
        if files.len() > MAX_FILES {
            return self.editor.error(format!(
                "Lines of {} files were changed; at most {MAX_FILES} files are changed at a time",
                files.len()
            ));
        }
        let paths: HashSet<&Path> = files.iter().map(|file| file.path.as_path()).collect();
        let held: HashMap<PathBuf, BufferId> = (self.editor.buffers())
            .filter_map(|(id, buffer)| {
                let path = buffer.path().filter(|path| paths.contains(path))?;
                Some((path.to_path_buf(), id))
            })
            .collect();
        // The buffer whose lines were listed, though its file may have another name since.
        let listed = (apply.listed_file().map(|file| file.buffer))
            .filter(|&id| self.editor.buffer(id).is_some());
        let (mut waiting, mut open, mut outcomes) = (VecDeque::new(), Vec::new(), Vec::new());
        for file in files {
            if let Some(id) = listed {
                open.push((file.file, file.path, id, false));
            } else if let Some(why) = refused_by_path(apply.root(), &file.path) {
                outcomes.extend(apply.refuse(file.file, why));
            } else if let Some(&id) = held.get(&file.path) {
                open.push((file.file, file.path, id, false));
            } else {
                waiting.push_back((file.file, file.path));
            }
        }
        self.applying.begun += 1;
        self.applying.running = Some(Running {
            apply,
            outcomes,
            opened: Vec::new(),
            stage: Stage::Opening { waiting, open },
        });
    }

    /// Opens the next files, and once all are read and judged has their lines placed.
    fn step_opening(&mut self) {
        let Some(mut running) = self.applying.running.take() else {
            return;
        };
        let Stage::Opening { waiting, open } = &mut running.stage else {
            self.applying.running = Some(running);
            return;
        };
        let loading = |editor: &Editor, id| editor.buffer(id).is_some_and(waits);
        let mut now = (open.iter())
            .filter(|(_, _, id, _)| loading(&self.editor, *id))
            .count();
        while now < AT_ONCE
            && let Some((file, path)) = waiting.pop_front()
        {
            if let Some(id) = self.visit(path.clone(), MAX_BYTES) {
                running.opened.push(id);
                self.applying.unshown.insert(id);
                open.push((file, path, id, true));
                now += 1;
            } else {
                let why = "its file could not be opened";
                running.outcomes.extend(running.apply.refuse(file, why));
            }
        }
        if now > 0 {
            self.applying.running = Some(running);
            return;
        }
        let open = std::mem::take(open);
        let targets = self.targets_of(&running.apply, open, &mut running.outcomes);
        running.stage = Stage::Placing;
        let apply = running.apply.clone();
        self.applying.running = Some(running);
        self.on_apply_thread(move || place(&apply, &targets));
    }

    /// The buffers of the files `open`, judged, each once, and where its file really is. The lines
    /// of the others are refused into `outcomes`.
    fn targets_of(
        &self,
        apply: &ResultsApply,
        open: Vec<(usize, PathBuf, BufferId, bool)>,
        outcomes: &mut Outcomes,
    ) -> Vec<(ResultsTarget, PathBuf)> {
        let mut targets: Vec<(ResultsTarget, PathBuf)> = Vec::new();
        for (file, path, id, ours) in open {
            let judged = judge(&self.editor, &path, (id, ours))
                .and_then(|id| Ok((id, self.editor.buffer(id).ok_or("its buffer is gone")?)));
            let (id, buffer) = match judged {
                Ok(judged) => judged,
                Err(why) => {
                    outcomes.extend(apply.refuse(file, why));
                    continue;
                }
            };
            let baseline = buffer.baseline();
            let target = ResultsTarget {
                buffer: id,
                revision: buffer.revision(),
                text: buffer.text().clone(),
                stamp: (baseline.and_then(|baseline| baseline.file))
                    .filter(|_| !buffer.is_modified()),
                files: vec![file],
            };
            let place = baseline.map_or(path, |found| found.location.clone());
            group(&mut targets, target, place);
        }
        targets
    }

    /// Runs `work` on `oso-apply`, whose step comes back as an event.
    fn on_apply_thread(&mut self, work: impl FnOnce() -> ApplyStep + Send + 'static) {
        let (waker, number) = (self.waker.clone(), self.applying.begun);
        let started = thread::Builder::new()
            .name("oso-apply".into())
            .spawn(move || {
                let step = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
                let step = step.unwrap_or_else(|_| {
                    log::warn!("an apply of a list's changes panicked");
                    ApplyStep::Failed
                });
                let _ = waker.send(UserEvent::Applying(number, Box::new(step)));
            });
        if started.is_err() {
            self.applying_failed();
        }
    }

    /// A step of the apply `number` came: one that was stopped is not taken for the next.
    pub(in crate::app) fn applying_stepped(&mut self, number: u64, step: ApplyStep) {
        if !self.applying.takes(number) {
            return;
        }
        match step {
            ApplyStep::Placed(placed, outcomes) => self.applying_placed(placed, outcomes),
            ApplyStep::Turn => self.change_next(),
            ApplyStep::Written(applied) => {
                if let Some(running) = self.applying.running.take() {
                    self.editor.results_applied(&running.apply, *applied);
                }
            }
            ApplyStep::Failed => self.applying_failed(),
        }
        self.request_redraw();
    }

    /// The lines were placed: asks if only some can be changed.
    fn applying_placed(&mut self, placed: Vec<PlacedFile>, refused: Outcomes) {
        let Some(running) = (self.applying.running.as_mut())
            .filter(|running| matches!(running.stage, Stage::Placing))
        else {
            return self.freer.free(placed);
        };
        running.outcomes.extend(refused);
        let mut all = running.outcomes.clone();
        all.extend(
            placed
                .iter()
                .flat_map(|placed| placed.outcomes.iter().copied()),
        );
        let Some(question) = question_of(&all) else {
            return self.begin_changing(placed);
        };
        match self.editor.ask(question, "search-results-apply-confirm") {
            Ok(prompt) => running.stage = Stage::Asking(prompt, placed),
            Err(_) => self.stop_applying("Too many prompts are open: nothing changed"),
        }
    }

    /// `search-results-apply-confirm`, the question's `y`.
    fn confirm_applying(&mut self) {
        let Some(running) = self.applying.running.as_mut() else {
            return;
        };
        // Only the `y` of its own question, which has closed by now.
        let open = |question| {
            self.editor
                .prompts()
                .iter()
                .any(|prompt| prompt.id() == question)
        };
        if let Stage::Asking(question, placed) = &mut running.stage
            && !open(*question)
        {
            let placed = std::mem::take(placed);
            self.begin_changing(placed);
        }
    }

    /// Changes the buffers of `placed`, one now and one each turn of the loop.
    fn begin_changing(&mut self, placed: Vec<PlacedFile>) {
        let Some(running) = self.applying.running.as_mut() else {
            return;
        };
        if !self.editor.hold_results(&running.apply) {
            return self.stop_applying("The list was edited meanwhile: nothing changed");
        }
        running.stage = Stage::Changing {
            waiting: placed.into(),
            changed: Vec::new(),
        };
        self.change_next();
    }

    fn change_next(&mut self) {
        let Some(running) = self.applying.running.as_mut() else {
            return;
        };
        let Stage::Changing { waiting, changed } = &mut running.stage else {
            return;
        };
        if let Some(mut placed) = waiting.pop_front() {
            let had_unsaved =
                (self.editor.buffer(placed.buffer)).is_some_and(|buffer| buffer.is_modified());
            let after = self.editor.apply_results_to(&mut placed);
            running.outcomes.extend(placed.outcomes.iter().copied());
            if let Some((revision, text)) = after {
                running.opened.retain(|id| *id != placed.buffer);
                changed.push(ResultsChanged {
                    placed,
                    revision,
                    text,
                    unsaved: left_unsaved(had_unsaved),
                });
            }
        }
        if !waiting.is_empty() {
            let _ = self.waker.send(UserEvent::Applying(
                self.applying.begun,
                Box::new(ApplyStep::Turn),
            ));
            return self.request_redraw();
        }
        running.stage = Stage::Saving(Saving::of(std::mem::take(changed)));
        self.close_opened();
        self.step_saving();
    }

    /// Ends the apply before any buffer changed, saying `why`. What was typed stays.
    fn stop_applying(&mut self, why: &str) {
        let before = matches!(
            self.stage(),
            Some(Stage::Opening { .. } | Stage::Placing | Stage::Asking(..))
        );
        if before {
            self.close_opened();
            self.applying.running = None;
            self.editor.message(why);
            self.request_redraw();
        }
    }

    /// The thread could not start or panicked. Before a buffer changed nothing has; after it, the
    /// list keeps what was typed, whose lines read as typed at the next apply.
    fn applying_failed(&mut self) {
        self.close_opened();
        if let Some(running) = self.applying.running.take() {
            self.editor.release_results(&running.apply);
            self.editor.error("The changes could not all be applied");
        }
    }

    /// Closes what was opened for the apply and neither changed, edited nor shown.
    fn close_opened(&mut self) {
        let Some(running) = self.applying.running.as_mut() else {
            return;
        };
        for id in std::mem::take(&mut running.opened) {
            if (self.editor.buffer(id)).is_some_and(|buffer| !buffer.is_modified()) {
                self.cancel_load(id);
                self.editor.kill_buffer(id);
            }
            self.applying.unshown.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests;
