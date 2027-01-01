//! The way to a debugging session (ADR 0371): the program the person named, the session it takes the place
//! of, the build before it, and whether that build made it, each waited for.
//!
//! Must not depend on: processes or the file system: `runs` runs the build, `look` looks at the disk on a
//! thread, and `rust` asks for the toolchain there.
//!
//! - The open files' texts are kept, and then looked at on the disk with the program, right before the
//!   build's process starts, and looked at again once it ended.
//! - For a `cargo run` oso runs the build itself, and cargo tells the program (`cargo`). For a `go run` it does
//!   too, and tells Go where to put the program (`go`, `place`). Nothing builds a Python program: only its files are
//!   saved first. For a `uv run` or a `poetry run` the tool runs in a build's place: it makes the environment ready and
//!   says its Python (`tool`).
//! - The program starts only if the build passed.
//! - The texts are used only if that build made the program (`made`), as cargo says of its own, or the
//!   person says that it was built from the files as they are. Else no breakpoint is sent.
//! - A question left with `C-g` gives the start up. One start waits at a time: another takes its place.

use std::path::Path;

use oso_core::buffer::{BufferId, DiskState};
use oso_core::editor::{BuiltFile, ClosedFile};
use oso_core::minibuffer::PromptId;

use super::cargo;
use super::chosen::{Chosen, Settings};
use super::line::Line;
use super::look::{self, By, Looked, Wanted};
use super::made::NoBuild;
use super::program::{Named, Program};
use super::rust::Formatters;
use super::tool::ToolRun;
use super::{Done, MAX_SESSIONS};
use crate::app::App;
use crate::app::runs::{Asked, Built, TestLine};
use crate::commands::debug::{BUILD, MADE, MADE_ANSWERS, REPLACE};
use crate::git::TrustedRoot;

/// A program that waits to be started.
pub(super) struct Starting {
    number: u64,
    pub(super) trust: TrustedRoot,
    /// The program, or `None` until it is built, if oso builds it.
    named: Option<Named>,
    /// What oso builds itself, if the line says so.
    line: Line,
    /// The test at the cursor whose line that is.
    test: Option<TestLine>,
    /// Whether the program was compiled in this start's build, once that is known.
    compiled: Option<bool>,
    stage: Stage,
}

/// What a start waits for.
enum Stage {
    /// The answer to whether to end the session that goes on here.
    Replace(PromptId),
    /// That session's end.
    Ending,
    /// The build, in this prompt.
    Build(PromptId),
    /// The build that runs, once its questions are answered.
    Before,
    /// The look right before the build, which begins then.
    Looking(Box<Asked>),
    /// The build's end, with the look before it.
    Running(Box<Looked>),
    /// The look after the build with the look before it, or the only look if there was no build.
    After(Option<Box<Looked>>),
    /// The answer to whether the program was built from the files as they are.
    Made(PromptId, Box<Ready>),
}

/// What is known once every look was made.
struct Ready {
    program: Program,
    adapter: std::path::PathBuf,
    /// The files whose texts were kept, as they were before the build and after it.
    files: Vec<(BuiltFile, DiskState, DiskState)>,
    now: Vec<(BuiltFile, DiskState)>,
    /// What is not used of the project's settings of cargo.
    unused: Vec<String>,
    /// What shows a Rust program's values, or why nothing does.
    rust: Option<Result<Formatters, String>>,
    chosen: Chosen,
}

/// What makes the environment of `run` ready for the start `number`, in the project at `root`. `listed` is whether the
/// file that is run has its own list of packages.
fn ready_by(run: &ToolRun, root: &Path, number: u64, listed: bool) -> Asked {
    let ready = run.ready(listed);
    let words = (&*run.run.below, ready.tool, ready.words);
    Asked::ready_by_tool(root, words, ready.then, number)
}

impl App {
    /// `debug`: starts the program that `line` names, in the project of `buffer`.
    pub(super) fn debug(&mut self, buffer: BufferId, line: &str) {
        let test = self.shown_test(line);
        self.debug_line(buffer, line, test);
    }

    /// [`Self::debug`], where `line` is that of `test`, the one at the cursor, if it is given.
    pub(super) fn debug_line(&mut self, buffer: BufferId, line: &str, test: Option<TestLine>) {
        if cfg!(windows) {
            return self.editor.echo("oso does not debug on Windows yet");
        }
        let number = self.debugger.last + 1;
        let root = self.debug_root(buffer);
        let (named, line) = match Line::of(line, &root, number) {
            Ok(read) => read,
            Err(why) => return self.editor.echo_withheld_text(why),
        };
        let Some(trust) = self.run_trust(&root) else {
            return (self.editor)
                .echo("The project is not trusted: nothing is debugged (M-x trust-project)");
        };
        let here = (self.debugger.live.iter()).find(|live| live.root() == root);
        let question = here.map(|live| format!("{} is being debugged here. End it?", live.name()));
        if question.is_none() && self.debugger.live.len() >= MAX_SESSIONS {
            return (self.editor).echo(format!("{MAX_SESSIONS} programs are being debugged"));
        }
        if let Some(test) = &test {
            self.test_begins(&root, test.clone());
        }
        self.debugger.last = number;
        let stage = match question {
            None => Stage::Ending,
            Some(question) => match self.editor.ask(question, REPLACE) {
                Ok(prompt) => Stage::Replace(prompt),
                Err(e) => return self.editor.echo(e.to_string()),
            },
        };
        let asks = matches!(stage, Stage::Ending);
        self.debugger.starting = Some(Starting {
            number,
            trust,
            named,
            line,
            test,
            compiled: None,
            stage,
        });
        if asks {
            self.build_first();
        }
    }

    /// The person agreed to end the session that goes on for the start that waits.
    pub(super) fn debug_instead(&mut self) {
        let Some(starting) = &mut self.debugger.starting else {
            return;
        };
        if !matches!(starting.stage, Stage::Replace(_)) {
            return;
        }
        starting.stage = Stage::Ending;
        let root = starting.trust.path().to_owned();
        match self
            .debugger
            .live
            .iter_mut()
            .find(|live| live.root() == root)
        {
            Some(live) => live.end(),
            None => self.build_first(),
        }
    }

    /// The session of a root ended: a start that waited for it goes on.
    pub(super) fn debug_place_is_free(&mut self) {
        let waits = |starting: &Starting| matches!(starting.stage, Stage::Ending);
        if self.debugger.starting.as_ref().is_some_and(waits)
            && !(self.debugger.live.iter())
                .any(|live| Some(live.root()) == self.starting_root().as_deref())
        {
            self.build_first();
        }
    }

    /// Runs cargo's build or Go's, or asks for the one of a program that was named.
    fn build_first(&mut self) {
        let Some(of) = &mut self.debugger.starting else {
            return;
        };
        let asked = match &of.line {
            Line::Program => return self.ask_for_build(),
            Line::Cargo(run) => {
                let build = (&*run.below, &*run.build, &*run.variable);
                Asked::build_by_cargo(of.trust.path(), build, of.number)
            }
            Line::Go(run, _, program) => {
                let Some(program) = program.to_str() else {
                    self.debugger.starting = None;
                    return (self.editor).echo("Not debugged: its path would not be UTF-8");
                };
                let build = (&*run.below, run.build(program));
                Asked::build_by_go(of.trust.path(), build, of.number)
            }
            Line::Python(_) => {
                // It reads its files itself, so there is nothing that they could be newer than.
                of.compiled = Some(true);
                Asked::no_build(of.trust.path(), of.number)
            }
            Line::Tool(run, _) => {
                of.compiled = Some(true);
                // Whether its file has a list of packages of its own is known once that is looked at.
                ready_by(run, of.trust.path(), of.number, false)
            }
        };
        of.stage = Stage::Before;
        self.compile_for_debugger(asked);
    }

    fn starting_root(&self) -> Option<std::path::PathBuf> {
        Some(self.debugger.starting.as_ref()?.trust.path().to_owned())
    }

    /// Asks for the build, with the last command that ran for the root filled in.
    fn ask_for_build(&mut self) {
        let Some(root) = self.starting_root() else {
            return;
        };
        let last = (self.editor.run_command(&root))
            .filter(|(_, _, secret)| !secret && !self.last_was_cargo_s(&root))
            .map(|(_, command, _)| command.to_owned());
        let Some(prompt) = self.open_host_prompt(BUILD) else {
            self.debugger.starting = None;
            return;
        };
        if let Some(last) = last {
            self.editor.fill_prompt(prompt, last);
        }
        if let Some(starting) = &mut self.debugger.starting {
            starting.stage = Stage::Build(prompt);
        }
    }

    /// The files that the start `number` waited for are on the disk, and nothing is built.
    pub(in crate::app) fn debug_files_saved(&mut self, number: u64) {
        let starting = self.debugger.starting.as_mut();
        if let Some(of) = starting.filter(|of| of.number == number) {
            of.stage = Stage::After(None);
            self.look_for_debugger();
        }
    }

    /// The person gave the build: `command`, or none if it is empty.
    pub(super) fn debug_after(&mut self, command: &str) {
        let Some(starting) = &mut self.debugger.starting else {
            return;
        };
        if !matches!(starting.stage, Stage::Build(_)) {
            return;
        }
        if command.trim().is_empty() {
            starting.stage = Stage::After(None);
            return self.look_for_debugger();
        }
        let asked = Asked::build(starting.trust.path(), command, starting.number);
        starting.stage = Stage::Before;
        self.compile_for_debugger(asked);
    }

    /// Whether the build `asked` of the start `number` may begin now. Before the first time it is asked
    /// the texts are kept and the disk is looked at, and the build is asked for again after that. A build
    /// whose start was given up never begins.
    pub(in crate::app) fn debug_build_begins(&mut self, asked: &Asked, number: u64) -> bool {
        match self
            .debugger
            .starting
            .as_mut()
            .filter(|of| of.number == number)
        {
            Some(starting) if matches!(starting.stage, Stage::Before) => {
                starting.stage = Stage::Looking(Box::new(asked.clone()));
                self.look_for_debugger();
                false
            }
            Some(starting) => matches!(starting.stage, Stage::Running(_)),
            None => false,
        }
    }

    /// The build of the start `number` ended, and `built` what cargo told of, if it passed.
    ///
    /// # Errors
    ///
    /// For a person, if it passed and nothing is debugged after it.
    pub(in crate::app) fn debug_build_ended(
        &mut self,
        number: u64,
        built: Option<&[Built]>,
    ) -> Result<(), String> {
        let starting = &mut self.debugger.starting;
        let Some(of) = starting.as_mut().filter(|of| of.number == number) else {
            return Ok(());
        };
        let stage = std::mem::replace(&mut of.stage, Stage::After(None));
        // Of a build that did not pass, the run's own end says why.
        let (Stage::Running(before), Some(built)) = (stage, built) else {
            *starting = None;
            return Ok(());
        };
        if let Line::Go(run, _, program) = &of.line {
            let name = program.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            of.named = Some(Named {
                program: program.display().to_string(),
                args: run.args.clone(),
                below: run.runs_in(),
                tests: (run.tests).then(|| run.one.clone().unwrap_or_else(|| name.clone())),
                package: None,
                called: Some(name),
            });
            // It was not there before.
            of.compiled = Some(true);
        }
        if let Line::Tool(run, python) = &mut of.line {
            let Some(said) = built.first() else {
                let why = format!(
                    "Not debugged: {} did not say where its Python is",
                    run.tool()
                );
                *starting = None;
                return Err(why);
            };
            of.named = Some(run.run.named());
            *python = Some(said.path.clone());
        }
        if let Line::Cargo(run) = &of.line {
            let program =
                match cargo::only(built, run.tests, of.test.as_ref().and_then(|of| of.from)) {
                    Ok(program) => program,
                    Err(why) => {
                        *starting = None;
                        return Err(why);
                    }
                };
            let from_root = |path: &Path| {
                let path = path.strip_prefix(of.trust.path()).unwrap_or(path);
                path.display().to_string()
            };
            of.named = Some(Named {
                program: from_root(&program.path),
                args: run.args.clone(),
                // As cargo does: tests run where their package is, a program where cargo does.
                below: if run.tests {
                    from_root(&program.package)
                } else {
                    run.below.clone()
                },
                tests: (run.tests).then(|| run.one().unwrap_or(&program.name).to_owned()),
                package: Some(program.package.clone()),
                called: None,
            });
            of.compiled = Some(program.compiled);
        }
        let files = (before.files.iter())
            .map(|(file, _)| file.clone())
            .collect();
        of.stage = Stage::After(Some(before));
        self.look_at_build(files, Vec::new());
        Ok(())
    }

    /// Keeps the texts of the root's open files, and looks at them on the disk.
    fn look_for_debugger(&mut self) {
        if let Some(root) = self.starting_root() {
            let files = self.editor.keep_built_texts(&root);
            let closed = self.editor.closed_files_to_build(&root);
            self.look_at_build(files, closed);
        }
    }

    /// Reads those `closed` that have breakpoints, and looks at them and at `files`.
    fn look_at_build(&mut self, files: Vec<BuiltFile>, closed: Vec<ClosedFile>) {
        let Some(starting) = &self.debugger.starting else {
            return;
        };
        let (number, root) = (starting.number, starting.trust.path().to_owned());
        let wanted = Wanted {
            program: starting.named.as_ref().map(|named| named.program.clone()),
            below: starting.line.below().to_owned(),
            kind: starting.line.kind(),
            settings: Settings {
                debug: self.configuration.debug().clone(),
                trusted: self.trusted_roots(),
            },
        };
        // Once the build is done, as it can bring the toolchain.
        let shows = matches!(starting.stage, Stage::After(_))
            .then(|| (starting.trust.clone(), self.terminal_settings().env));
        let look = move || {
            let mut looked = look::look(number, &root, &wanted, files, closed);
            if let Some((trust, env)) = shows {
                looked.find_formatters(&trust, &wanted, &env);
            }
            Done::Looked(Box::new(looked))
        };
        if !self.debug_on_thread(look) {
            self.debugger.starting = None;
        }
    }

    /// The disk was looked at for a start.
    pub(super) fn debug_looked(&mut self, looked: Looked) {
        let starting = &mut self.debugger.starting;
        let Some(of) = starting.as_mut().filter(|of| of.number == looked.start) else {
            return;
        };
        let adapter = looked.adapter.as_ref().err();
        if let Some(why) = adapter.or(looked.directory.as_ref().err()) {
            let why = why.clone();
            *starting = None;
            return self.editor.echo_withheld_text(why);
        }
        match std::mem::replace(&mut of.stage, Stage::Ending) {
            Stage::Looking(mut asked) => {
                if let Line::Tool(run, _) = &of.line
                    && looked.listed
                {
                    *asked = ready_by(run, of.trust.path(), of.number, true);
                }
                of.stage = Stage::Running(Box::new(looked));
                self.start_compile(*asked);
            }
            Stage::After(before) => self.debug_built(before.map(|before| *before), looked),
            stage => of.stage = stage,
        }
    }

    /// Every look was made: starts the program, or asks whether it was built from the files.
    fn debug_built(&mut self, before: Option<Looked>, now: Looked) {
        let (program, adapter) = match (now.program, now.adapter) {
            (Some(Ok(program)), Ok(adapter)) => (program, adapter),
            (Some(Err(why)), _) | (_, Err(why)) => {
                self.debugger.starting = None;
                return self.editor.echo_withheld_text(why);
            }
            // The program is known before this look.
            (None, _) => return self.debugger.starting = None,
        };
        let Some(root) = self.starting_root() else {
            return;
        };
        let mut sources = look::sources(&now.files);
        let with_breakpoints = self.editor.breakpoints_as_built(&root);
        let closed = |path: &Path| {
            (now.files.iter()).any(|(file, _)| file.is_closed() && file.location == path)
        };
        sources.retain(|path, _| closed(path) || with_breakpoints.iter().any(|(of, _)| of == path));
        let built = before.is_some();
        let was = (before.as_ref()).map(|before| before.program.as_ref()?.as_ref().ok());
        let compiled = (self.debugger.starting.as_ref()).and_then(|starting| starting.compiled);
        let known = &self.debugger.known;
        let made = match compiled {
            Some(true) => true,
            Some(false) => known.is_known_copy(&program, &sources),
            None => known.is_made(was.ok_or(NoBuild), &program, &sources),
        };
        let files = match before {
            Some(before) => (before.files.into_iter().zip(&now.files))
                .map(|((file, before), (_, after))| (file, before, *after))
                .collect(),
            None => (now.files.iter())
                .map(|(file, state)| (file.clone(), *state, *state))
                .collect(),
        };
        let mut unused = now.unused;
        if let Some(Line::Tool(run, _)) = self.debugger.starting.as_ref().map(|of| &of.line)
            && now.listed
        {
            unused.extend(run.list_unused());
        }
        let ready = Ready {
            program,
            adapter,
            files,
            now: now.files,
            unused,
            rust: now.rust,
            chosen: now.chosen,
        };
        if made {
            return self.start_debugging(ready, true);
        }
        let Some(starting) = &mut self.debugger.starting else {
            return;
        };
        let named = starting.named.as_ref().map_or("", |named| &named.program);
        let named = oso_dap::limits::shown(named, 60);
        let question = if compiled.is_some() {
            format!(
                "Cargo did not compile {named} now. Was it built from the files as they are now?"
            )
        } else if built {
            format!(
                "{named} was not written by this build. Was it built from the files as they are now?"
            )
        } else {
            format!("Was {named} built from the files as they are now?")
        };
        match (self.editor).ask_keyed(question, MADE, MADE_ANSWERS) {
            Ok(prompt) => starting.stage = Stage::Made(prompt, Box::new(ready)),
            Err(e) => {
                self.debugger.starting = None;
                self.editor.echo(e.to_string());
            }
        }
    }

    /// The person said whether the program was built from the files as they are.
    pub(super) fn debug_made(&mut self, made: bool) {
        let Some(starting) = &mut self.debugger.starting else {
            return;
        };
        match std::mem::replace(&mut starting.stage, Stage::Ending) {
            Stage::Made(_, ready) => self.start_debugging(*ready, made),
            stage => starting.stage = stage,
        }
    }

    /// Starts the program that waits, with the texts it was built from if it was `made` from them.
    fn start_debugging(&mut self, ready: Ready, made: bool) {
        let Some(starting) = self.debugger.starting.take() else {
            return;
        };
        if made {
            self.editor.built_files_seen(&ready.files);
            let sources = look::sources(&ready.now);
            (self.debugger.known).keep(ready.program.clone(), sources);
        } else {
            self.editor.forget_built_texts(starting.trust.path());
            self.debugger.known.forget(&ready.program.path);
        }
        let Some(named) = starting.named else {
            return;
        };
        let Ready {
            program,
            adapter,
            mut unused,
            rust,
            chosen,
            ..
        } = ready;
        unused.extend(starting.test.and_then(|test| test.note));
        let is_rust = rust.is_some();
        let rust = rust.and_then(|found| {
            let why = |why| unused.push(format!("Rust's values are shown as raw parts: {why}."));
            found.map_err(why).ok()
        });
        let by = match starting.line {
            Line::Go(_, place, _) => By::Delve(place),
            Line::Python(run) => By::Debugpy(run, self.trusted_roots(), None),
            Line::Tool(of, python) => By::Debugpy(of.run, self.trusted_roots(), python),
            _ => By::Lldb { rust, is_rust },
        };
        let found = (program, &*adapter, chosen);
        self.start_debug_session(starting.trust, named, found, by, &unused);
    }

    /// Gives a start up whose question was left with `C-g`, whose build was let go, or whose project is
    /// trusted no more.
    pub(super) fn give_up_start(&mut self) {
        let Some(starting) = &self.debugger.starting else {
            return;
        };
        let asked = match &starting.stage {
            Stage::Replace(prompt) | Stage::Build(prompt) | Stage::Made(prompt, _) => Some(*prompt),
            Stage::Ending
            | Stage::Before
            | Stage::Looking(_)
            | Stage::Running(_)
            | Stage::After(_) => None,
        };
        let builds = matches!(starting.stage, Stage::Before | Stage::Running(_));
        let left = asked.is_some_and(|prompt| !self.is_open(prompt))
            || (builds && !self.build_goes_on(starting.number));
        if left || !starting.trust.project_trusted(&self.editor) {
            self.debugger.starting = None;
        }
    }

    /// Gives up the start that waits for `root`; whether there was one.
    pub(super) fn no_start(&mut self, root: &Path) -> bool {
        (self.debugger.starting)
            .take_if(|starting| starting.trust.path() == root)
            .is_some()
    }
}
