//! Runs of a project's builds and tests in the app (ADR 0361): starting what `compile` and
//! `recompile` ask, one a root, stopping it, and going to the places its output names.
//!
//! Must not depend on: how a frame is drawn, or how a process starts: a run is one of
//! `shell_command`'s commands, on its thread, and ends as an `M-&` does.
//!
//! - One run goes on for a root, and at most [`MAX_RUNS`] in all. The same command again stops the
//!   one before, and starts once that has ended; another asks first.
//! - The root's unsaved files are asked about before it starts (`runs/unsaved.rs`).
//! - `next-error` and `previous-error` go to errors alone, past those whose file is not a regular
//!   one under the root, links followed: the output is a program's, so it may name anything. What
//!   the person opens in the run's buffer may lie elsewhere too, as with `C-x C-f`, which is said.
//! - A run that failed leads `M-g n` and `M-g p` (`Editor::leading_run`), unless none of its errors
//!   is in the project. One the person stopped does not.
//! - A path is looked for on a thread of its own (`runs/look.rs`, `runs/places.rs`), only when it
//!   is asked for. It opens only while the window the command ran in still shows what it showed,
//!   and only the newest look's answer counts. Several files of one name are offered
//!   (`runs/choose.rs`), never guessed among.
//! - A place goes to the line that its own is now, after edits (`runs/moved.rs`), or is said to be
//!   in a file that changed since the run.
//! - A command that the project's own files offer (`runs/offered.rs`) runs with no shell, only in a
//!   project that is trusted then.
//! - A command that runs tests (`runs/testing.rs`) is such a one. Its output is read for how they did
//!   (`runs/results.rs`), which the end says (`runs/ended.rs`).
//! - A run of tests that ended shows how they did in place of its output (`runs/shown.rs`), as
//!   text that `runs/view.rs` makes.
//! - A save of the person's may run a project's last tests again, once they turned that on (`runs/on_save.rs`).
//! - `oso-restart` hands over the commands that ran, and no output (`runs/carried.rs`).
//! - `run-list-errors` lists the errors and warnings of the project's files (`runs/list.rs`).
//! - The headers say how long a run has gone on (`runs/clock.rs`), and that it failed until its
//!   output was looked at.
//! - The calls that led to one failure are one error: `next-error` goes to the call nearest the
//!   failure whose file is in the project.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::time::{Instant, SystemTime};

use oso_core::buffer::BufferId;
use oso_core::editor::{RunRequest, RunState, RunText};
use oso_core::minibuffer::PromptId;
use oso_core::window::WindowId;

use super::shell_command::run::{Control, What};
use super::shell_command::text::{End, async_end_line, async_end_said};
use super::shell_command::{Job, Run, shows_output};
use super::{App, UserEvent};
use crate::commands::runs::{COMPILE, REPLACE};

pub(in crate::app) mod built;
mod carried;
mod choose;
pub(in crate::app) mod clock;
mod cmake;
mod dart;
mod debugged;
mod ended;
pub(in crate::app) mod gradle;
pub(super) mod haskell;
mod jvm;
mod list;
mod look;
mod maven;
mod moved;
mod named;
mod node;
mod ocaml;
mod offered;
mod on_save;
mod own;
mod places;
pub(super) mod program;
mod python;
pub(super) mod read;
mod recipe_at;
pub(super) mod results;
mod ruby;
mod send;
mod shown;
mod swift;
mod test_command;
mod testing;
mod unsaved;
mod view;
mod visit;

pub(super) use built::Built;
use choose::Choosing;
pub(super) use clock::LastWrote;
pub(super) use debugged::{TestLine, Tested, TestsOf};
use ended::{counted, failures, is_no_good, is_notice, tested};
use list::Listing;
pub(crate) use list::RunListed;
use moved::At;
pub(crate) use offered::RowsRead;
use offered::{Offered, Ran, Row};
pub(super) use offered::{Step, bytes_of};
pub(super) use on_save::NotTested;
pub(super) use own::entry as own_entry;
use places::Want;
pub(crate) use results::Results;
use shown::AtFailure;
pub(crate) use shown::LineFound;
pub(crate) use testing::TestFound;
use testing::Testing;
use unsaved::Held;

/// The most runs that go on at once.
const MAX_RUNS: usize = 4;
/// What another command asks while one runs for the root, as Emacs's `compile` does.
const STOP_IT: &str = "A run goes on here.  Stop it?";

/// What is said of a command from a project's files once the person trusts the project no more.
const NOT_TRUSTED: &str = "Not run: this project is not trusted; M-x trust-project";

/// The runs' state in the app, beside `shell_command`'s, which has those that go on.
#[derive(Default)]
pub(super) struct Runs {
    /// What waits for its question's answer.
    waiting: Option<(Asked, PromptId)>,
    /// What waits for its root's unsaved files.
    held: Vec<Held>,
    looks: Arc<AtomicUsize>,
    /// Which look is the newest.
    newest: Arc<AtomicU64>,
    /// The files offered for a name that several have, while the person chooses.
    choosing: Option<Choosing>,
    /// The list of a run's errors opened last.
    listing: Option<Listing>,
    /// The file picked for a name with no directory, by its root.
    picked: HashMap<PathBuf, HashMap<String, PathBuf>>,
    /// What a project's files offered in the prompt opened last.
    offered: Offered,
    /// Which of the commands that ran were rows of the project's files.
    ran: Ran,
    testing: Testing,
    sending: send::Sending,
    /// The test that the cursor was at last in the view of those that failed.
    at_failure: Option<AtFailure>,
}

/// A command to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    root: PathBuf,
    directory: PathBuf,
    command: String,
    secret: bool,
    /// The row of the project's files that it is: a program that runs with no shell, and only
    /// while the project is trusted.
    row: Option<Row>,
    /// The start of a debugging session that it is the build of (ADR 0371).
    debug: Option<u64>,
}

impl Asked {
    /// The command `row`, which oso made from the files of the project at `root`.
    fn of_row(root: PathBuf, row: Row) -> Self {
        Self {
            directory: row.directory(&root),
            command: row.text.clone(),
            root,
            secret: false,
            row: Some(row),
            debug: None,
        }
    }

    /// Whether it runs tests, and is not the build of a debugging session.
    fn is_tests(&self) -> bool {
        self.debug.is_none() && self.row.as_ref().is_some_and(Row::is_tests)
    }
}

/// What `shell_command` keeps of a run that goes on.
pub(super) struct Compiling {
    asked: Asked,
    started: Instant,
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
    /// Where the place is now in each of the files found.
    lines: Vec<At>,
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
                    row,
                } => {
                    let root = self.editor.run_root(buffer);
                    let base = if here {
                        self.editor.process_directory(buffer)
                    } else {
                        root.clone()
                    };
                    // The answer's text is the person's own command, whatever it reads.
                    let test = self.runs.testing.taken(&command);
                    let row = row.then(|| test.or_else(|| self.row_picked(&root, &command)));
                    let row = row.flatten();
                    self.compile(Asked {
                        directory: row
                            .as_ref()
                            .map_or(base.clone(), |row| row.directory(&base)),
                        root,
                        command,
                        secret,
                        row,
                        debug: None,
                    });
                }
                RunRequest::Test {
                    buffer,
                    which,
                    show,
                } => self.find_what_runs(buffer, which, show),
                RunRequest::Offer { prompt, .. } if self.shows_test_command(prompt) => {}
                RunRequest::Offer { buffer, prompt } => {
                    let root = self.editor.run_root(buffer);
                    let from = self.editor.process_directory(buffer);
                    self.offer_commands(prompt, root, from);
                }
                RunRequest::Again { buffer, edit } => self.compile_again(buffer, edit),
                RunRequest::Replace => {
                    if let Some((asked, _)) = self.runs.waiting.take() {
                        self.run_with_files(asked);
                    }
                }
                RunRequest::Unsaved { save } => self.unsaved_answered(save),
                RunRequest::OnSave { buffer, on } => self.turn_on_save(buffer, on),
                RunRequest::Kill { buffer } => self.kill_run(buffer),
                RunRequest::List { buffer } => self.list_errors(buffer),
                RunRequest::Listed => self.go_to_listed(),
                RunRequest::Pick(picked) => self.run_file_picked(&picked),
                RunRequest::Send { buffer, whole } => self.ask_send(buffer, whole),
                RunRequest::SendTo(session) => self.send_picked(&session),
                RunRequest::Show { buffer } => match self.last_run(buffer) {
                    Some(run) => self.show_run(run),
                    None => self.no_run(),
                },
                RunRequest::Turn { window } => self.turn_run(window),
                RunRequest::Step { buffer, count } => self.step_errors(buffer, count),
                RunRequest::First { buffer } => self.first_error(buffer),
                RunRequest::Visit { run, place, again } => {
                    let want = if again { Want::Again } else { Want::This };
                    self.look_for_place(run, vec![vec![place]], want)
                }
            }
            self.request_redraw();
        }
        self.drop_run_prompts(answered);
        self.step_held();
        self.follow_failure();
    }

    /// Lets go of what waited for a question or a prompt that closed with no answer; the question about another
    /// run was `answered` if so.
    fn drop_run_prompts(&mut self, answered: bool) {
        // `n`, or `C-g`.
        if !answered
            && let Some((_, question)) = &self.runs.waiting
            && !self.is_open(*question)
        {
            self.runs.waiting = None;
        }
        self.drop_test_command();
        self.drop_send();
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
            None | Some(true) => self.run_with_files(asked),
            Some(false) => match self.editor.ask(STOP_IT, REPLACE) {
                Ok(question) => self.runs.waiting = Some((asked, question)),
                Err(e) => self.editor.echo(e.to_string()),
            },
        }
    }

    /// Stops the run of `asked`'s root, and runs `asked` once it has ended.
    fn replace_run(&mut self, asked: Asked) {
        if let Some(start) = asked.only_files() {
            return self.debug_files_saved(start);
        }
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
    pub(super) fn start_compile(&mut self, asked: Asked) {
        let going = (self.shells.runs.iter()).filter(|run| run.compiling.is_some());
        if going.count() >= MAX_RUNS {
            return self.editor.echo(format!("{MAX_RUNS} runs go on"));
        }
        if (asked.debug).is_some_and(|start| !self.debug_build_begins(&asked, start)) {
            return;
        }
        let what = match &asked.row {
            None => What::Shell(asked.command.clone()),
            Some(row) => {
                let Some(trust) = self.run_trust(&asked.root) else {
                    return self.editor.echo(NOT_TRUSTED);
                };
                What::Named {
                    program: row.program.clone(),
                    trusted: self.trusted_roots(),
                    words: row.words.clone(),
                    tests: row.tests.clone(),
                    builds: row.builds.clone(),
                    then: row.then.clone().map(Box::new),
                    trust,
                }
            }
        };
        let project = self.editor.is_project_root(&asked.root);
        let job = Job {
            what,
            directory: asked.directory.clone(),
            project: project.then(|| asked.root.clone()),
            said: asked.command.clone(),
            compiling: Some(Compiling {
                asked: asked.clone(),
                started: Instant::now(),
                stopping: false,
                then: None,
            }),
        };
        let Asked {
            root,
            directory,
            command,
            secret,
            row,
            debug,
        } = &asked;
        let output = (self.editor).begin_run(root, directory, command, *secret);
        let kept = self.editor.run_commands(root);
        self.runs.ran.note(root, command, row.as_ref(), kept);
        if let Some(row) = row {
            self.runs.testing.ran(root, row);
        }
        let head = RunText {
            text: format!("$ {}\n", command.trim_end()),
            ..RunText::default()
        };
        self.editor.append_run_text(output, head);
        self.leave_view(output);
        if self.start_compiling(job, output) {
            if debug.is_some() {
                // A debugger's build never takes the window with the code (ADR 0371). With no room beside it, its headers say how
                // it goes.
                let _ = self.editor.display_buffer_beside(output, shows_output);
            } else {
                self.show_output(output);
            }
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
            row: self.runs.ran.of(&root, command).cloned(),
            debug: None,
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
        let held = self.let_held_go(&root);
        let Some(run) = self.run_of(&root) else {
            return self.editor.echo(if held {
                "The run that waited for its files is stopped"
            } else {
                "No run goes on here"
            });
        };
        let again = (run.compiling.as_mut()).is_some_and(|compiling| {
            compiling.then = None;
            std::mem::replace(&mut compiling.stopping, true)
        });
        run.send(if again { Control::Kill } else { Control::Stop });
    }

    /// `run` ended as `end`, having written `text` since its last piece: says so, and starts what
    /// waited for it.
    pub(super) fn compile_ended(
        &mut self,
        run: &Run,
        of: Compiling,
        end: &End,
        (mut text, results, built): (RunText, Option<Results>, &[Built]),
    ) {
        if !text.text.is_empty() && !text.text.ends_with('\n') {
            text.text.push('\n');
        }
        let one = of.asked.row.as_ref().and_then(|row| row.one.as_deref());
        let results = results.map(|results| results.of_one(one));
        let tested = results.as_ref().and_then(|results| tested(results, end));
        // The usual end line tells of a good end only.
        let no_good = (results.as_ref()).is_some_and(|results| is_no_good(results, end));
        if let Some(said) = tested.as_ref().filter(|_| no_good) {
            text.text.push_str(said);
            text.text.push('\n');
        }
        let line = async_end_line(end);
        text.text.push_str(&line);
        self.editor.append_run_text(run.buffer, text);
        self.editor.run_told(run.buffer, SystemTime::now());
        let failed = match end {
            End::Code(code) => *code != 0 || no_good,
            End::Signal(_) => true,
            End::Stopped | End::Cut | End::Failed(_) => false,
        };
        self.editor.end_run(run.buffer, failed);
        let errors = failures(self.editor.run_places(run.buffer)).len();
        let state = failed.then_some(match &results {
            Some(results) if tested.is_some() && results.failed > 0 => RunState::TestsFailed {
                failed: results.failed,
            },
            _ => RunState::Failed { errors },
        });
        self.editor.set_run_state(run.buffer, state);
        let passed = matches!(end, End::Code(0)) && !no_good;
        self.note_ended(run.buffer, (end, passed), of.started.elapsed(), line);
        let not_debugged = (of.asked.debug)
            .and_then(|start| self.debug_build_ended(start, passed.then_some(built)).err());
        // A buffer the person killed ends its run, and what was to follow it.
        if let Some(then) = &of.then
            && self.editor.buffer(run.buffer).is_some()
        {
            return self.start_compile(then.clone());
        }
        if let Some(results) = results.filter(|_| tested.is_some()) {
            self.show_tested(run.buffer, &of, &results);
        }
        if let Some(why) = not_debugged {
            return self.editor.echo_withheld_text(why);
        }
        let said = tested.unwrap_or_else(|| {
            async_end_said(&run.said, end) + &counted(self.editor.run_places(run.buffer))
        });
        if is_notice(end) {
            self.editor.notice_withheld_text(said);
        } else {
            self.editor.echo_withheld_text(said);
        }
    }
}

#[cfg(all(test, unix))]
#[path = "runs/tests.rs"]
mod tests;
