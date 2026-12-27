//! Runs of a project's builds and tests in the app (ADR 0361): starting what `compile` and
//! `recompile` ask, one a root, stopping it, and going to the places its output names.
//!
//! Must not depend on: how a frame is drawn, or how a process starts: a run is one of
//! `shell_command`'s commands, on its thread, and ends as an `M-&` does.
//!
//! - One run goes on for a root, and at most [`MAX_RUNS`] in all. The same command again stops the
//!   one before, and starts once that has ended; another asks first.
//! - `next-error` and `previous-error` go to errors alone, past those whose file is not a regular
//!   one under the root, links followed: the output is a program's, so it may name anything. What
//!   the person opens in the run's buffer may lie elsewhere too, as with `C-x C-f`, which is said.
//! - A run that failed leads `M-g n` and `M-g p` (`Editor::leading_run`), unless none of its errors
//!   is in the project. One the person stopped does not.
//! - A path is looked for on a thread of its own, `oso-run-place` (`runs/places.rs`), only when it
//!   is asked for. It opens only while the window the command ran in still shows what it showed,
//!   and only the newest look's answer counts. Several files of one name are offered
//!   (`runs/choose.rs`), never guessed among.
//! - `run-list-errors` lists the errors and warnings of the project's files (`runs/list.rs`).
//! - The calls that led to one failure are one error: `next-error` goes to the call nearest the
//!   failure whose file is in the project.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use oso_core::buffer::BufferId;
use oso_core::editor::{RunRequest, RunSeverity, RunText, VisitColumn};
use oso_core::minibuffer::PromptId;
use oso_core::window::WindowId;

use super::shell_command::run::{Control, What};
use super::shell_command::text::{End, async_end_line, async_end_said};
use super::shell_command::{Job, Run};
use super::{App, UserEvent};
use crate::commands::runs::{COMPILE, REPLACE};

mod choose;
mod list;
mod places;
pub(super) mod read;

use choose::Choosing;
use list::Listing;
pub(crate) use list::RunListed;
use places::{Base, Named, Want};

/// The most runs that go on at once.
const MAX_RUNS: usize = 4;
/// The most looks for a place that run at once: one that a hung disk holds is not waited for.
const MAX_LOOKS: usize = 4;
/// What another command asks while one runs for the root, as Emacs's `compile` does.
const STOP_IT: &str = "A run goes on here.  Stop it?";

/// The runs' state in the app, beside `shell_command`'s, which has those that go on.
#[derive(Default)]
pub(super) struct Runs {
    /// What waits for its question's answer.
    waiting: Option<(Asked, PromptId)>,
    looks: Arc<AtomicUsize>,
    /// Which look is the newest.
    newest: Arc<AtomicU64>,
    /// The files offered for a name that several have, while the person chooses.
    choosing: Option<Choosing>,
    /// The list of a run's errors opened last.
    listing: Option<Listing>,
    /// The file picked for a name with no directory, by its root.
    picked: HashMap<PathBuf, HashMap<String, PathBuf>>,
}

/// A command to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    root: PathBuf,
    directory: PathBuf,
    command: String,
    secret: bool,
}

/// What `shell_command` keeps of a run that goes on.
pub(super) struct Compiling {
    asked: Asked,
    /// Whether it was asked to stop.
    stopping: bool,
    /// What runs once it has ended.
    then: Option<Asked>,
}

/// What a look for a place found, and for which window and place.
#[derive(Debug)]
pub(crate) struct Looked {
    window: WindowId,
    shown: BufferId,
    run: BufferId,
    /// Which run wrote there as the look began: its places' numbers mean nothing in another.
    number: Option<u64>,
    want: Want,
    /// Which look it was, and how many keys had come as it began.
    look: u64,
    received: u64,
    found: Option<places::Found>,
}

impl App {
    /// Carries out what commands asked of runs.
    pub(super) fn sync_compiles(&mut self) {
        let requests = self.editor.take_run_requests();
        let answered = requests.contains(&RunRequest::Replace);
        for request in requests {
            match request {
                RunRequest::Compile {
                    buffer,
                    command,
                    here,
                    secret,
                } => {
                    let root = self.editor.run_root(buffer);
                    let directory = if here {
                        self.editor.process_directory(buffer)
                    } else {
                        root.clone()
                    };
                    self.compile(Asked {
                        root,
                        directory,
                        command,
                        secret,
                    });
                }
                RunRequest::Again { buffer, edit } => self.compile_again(buffer, edit),
                RunRequest::Replace => {
                    if let Some((asked, _)) = self.runs.waiting.take() {
                        self.replace_run(asked);
                    }
                }
                RunRequest::Kill { buffer } => self.kill_run(buffer),
                RunRequest::List { buffer } => self.list_errors(buffer),
                RunRequest::Listed => self.go_to_listed(),
                RunRequest::Pick(picked) => self.run_file_picked(&picked),
                RunRequest::Show { buffer } => match self.last_run(buffer) {
                    Some(run) => self.show_output(run),
                    None => self.no_run(),
                },
                RunRequest::Step { buffer, count } => self.step_errors(buffer, count),
                RunRequest::First { buffer } => self.first_error(buffer),
                RunRequest::Visit { run, place } => {
                    self.look_for_place(run, vec![vec![place]], Want::This)
                }
            }
            self.request_redraw();
        }
        // `n`, or `C-g`, closed the question with no answer.
        if !answered
            && let Some((_, question)) = &self.runs.waiting
            && !self.editor.prompts().iter().any(|p| p.id() == *question)
        {
            self.runs.waiting = None;
        }
    }

    /// The buffer of the run that goes on for `root`, and what is kept of it.
    fn run_of(&mut self, root: &Path) -> Option<&mut Run> {
        (self.shells.runs.iter_mut())
            .find(|run| (run.compiling.as_ref()).is_some_and(|of| of.asked.root == root))
    }

    /// The last run of the root of `buffer`, else the one started last.
    fn last_run(&self, buffer: BufferId) -> Option<BufferId> {
        self.editor.run_for(buffer)
    }

    fn no_run(&mut self) {
        self.editor
            .echo("Nothing was run yet: C-c c c runs a command");
    }

    /// Runs `asked`, once the run of its root has ended if it is the same, or asks to stop another.
    fn compile(&mut self, asked: Asked) {
        let same = |of: &Compiling| of.asked == asked || of.stopping;
        match self
            .run_of(&asked.root)
            .map(|run| run.compiling.as_ref().is_some_and(same))
        {
            None => self.start_compile(asked),
            Some(true) => self.replace_run(asked),
            Some(false) => match self.editor.ask(STOP_IT, REPLACE) {
                Ok(question) => self.runs.waiting = Some((asked, question)),
                Err(e) => self.editor.echo(e.to_string()),
            },
        }
    }

    /// Stops the run of `asked`'s root, and runs `asked` once it has ended.
    fn replace_run(&mut self, asked: Asked) {
        let Some(run) = self.run_of(&asked.root) else {
            return self.start_compile(asked);
        };
        run.send(Control::Stop);
        if let Some(compiling) = &mut run.compiling {
            compiling.stopping = true;
            compiling.then = Some(asked);
        }
    }

    /// Starts `asked` in its root's buffer, and shows it beside.
    fn start_compile(&mut self, asked: Asked) {
        let going = self
            .shells
            .runs
            .iter()
            .filter(|run| run.compiling.is_some());
        if going.count() >= MAX_RUNS {
            return self.editor.echo(format!("{MAX_RUNS} runs go on"));
        }
        let project = self.editor.is_project_root(&asked.root);
        let job = Job {
            what: What::Shell(asked.command.clone()),
            directory: asked.directory.clone(),
            project: project.then(|| asked.root.clone()),
            said: asked.command.clone(),
            compiling: Some(Compiling {
                asked: asked.clone(),
                stopping: false,
                then: None,
            }),
        };
        let Asked {
            root,
            directory,
            command,
            secret,
        } = &asked;
        let output = (self.editor).begin_run(root, directory, command, *secret);
        let head = RunText {
            text: format!("$ {}\n", command.trim_end()),
            ..RunText::default()
        };
        self.editor.append_run_text(output, head);
        if self.start_compiling(job, output) {
            self.show_output(output);
        }
        self.request_redraw();
    }

    /// `recompile`: the last command of `buffer`'s root again, where it ran, or with `edit` read in
    /// `compile`'s prompt first.
    fn compile_again(&mut self, buffer: BufferId, edit: bool) {
        let root = self.editor.run_root(buffer);
        let last = (self.editor.run_command(&root)).map(|(directory, command, secret)| Asked {
            directory: directory.to_path_buf(),
            command: command.to_owned(),
            secret,
            root: root.clone(),
        });
        match last {
            Some(asked) if !edit => self.compile(asked),
            // With none yet, `recompile` asks for one, as Emacs's does.
            last => {
                let Some(prompt) = self.open_host_prompt(COMPILE) else {
                    return;
                };
                match last {
                    Some(asked) if asked.secret => {
                        (self.editor).fill_prompt_with_secret(prompt, asked.command);
                    }
                    Some(asked) => self.editor.fill_prompt(prompt, asked.command),
                    None => {}
                }
            }
        }
    }

    /// `kill-compilation`: stops the run of `buffer`'s root, and at a second, kills it.
    fn kill_run(&mut self, buffer: BufferId) {
        let root = self.editor.run_root(buffer);
        let Some(run) = self.run_of(&root) else {
            return self.editor.echo("No run goes on here");
        };
        let again = (run.compiling.as_mut()).is_some_and(|compiling| {
            compiling.then = None;
            std::mem::replace(&mut compiling.stopping, true)
        });
        run.send(if again { Control::Kill } else { Control::Stop });
    }

    /// `run` ended as `end`, having written `text` since its last piece: says so, and starts what
    /// waited for it.
    pub(super) fn compile_ended(&mut self, run: &Run, of: Compiling, end: &End, mut text: RunText) {
        if !text.text.is_empty() && !text.text.ends_with('\n') {
            text.text.push('\n');
        }
        text.text.push_str(&async_end_line(end));
        self.editor.append_run_text(run.buffer, text);
        let failed = match end {
            End::Code(code) => *code != 0,
            End::Signal(_) => true,
            End::Stopped | End::Cut | End::Failed(_) => false,
        };
        self.editor.end_run(run.buffer, failed);
        // A buffer the person killed ends its run, and what was to follow it.
        if let Some(then) = of.then
            && self.editor.buffer(run.buffer).is_some()
        {
            return self.start_compile(then);
        }
        let mut said = async_end_said(&run.said, end);
        said.push_str(&counted(self.editor.run_places(run.buffer)));
        self.editor.echo_withheld_text(said);
    }

    /// `next-error`, or back: `count` errors on in the run that `buffer` goes by.
    fn step_errors(&mut self, buffer: BufferId, count: isize) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let at = self.editor.run_at(run);
        let mut errors = self.errors(run);
        if errors.is_empty() {
            return self.no_errors(run);
        }
        let forward = count >= 0;
        match (at, forward) {
            (Some(at), true) => errors.retain(|calls| calls.iter().all(|call| *call > at)),
            (Some(at), false) => errors.retain(|calls| calls.iter().all(|call| *call < at)),
            (None, true) => {}
            (None, false) => errors.clear(),
        }
        if !forward {
            errors.reverse();
        }
        match count.unsigned_abs() {
            0 => {}
            count => self.look_for_place(run, errors, Want::Error { forward, count }),
        }
    }

    fn first_error(&mut self, buffer: BufferId) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let errors = self.errors(run);
        if errors.is_empty() {
            return self.no_errors(run);
        }
        let want = Want::Error {
            forward: true,
            count: 1,
        };
        self.look_for_place(run, errors, want);
    }

    /// The errors of the run in `run`, each the places it may be gone to at.
    fn errors(&self, run: BufferId) -> Vec<Vec<usize>> {
        failures(self.editor.run_places(run))
    }

    fn no_errors(&mut self, run: BufferId) {
        let going = self.shells.runs.iter().any(|of| of.buffer == run);
        self.editor.echo(if going {
            "The run named no error yet"
        } else {
            "The last run named no error"
        });
    }

    /// Looks for the files of `places` of the run in `run`, in order, each the places that one
    /// error may be gone to at, on a thread.
    fn look_for_place(&mut self, run: BufferId, places: Vec<Vec<usize>>, want: Want) {
        if places.is_empty() {
            return self.editor.echo(want.none());
        }
        let Some((named, base)) = self.look_from(run, places) else {
            return;
        };
        let window = self.editor.window();
        let (window, shown) = (window.id(), window.buffer());
        let received = self.dispatcher.received();
        let number = self.editor.run_number(run);
        self.look_on_thread(move |look, stopped| {
            let found = places::find(&named, &base, want, stopped);
            UserEvent::RunPlace(Looked {
                window,
                shown,
                run,
                number,
                want,
                look,
                received,
                found,
            })
        });
    }

    /// `places` of the run in `run`, each group what one error may be gone to at, as a look wants
    /// them, and where it looks.
    fn look_from(&self, run: BufferId, places: Vec<Vec<usize>>) -> Option<(Vec<Vec<Named>>, Base)> {
        let root = self.editor.run_root(run);
        let directory = self.editor.run_command(&root)?.0.to_path_buf();
        let kept = self.editor.run_places(run);
        let named = |place: usize| {
            let of = kept.get(place)?;
            Some(Named {
                place,
                path: of.path.clone(),
                directory: of.directory.clone(),
            })
        };
        let named = (places.into_iter())
            .map(|calls| calls.into_iter().filter_map(named).collect())
            .collect();
        let base = Base {
            picked: self.runs.picked.get(&root).cloned().unwrap_or_default(),
            home: self.editor.home().map(Path::to_path_buf),
            root,
            directory,
        };
        Some((named, base))
    }

    /// Runs `job` on a thread, with its number and what says that a newer look came, and sends
    /// what it gives. Its number, unless it could not start, which the echo area says.
    fn look_on_thread(
        &mut self,
        job: impl FnOnce(u64, &dyn Fn() -> bool) -> UserEvent + Send + 'static,
    ) -> Option<u64> {
        let running = Arc::clone(&self.runs.looks);
        if running.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            running.fetch_sub(1, Ordering::AcqRel);
            (self.editor).echo("Still looking for the files asked before; not looked for");
            return None;
        }
        let waker = self.waker.clone();
        let held = Arc::clone(&running);
        let newest = Arc::clone(&self.runs.newest);
        let look = newest.fetch_add(1, Ordering::AcqRel) + 1;
        let spawned = std::thread::Builder::new()
            .name("oso-run-place".into())
            .spawn(move || {
                let event = job(look, &|| newest.load(Ordering::Acquire) != look);
                held.fetch_sub(1, Ordering::AcqRel);
                let _ = waker.send(event);
            });
        if let Err(e) = spawned {
            running.fetch_sub(1, Ordering::AcqRel);
            self.editor
                .error(format!("The place could not be looked for: {e}"));
            return None;
        }
        Some(look)
    }

    /// Goes to the place a look found, if the person is where they asked from and the run did not
    /// start again since.
    pub(super) fn run_place_looked(&mut self, looked: Looked) {
        let here = self.editor.window();
        if here.id() != looked.window
            || here.buffer() != looked.shown
            || looked.look != self.runs.newest.load(Ordering::Acquire)
        {
            return;
        }
        self.request_redraw();
        if self.ran_again(looked.run, looked.number) {
            return;
        }
        let Some(found) = &looked.found else {
            let first = Want::Error {
                forward: true,
                count: 1,
            };
            if looked.want == first && self.editor.run_at(looked.run).is_none() {
                self.editor.let_run_go(looked.run);
            }
            return self.editor.echo(looked.want.none());
        };
        match found.paths.as_slice() {
            [] => {}
            [path] => {
                let path = path.clone();
                self.go_to_place(&looked, path);
            }
            _ => self.offer_files(looked),
        }
    }

    /// Whether another run than `number` writes in `run` now, which the echo area says.
    fn ran_again(&mut self, run: BufferId, number: Option<u64>) -> bool {
        let again = self.editor.run_number(run) != number;
        if again {
            self.editor.echo("The run started again; ask again");
        }
        again
    }

    /// Goes to the place that `looked` found, in the file at `path`, unless its run started
    /// again since, as it may while a prompt is open.
    fn go_to_place(&mut self, looked: &Looked, path: PathBuf) {
        if self.ran_again(looked.run, looked.number) {
            return;
        }
        let Some(found) = &looked.found else {
            return;
        };
        let place = (self.editor.run_places(looked.run).get(found.place))
            .filter(|place| place.path == found.named)
            .map(|place| (place.line, place.column));
        let Some((line, column)) = place else {
            return;
        };
        self.editor.go_to_run_place(looked.run, found.place);
        if found.outside {
            self.editor.echo("This file is outside the run's project");
        } else if matches!(looked.want, Want::Error { .. }) {
            let errors = self.errors(looked.run);
            let nth = errors.partition_point(|calls| calls.iter().any(|call| *call <= found.place));
            self.editor.echo(format!("Error {nth} of {}", errors.len()));
        }
        self.editor.leave_run_window();
        let column = VisitColumn::Chars(column.unwrap_or(1) - 1);
        // `M-,` goes back to where the person was.
        (self.editor).xref_visit(path, oso_core::load::UNASKED, line, column);
        self.serve_files();
    }
}

/// The errors among `places`, by their numbers there, each the places it may be gone to at, the
/// best first: the calls that led to one failure, from the one that failed.
fn failures(places: &[oso_core::editor::RunPlace]) -> Vec<Vec<usize>> {
    let mut failures: Vec<Vec<usize>> = Vec::new();
    let mut of = None;
    for (index, place) in places.iter().enumerate() {
        if place.severity != RunSeverity::Error {
            continue;
        }
        match failures.last_mut() {
            Some(calls) if place.trace.is_some() && place.trace == of => {
                if place.trace.is_some_and(|trace| trace.last) {
                    calls.insert(0, index);
                } else {
                    calls.push(index);
                }
            }
            _ => failures.push(vec![index]),
        }
        of = place.trace;
    }
    failures
}

/// How many errors and warnings a run named, as the echo area says after how it ended.
fn counted(places: &[oso_core::editor::RunPlace]) -> String {
    let of = |severity, one: &str| {
        let count = match severity {
            RunSeverity::Error => failures(places).len(),
            _ => places.iter().filter(|p| p.severity == severity).count(),
        };
        match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {one}s")),
        }
    };
    let said = [
        of(RunSeverity::Error, "error"),
        of(RunSeverity::Warning, "warning"),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    if said.is_empty() {
        return String::new();
    }
    format!(" {}", said.join(", "))
}

#[cfg(all(test, unix))]
#[path = "runs/tests.rs"]
mod tests;
