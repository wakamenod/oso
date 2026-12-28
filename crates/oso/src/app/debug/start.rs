//! The way to a debugging session (ADR 0371): the program the person named, the session it takes the place
//! of, the build before it, and whether that build made it, each waited for.
//!
//! Must not depend on: processes or the file system: `runs` runs the build, and `look` looks at the disk
//! on a thread.
//!
//! - The open files' texts are kept, and then looked at on the disk with the program, right before the
//!   build's process starts, and looked at again once it ended.
//! - The program starts only if the build passed.
//! - The texts are used only if that build made the program (`made`), or the person says that it was built
//!   from the files as they are. Else no breakpoint is sent.
//! - A question left with `C-g` gives the start up. One start waits at a time: another takes its place.

use oso_core::buffer::{BufferId, DiskState};
use oso_core::editor::BuiltFile;
use oso_core::minibuffer::PromptId;

use super::look::{self, Looked};
use super::made::NoBuild;
use super::program::{Named, Program};
use super::{Done, MAX_SESSIONS};
use crate::app::App;
use crate::app::runs::Asked;
use crate::commands::debug::{BUILD, MADE, MADE_ANSWERS, REPLACE};
use crate::git::TrustedRoot;

/// A program that waits to be started.
pub(super) struct Starting {
    number: u64,
    pub(super) trust: TrustedRoot,
    named: Named,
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
}

impl App {
    /// `debug`: starts the program that `line` names, in the project of `buffer`.
    pub(super) fn debug(&mut self, buffer: BufferId, line: String) {
        if cfg!(windows) {
            return self.editor.echo("oso does not debug on Windows yet");
        }
        let named = match Named::of(&line) {
            Ok(named) => named,
            Err(why) => return self.editor.echo(why),
        };
        let root = self.debug_root(buffer);
        let Some(trust) = self.run_trust(&root) else {
            return (self.editor)
                .echo("The project is not trusted: nothing is debugged (M-x trust-project)");
        };
        let here = (self.debugger.live.iter()).find(|live| live.root() == root);
        let question = here.map(|live| format!("{} is being debugged here. End it?", live.name()));
        if question.is_none() && self.debugger.live.len() >= MAX_SESSIONS {
            return (self.editor).echo(format!("{MAX_SESSIONS} programs are being debugged"));
        }
        self.debugger.last += 1;
        let number = self.debugger.last;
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
            stage,
        });
        if asks {
            self.ask_for_build();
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
            None => self.ask_for_build(),
        }
    }

    /// The session of a root ended: a start that waited for it goes on.
    pub(super) fn debug_place_is_free(&mut self) {
        let waits = |starting: &Starting| matches!(starting.stage, Stage::Ending);
        if self.debugger.starting.as_ref().is_some_and(waits)
            && !(self.debugger.live.iter())
                .any(|live| Some(live.root()) == self.starting_root().as_deref())
        {
            self.ask_for_build();
        }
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
            .filter(|(_, _, secret)| !secret)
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

    /// The build of the start `number` ended.
    pub(in crate::app) fn debug_build_ended(&mut self, number: u64, passed: bool) {
        let starting = &mut self.debugger.starting;
        let Some(of) = starting.as_mut().filter(|of| of.number == number) else {
            return;
        };
        let Stage::Running(before) = std::mem::replace(&mut of.stage, Stage::After(None)) else {
            *starting = None;
            return;
        };
        if !passed {
            // The run's own end says why.
            *starting = None;
            return;
        }
        let files = (before.files.iter())
            .map(|(file, _)| file.clone())
            .collect();
        of.stage = Stage::After(Some(before));
        self.look_at_build(files);
    }

    /// Keeps the texts of the root's open files, and looks at them on the disk.
    fn look_for_debugger(&mut self) {
        if let Some(root) = self.starting_root() {
            let files = self.editor.keep_built_texts(&root);
            self.look_at_build(files);
        }
    }

    fn look_at_build(&mut self, files: Vec<BuiltFile>) {
        let Some(starting) = &self.debugger.starting else {
            return;
        };
        let (number, root) = (starting.number, starting.trust.path().to_owned());
        let named = starting.named.program.clone();
        if !self.debug_on_thread(move || Done::Looked(look::look(number, &root, &named, files))) {
            self.debugger.starting = None;
        }
    }

    /// The disk was looked at for a start.
    pub(super) fn debug_looked(&mut self, looked: Looked) {
        let starting = &mut self.debugger.starting;
        let Some(of) = starting.as_mut().filter(|of| of.number == looked.start) else {
            return;
        };
        if let Err(why) = &looked.adapter {
            let why = why.clone();
            *starting = None;
            return self.editor.echo(why);
        }
        match std::mem::replace(&mut of.stage, Stage::Ending) {
            Stage::Looking(asked) => {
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
            (Ok(program), Ok(adapter)) => (program, adapter),
            (Err(why), _) | (_, Err(why)) => {
                self.debugger.starting = None;
                return self.editor.echo(why);
            }
        };
        let Some(root) = self.starting_root() else {
            return;
        };
        let mut sources = look::sources(&now.files);
        let with_breakpoints = self.editor.breakpoints_as_built(&root);
        sources.retain(|path, _| with_breakpoints.iter().any(|(of, _)| of == path));
        let built = before.is_some();
        let was = before.as_ref().map(|before| before.program.as_ref().ok());
        let made = (self.debugger.known).is_made(was.ok_or(NoBuild), &program, &sources);
        let files = match before {
            Some(before) => (before.files.into_iter().zip(&now.files))
                .map(|((file, before), (_, after))| (file, before, *after))
                .collect(),
            None => (now.files.iter())
                .map(|(file, state)| (file.clone(), *state, *state))
                .collect(),
        };
        let ready = Ready {
            program,
            adapter,
            files,
            now: now.files,
        };
        if made {
            return self.start_debugging(ready, true);
        }
        let Some(starting) = &mut self.debugger.starting else {
            return;
        };
        let named = oso_dap::limits::shown(&starting.named.program, 60);
        let question = if built {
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
        self.start_debug_session(
            starting.trust,
            starting.named,
            ready.program,
            &ready.adapter,
        );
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
    pub(super) fn no_start(&mut self, root: &std::path::Path) -> bool {
        (self.debugger.starting)
            .take_if(|starting| starting.trust.path() == root)
            .is_some()
    }
}
