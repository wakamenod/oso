//! Runs of a project's builds and tests (ADR 0361): what `compile`, `recompile` and `next-error`
//! ask of the host, and what the editor keeps of each run: its command, its buffer and the places
//! in files that its output named.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the host
//! runs the command, reads the places out of what it wrote, and finds the files off the UI thread.
//!
//! - One run is kept a root: a project's, so a worktree has its own, or the directory of a buffer
//!   in no project. Its buffer, `*run: NAME*`, is a shell command's output buffer (`shell_command`)
//!   of [`Mode::Run`]: withheld from agents, and named by `C-x C-c` while the command runs.
//! - At most [`MAX_PLACES`] errors are kept, and as many other places, apart from the text: the
//!   first error stays when the text that named it is gone.
//! - A run that failed leads `M-g n` and `M-g p` to its errors, not to the diagnostics, until the
//!   next one starts or [`Editor::let_run_go`] is told.
//! - The texts that its line numbers mean are kept with it (`texts`).
//! - The tests that failed in it have a view, which stands in for its output (`view`).
//! - It reads the disk, so its root's unsaved files can be saved first (`unsaved`).
//! - At most [`MAX_RUNS`] roots are kept, in memory alone.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::Editor;
use super::shell_command::is_shell_output;
use crate::buffer::{BufferId, Mode};
use crate::minibuffer::PromptId;
use crate::selection::SelectionSet;
use crate::syntax::Highlight;
use crate::window::WindowId;

mod earlier;
mod named_tests;
mod on_save;
mod texts;
mod unsaved;
mod view;

pub use earlier::CommandsRun;
pub use named_tests::NamedTest;
pub use texts::RunOpen;
pub(in crate::editor) use texts::in_root;
pub use unsaved::RunUnsaved;
pub use view::{RunFailure, RunView};

/// The most errors kept of a run, and the most of its other places.
const MAX_PLACES: usize = 1000;
/// The most roots whose last run is kept.
const MAX_RUNS: usize = 64;
/// The most bytes a run's buffer keeps, as an `M-&`'s.
const MAX_OUTPUT: usize = super::MAX_ASYNC_OUTPUT;

/// What a command asks of the host for a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunRequest {
    /// `compile`: run `command` for the root of `buffer`, in it, or with `here` in the directory
    /// that `buffer` stands in. A secret was yanked into it if `secret`. It was picked in the
    /// prompt's list, or an empty answer stood for it, if `row`, and else is the text of the answer.
    Compile {
        buffer: BufferId,
        command: String,
        here: bool,
        secret: bool,
        row: bool,
    },
    /// `compile`'s prompt opened from `buffer`, in a trusted project: list what its files offer.
    Offer { buffer: BufferId, prompt: PromptId },
    /// Run tests: `which`, from the file of `buffer`. With `show` the command shows in `compile`'s
    /// prompt first, as it does the first time in a project.
    Test {
        buffer: BufferId,
        which: TestsAsked,
        show: bool,
    },
    /// `recompile`: run the last command of the root of `buffer` again, or with `edit` read it
    /// in `compile`'s prompt first.
    Again { buffer: BufferId, edit: bool },
    /// The person agreed to stop the run that goes on for the command that waits.
    Replace,
    /// The person's answer about the unsaved files of the run that waits: save them first, or run
    /// with the files as they are on disk.
    Unsaved { save: bool },
    /// `run-on-save-mode`: run the last tests of the root of `buffer` again at each save there, or no more.
    OnSave { buffer: BufferId, on: bool },
    /// `kill-compilation`: stop the run of the root of `buffer`, and at a second, kill it.
    Kill { buffer: BufferId },
    /// `run-show`: show the last run of the root of `buffer`.
    Show { buffer: BufferId },
    /// `run-send`: give the last run of the root of `buffer` to a session that the person picks, with `whole` all that it
    /// wrote and not its tests or errors alone.
    Send { buffer: BufferId, whole: bool },
    /// The session, by its name, that the person picked for it.
    SendTo(String),
    /// Go `count` errors on, or back if it is negative, in the last run of the root of `buffer`.
    Step { buffer: BufferId, count: isize },
    /// Go to that run's first error.
    First { buffer: BufferId },
    /// Show the output of the run in place of its failed tests in the window `window`, or those in
    /// place of it, at the same test.
    Turn { window: WindowId },
    /// Open the place `place` of the run whose buffer is `run`, or with `again` offer the files of
    /// its name even if one was picked before.
    Visit {
        run: BufferId,
        place: usize,
        again: bool,
    },
    /// `run-list-errors`: list the errors and warnings of the last run of the root of `buffer`.
    List { buffer: BufferId },
    /// Go to the row that list took.
    Listed,
    /// Open the file picked, as the prompt offered it, of those that a place's name may mean.
    Pick(String),
}

/// Which tests a command asks to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestsAsked {
    /// The one at the cursor.
    AtPoint,
    /// Those of the file.
    File,
    /// All of the project's.
    All,
}

/// How bad what a run said of a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunSeverity {
    Error,
    Warning,
    /// A note, or a place that belongs to an error said before it.
    Note,
}

/// A place in a file that a run's output names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPlace {
    /// Where it is in the text it came with, then in the run's buffer; `None` once that text is
    /// gone.
    pub range: Option<Range<usize>>,
    pub severity: RunSeverity,
    /// The file, as written.
    pub path: String,
    /// The directory the tool said it was in, as written, if it said one: a path that is not
    /// absolute is looked for there first.
    pub directory: Option<Arc<str>>,
    /// The failure whose calls it is one of, if it is.
    pub trace: Option<RunTrace>,
    /// The line, from 1, and the column, from 1, if one was told.
    pub line: usize,
    pub column: Option<usize>,
}

/// The calls that led to one failure, each a place: `next-error` goes to one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunTrace {
    /// Which failure of the run it is.
    pub number: usize,
    /// Whether the call that failed is told last, as Python tells it, and not first.
    pub last: bool,
}

/// Bytes of a run's text drawn as an error's or a warning's word.
pub type RunWords = (Range<usize>, RunSeverity);

/// What a run wrote: whole lines, and what they say. Places and words are in order, and none
/// lies over another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunText {
    pub text: String,
    pub places: Vec<RunPlace>,
    pub words: Vec<RunWords>,
}

/// How a run does, as the headers of its project's buffers say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    /// It has gone on for `seconds`, and wrote nothing in the last `quiet` whole minutes.
    Goes { seconds: u64, quiet: u64 },
    /// It failed with `errors`, one for a failure, and nobody has looked at its output since.
    Failed { errors: usize },
    /// `failed` of its tests did, and nobody has looked at them since.
    TestsFailed { failed: usize },
}

/// The last run of a root.
#[derive(Debug)]
struct Run {
    /// Which run it is of all that began.
    number: u64,
    root: PathBuf,
    buffer: BufferId,
    directory: PathBuf,
    command: String,
    secret: bool,
    places: Vec<RunPlace>,
    errors: usize,
    /// The place gone to last.
    at: Option<usize>,
    /// The windows of its output that oso itself moved to a place, each with where it stood then.
    put: Vec<view::Put>,
    /// Whether `M-g n` and `M-g p` go by its errors.
    leads: bool,
    /// How many of its places the host had read by each time.
    told: Vec<(usize, SystemTime)>,
    /// The open files' texts as it read them.
    texts: Vec<texts::Kept>,
    ended: bool,
    /// What the headers say of it, unless it was `seen`.
    state: Option<RunState>,
    /// It failed, and a window showed its output since.
    seen: bool,
    view: Option<view::Shown>,
}

/// What the editor keeps of runs: the one started last comes last.
#[derive(Debug, Default)]
pub(super) struct Runs {
    requests: Vec<RunRequest>,
    kept: Vec<Run>,
    /// How many runs began.
    begun: u64,
    /// The saves that runs wait for.
    saving: Vec<unsaved::Saving>,
    /// The commands that ran for each root.
    earlier: Vec<earlier::Earlier>,
    /// Whether the last answer to a prompt was a row of its list, or its default.
    from_row: bool,
    followed: Option<view::Followed>,
    /// The projects whose tests run again at each save of the person's.
    on_save: Vec<PathBuf>,
}

impl Editor {
    /// Asks the host to carry out `request`.
    pub fn request_run(&mut self, request: RunRequest) {
        self.runs.requests.push(request);
    }

    /// What commands asked of the host for runs, oldest first.
    pub fn take_run_requests(&mut self) -> Vec<RunRequest> {
        std::mem::take(&mut self.runs.requests)
    }

    /// The root a run from `buffer` is for: a run's own in its buffer, else the buffer's project's,
    /// else the directory it stands in.
    pub fn run_root(&self, buffer: BufferId) -> PathBuf {
        if let Some(run) = self.runs.kept.iter().find(|run| run.has(buffer)) {
            return run.root.clone();
        }
        (self.buffer(buffer))
            .and_then(|of| self.project(of.project()?))
            .map_or_else(
                || self.process_directory(buffer),
                |project| project.root().to_path_buf(),
            )
    }

    /// Whether `root` is a project's, not the directory of a buffer in none.
    pub fn is_project_root(&self, root: &Path) -> bool {
        self.projects.iter().any(|project| project.root() == root)
    }

    /// Whether `root` is a project's that the person trusts.
    pub fn is_trusted_root(&self, root: &Path) -> bool {
        let list = self.trust_list();
        (self.projects.iter()).any(|project| {
            project.root() == root && list.is_some_and(|list| project.trusted_by(list))
        })
    }

    /// The buffer of the last run of `root`, if it is still there.
    pub fn run_buffer(&self, root: &Path) -> Option<BufferId> {
        let run = self.runs.kept.iter().find(|run| run.root == root)?;
        self.buffer(run.buffer).is_some().then_some(run.buffer)
    }

    /// The run that `next-error` goes by from `buffer`: that of its root, else the one started
    /// last.
    pub fn run_for(&self, buffer: BufferId) -> Option<BufferId> {
        self.run_buffer(&self.run_root(buffer)).or_else(|| {
            (self.runs.kept.iter().rev())
                .map(|run| run.buffer)
                .find(|id| self.buffer(*id).is_some())
        })
    }

    /// The last command of `root`: where it ran, the command, and whether a secret was yanked
    /// into it.
    pub fn run_command(&self, root: &Path) -> Option<(&Path, &str, bool)> {
        let Some(run) = self.runs.kept.iter().find(|run| run.root == root) else {
            return self.carried_command(root);
        };
        Some((&run.directory, &run.command, run.secret))
    }

    /// Notes that `command` starts for `root` in `directory`, and gives the buffer it writes in:
    /// `root`'s, emptied, or a new one.
    pub fn begin_run(
        &mut self,
        root: &Path,
        directory: &Path,
        command: &str,
        secret: bool,
    ) -> BufferId {
        let buffer = match self.run_buffer(root) {
            Some(buffer) => {
                self.set_internal_text(buffer, "");
                buffer
            }
            None => self.add_buffer_of_run(root, "run", Mode::Run),
        };
        let before = self.runs.kept.iter().position(|run| run.root == root);
        let view = before.and_then(|at| self.runs.kept.remove(at).view);
        let texts = self.texts_of(root);
        if self.runs.kept.len() >= MAX_RUNS {
            // The oldest that does not run: its buffer stays, as text alone.
            let running: Vec<BufferId> = self.shell_runs().collect();
            let oldest = (self.runs.kept.iter()).position(|run| !running.contains(&run.buffer));
            if let Some(oldest) = oldest {
                self.runs.kept.remove(oldest);
            }
        }
        self.note_run_command(root, command, secret);
        self.runs.begun += 1;
        self.runs.kept.push(Run {
            number: self.runs.begun,
            root: root.to_path_buf(),
            buffer,
            directory: directory.to_path_buf(),
            command: command.to_owned(),
            secret,
            places: Vec::new(),
            errors: 0,
            at: None,
            put: Vec::new(),
            // While it runs the diagnostics lead: the errors of the run before are gone.
            leads: false,
            told: Vec::new(),
            texts,
            ended: false,
            state: None,
            seen: false,
            view: Run::emptied(view),
        });
        self.bound_run_texts();
        buffer
    }

    /// Notes that the run whose buffer is `id` ended, and whether it failed: one that did and
    /// named an error leads `M-g n` and `M-g p` from here.
    pub fn end_run(&mut self, id: BufferId, failed: bool) {
        if let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) {
            run.leads = failed && run.errors > 0;
        }
        self.trim_run_texts(id);
    }

    /// The run by whose errors `M-g n` and `M-g p` go in `buffer`: its own root's last one, if it
    /// failed and was not let go since. `None` leaves them to the diagnostics.
    pub fn leading_run(&self, buffer: BufferId) -> Option<BufferId> {
        let root = self.run_root(buffer);
        (self.runs.kept.iter())
            .find(|run| run.root == root && run.leads)
            .map(|run| run.buffer)
            .filter(|id| self.buffer(*id).is_some())
    }

    /// Says in the headers how the run whose buffer is `id` does, or nothing.
    pub fn set_run_state(&mut self, id: BufferId, state: Option<RunState>) {
        if let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) {
            run.state = state;
            run.seen = false;
        }
    }

    /// Has the headers say no more that a run failed once a window shows its output.
    pub fn note_runs_seen(&mut self) {
        for run in &mut self.runs.kept {
            let failed = matches!(
                run.state,
                Some(RunState::Failed { .. } | RunState::TestsFailed { .. })
            );
            if failed && self.windows.iter().any(|window| run.has(window.buffer())) {
                run.seen = true;
            }
        }
    }

    /// Something that came by itself took a window from `buffer`. If that was the output of a run that failed, or
    /// its view, and no window shows it now, the headers say again that it failed: the person may not have seen it.
    pub(in crate::editor) fn run_covered(&mut self, buffer: BufferId) {
        if let Some(run) = self.runs.kept.iter_mut().find(|run| run.has(buffer)) {
            run.seen &= self.windows.iter().any(|window| run.has(window.buffer()));
        }
    }

    /// How the run that `next-error` goes by in `buffer` does, if its headers say so.
    pub(in crate::editor) fn run_state_for(&self, buffer: BufferId) -> Option<RunState> {
        // Most of the time there is none, and this is asked for each frame.
        if (self.runs.kept.iter()).all(|run| run.state.is_none() || run.seen) {
            return None;
        }
        let id = self.run_for(buffer)?;
        let run = self.runs.kept.iter().find(|run| run.buffer == id)?;
        run.state.filter(|_| !run.seen)
    }

    /// Leaves `M-g n` and `M-g p` to the diagnostics in the root of the run whose buffer is `id`,
    /// until another run fails there.
    pub fn let_run_go(&mut self, id: BufferId) {
        if let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) {
            run.leads = false;
        }
    }

    /// Adds a buffer of `root`'s runs, `*KIND: NAME*`, NAME its last part, with a number when
    /// another root's has that name.
    pub(super) fn add_buffer_of_run(&mut self, root: &Path, kind: &str, mode: Mode) -> BufferId {
        let last = root.file_name().unwrap_or(root.as_os_str());
        let last: String = (last.to_string_lossy().chars())
            .filter(|c| !c.is_control())
            .collect();
        let name = format!("*{kind}: {last}*");
        let free = |name: &String| !self.buffers.iter().any(|(_, buffer)| buffer.name() == name);
        let name = std::iter::once(name.clone())
            .chain((2..).map(|n| format!("{name}<{n}>")))
            .find(free)
            .unwrap_or(name);
        let id = self.add_internal_buffer(name, mode);
        self.set_buffer_directory(id, root.to_path_buf());
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Adds what a run wrote at the end of its buffer `id`, taking out the oldest lines past
    /// 8 MiB, and keeps the places it names. Cursors at the end stay at the end. Nothing happens
    /// to another buffer.
    pub fn append_run_text(&mut self, id: BufferId, text: RunText) {
        if !(self.buffer(id)).is_some_and(|of| is_shell_output(of) && of.mode() == Mode::Run) {
            return;
        }
        let RunText {
            text,
            mut places,
            words,
        } = text;
        let Some(at) = self.runs.kept.iter().position(|run| run.buffer == id) else {
            self.append_marked(id, &text, MAX_OUTPUT, &[]);
            return;
        };
        let run = &self.runs.kept[at];
        let (mut errors, mut others) = (run.errors, run.places.len() - run.errors);
        places.retain(|place| {
            let count = match place.severity {
                RunSeverity::Error => &mut errors,
                RunSeverity::Warning | RunSeverity::Note => &mut others,
            };
            *count += 1;
            *count <= MAX_PLACES
        });
        let mut marks: Vec<(Range<usize>, Highlight)> = (places.iter())
            .filter_map(|place| Some((place.range.clone()?, Highlight::RunPlace)))
            .chain(words.into_iter().map(|(range, severity)| {
                let face = match severity {
                    RunSeverity::Error => Highlight::SessionFailed,
                    RunSeverity::Warning => Highlight::UsageWarning,
                    RunSeverity::Note => Highlight::RunPlace,
                };
                (range, face)
            }))
            .collect();
        marks.sort_by_key(|(range, _)| range.start);
        let added = self.append_marked(id, &text, MAX_OUTPUT, &marks);
        let run = &mut self.runs.kept[at];
        for place in &mut run.places {
            place.range = (place.range.take()).and_then(|range| {
                let start = range.start.checked_sub(added.taken)?;
                Some(start..range.end - added.taken)
            });
        }
        for mut place in places {
            place.range = place.range.and_then(|range| added.place(&range));
            run.errors += usize::from(place.severity == RunSeverity::Error);
            run.places.push(place);
        }
    }

    /// The places the run whose buffer is `id` named, in order; none for another buffer.
    pub fn run_places(&self, id: BufferId) -> &[RunPlace] {
        (self.runs.kept.iter())
            .find(|run| run.buffer == id)
            .map_or(&[], |run| &run.places)
    }

    /// Which run writes in the buffer `id`, of all that began: another once the command runs
    /// again there, when the numbers of the places before mean others.
    pub fn run_number(&self, id: BufferId) -> Option<u64> {
        let run = self.runs.kept.iter().find(|run| run.buffer == id)?;
        Some(run.number)
    }

    /// The place gone to last in the run whose buffer is `id`, by its number in
    /// [`Editor::run_places`].
    pub fn run_at(&self, id: BufferId) -> Option<usize> {
        self.runs.kept.iter().find(|run| run.buffer == id)?.at
    }

    /// Notes that the person goes to `place` of the run whose buffer is `id`: `next-error` goes
    /// on from it, and the windows that show the buffer show it, as those of its failed tests do.
    pub fn go_to_run_place(&mut self, id: BufferId, place: usize) {
        let Some(run) = self.runs.kept.iter_mut().find(|run| run.buffer == id) else {
            return;
        };
        let Some(named) = run.places.get(place) else {
            return;
        };
        run.at = Some(place);
        let start = named.range.as_ref().map(|range| range.start);
        self.go_to_failure_of(id, place);
        let Some(start) = start else {
            return;
        };
        for index in 0..self.windows.len() {
            if self.windows[index].buffer() == id {
                let window = self.windows[index].id();
                let left = self.leaves_output(window);
                self.windows[index].selections = SelectionSet::new(start);
                self.in_other_window(index, |editor| editor.follow_jump_at(index, false));
                self.note_put(id, index, left);
            }
        }
    }

    /// The place at `offset` of the run's buffer `id`, else the first one of its line.
    pub fn run_place_at(&self, id: BufferId, offset: usize) -> Option<usize> {
        let text = self.buffer(id)?.text();
        let row = text.offset_to_point(offset.min(text.len())).row;
        let line = text.line_start(row)..=text.line_end(row);
        let of_line = |place: &RunPlace| {
            (place.range.as_ref()).is_some_and(|range| line.contains(&range.start))
        };
        let places = self.run_places(id);
        let over =
            |place: &RunPlace| (place.range.as_ref()).is_some_and(|range| range.contains(&offset));
        (places.iter().position(over)).or_else(|| places.iter().position(of_line))
    }

    /// Where the nearest line after the one at `offset` in the run's buffer `id` that names a
    /// place names it, or before it.
    pub fn run_place_near(&self, id: BufferId, offset: usize, forward: bool) -> Option<usize> {
        let text = self.buffer(id)?.text();
        let row = text.offset_to_point(offset.min(text.len())).row;
        let (start, end) = (text.line_start(row), text.line_end(row));
        let mut starts = (self.run_places(id).iter())
            .filter_map(|place| place.range.as_ref())
            .map(|range| range.start);
        if forward {
            return starts.find(|at| *at > end);
        }
        let last = starts.rfind(|at| *at < start)?;
        let line = text.line_start(text.offset_to_point(last).row);
        (self.run_places(id).iter())
            .filter_map(|place| Some(place.range.as_ref()?.start))
            .find(|at| *at >= line)
    }

    /// Selects a window for a file that a run's place opens in, if the selected one shows a run
    /// and another may: the one used last that shows none, as Emacs leaves its compilation
    /// buffer in view.
    pub fn leave_run_window(&mut self) {
        let runs = |editor: &Self, id| {
            (editor.window_by_id(id))
                .and_then(|window| editor.buffer(window.buffer()))
                .is_some_and(|buffer| matches!(buffer.mode(), Mode::Run | Mode::Tests))
        };
        let here = self.tiled_id();
        if !runs(self, here) {
            return;
        }
        let other = (self.recent.iter().copied())
            .find(|id| *id != here && self.pop_up_takes(*id) && !runs(self, *id));
        if let Some(other) = other {
            self.select_window(other);
        }
    }
}

#[cfg(test)]
mod tests;
