//! The debugger in the app (ADR 0371): which adapter there is (`find`), what the person named to be
//! debugged (`line`, `program`), what the person's settings say for it (`chosen`), the programs of a Rust project (`programs`), whether a build made it (`made`), what is looked at on the disk before a start
//! (`look`), what shows Rust's values (`rust`), the way to a start (`start`), that of the test at the cursor (`test_at`), the sessions that go on (`sessions`), what the windows show of them
//! (`shown`), the breakpoints kept over a quit (`kept`), the files with breakpoints that are not open (`sources`), and the window of a program's calls (`window`) with its rows (`stack`) and its
//! variables' (`values`).
//!
//! Must not depend on: the window system or the drawing.
//!
//! - A session starts at the person's command alone, in a project trusted then and just before the start.
//! - What a program printed, and where it stops, is said withheld from agents.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::DebugRequest;
use oso_core::minibuffer::{Prompt, PromptId};

use super::runs::TestLine;
use super::{App, UserEvent};
use made::Known;
use sessions::{Live, StopPlace};
use start::Starting;
use window::Calls;

mod at_point;
mod behind;
mod cargo;
mod chosen;
mod find;
mod go;
mod hand_over;
mod kept;
mod line;
mod links;
mod look;
mod made;
mod names;
mod place;
mod program;
mod programs;
mod python;
mod python_terminal;
mod rust;
mod script;
mod sessions;
mod settings;
mod shown;
mod sources;
mod stack;
mod start;
mod terminal;
mod test_at;
mod tool;
mod values;
mod window;

/// The most programs debugged at once.
const MAX_SESSIONS: usize = 2;

/// The debugger's state in the app.
#[derive(Default)]
pub(super) struct Debugger {
    /// The number of the start or the session made last.
    last: u64,
    starting: Option<Starting>,
    /// The breakpoints kept over a quit.
    kept: kept::KeptBreakpoints,
    live: Vec<Live>,
    known: Known,
    /// The buffer that the programs of each root print in.
    outputs: Vec<(PathBuf, BufferId)>,
    /// The terminal that the programs of each root run in, if any did.
    terminals: Vec<(PathBuf, BufferId)>,
    /// The lines started last in a terminal.
    in_terminal: terminal::Lines,
    /// The window of the calls of each root's programs.
    windows: Vec<Calls>,
    /// The line of a test that a prompt shows now.
    shown: Option<(PromptId, TestLine)>,
    /// The test at the cursor that was debugged last, by its root.
    last_tests: HashMap<PathBuf, TestLine>,
    /// How often breakpoints had changed when they were sent last.
    breakpoints: u64,
    /// Whether the person turned the values behind lines off.
    no_line_values: bool,
    /// What the marks shown were worked out from.
    seen: shown::Seen,
}

impl Debugger {
    /// With the breakpoints kept in `directory`, if there is one.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        Self {
            kept: kept::KeptBreakpoints::start(directory),
            ..Self::default()
        }
    }
}

/// What the debugger's threads did.
#[derive(Debug)]
pub enum Done {
    /// The files that a start asked to look at.
    Looked(Box<look::Looked>),
    /// The programs of the project at this root, for the prompt that asked for them.
    Programs(PromptId, PathBuf, Vec<programs::Offered>),
    /// The session of this number has something to report.
    News(u64),
    /// Where a program stands, among the project's files.
    Stands(StopPlace),
    /// The terminal of the session of this number started, or did not.
    Terminal(u64, Box<crate::terminal::hosted::Started>),
}

impl App {
    /// Carries out what commands asked of the debugger, and ends what may go on no more.
    pub(super) fn sync_debugger(&mut self) {
        for request in self.editor.take_debug_requests() {
            match request {
                DebugRequest::Start {
                    buffer,
                    line,
                    place,
                } => self.debug(buffer, &line, place),
                DebugRequest::Test { buffer, show } => self.debug_test(buffer, show),
                DebugRequest::Offer { buffer, prompt } => self.offer_programs(buffer, prompt),
                DebugRequest::Build { command } => self.debug_after(&command),
                DebugRequest::Made(made) => self.debug_made(made),
                DebugRequest::Replace => self.debug_instead(),
                DebugRequest::Go { buffer, by } => self.debug_goes(buffer, by),
                DebugRequest::Quit { buffer } => self.quit_debugging(buffer),
                DebugRequest::ShowOutput { buffer } => self.show_debug_output(buffer),
                DebugRequest::ShowWindow { buffer } => self.show_calls(buffer),
                DebugRequest::Visit { buffer, row } => self.visit_call(buffer, row),
                DebugRequest::Climb { buffer, up } => self.climb(buffer, up),
                DebugRequest::TurnOutput { buffer } => self.turn_calls(buffer),
                DebugRequest::TurnThreads { buffer } => self.turn_threads(buffer),
                DebugRequest::TurnLineValues => self.turn_line_values(),
                DebugRequest::Look { buffer } => self.look_at_name(buffer),
                DebugRequest::WorkOut { buffer, text } => self.work_out(buffer, &text),
                DebugRequest::AskAgain { buffer, row } => self.ask_again(buffer, row),
                DebugRequest::Forget { buffer, row } => self.forget_value(buffer, row),
            }
            self.request_redraw();
        }
        self.drop_shown_test();
        self.give_up_start();
        self.end_sessions_not_wanted();
        self.send_breakpoints();
        self.line_values_of_opened();
        self.show_debug_rows();
    }

    /// Carries out what the debugger's threads found.
    pub(super) fn debugger_done(&mut self, done: Done) {
        match done {
            Done::Looked(looked) => self.debug_looked(*looked),
            Done::Programs(prompt, root, found) => self.list_programs(prompt, &root, &found),
            Done::News(number) => self.debug_news(number),
            Done::Stands(place) => self.debug_stands(place),
            Done::Terminal(number, started) => self.debug_terminal_started(number, *started),
        }
        self.request_redraw();
    }

    /// Reads which programs the project of `buffer` has, for the prompt `prompt`, if it is trusted.
    fn offer_programs(&mut self, buffer: BufferId, prompt: PromptId) {
        if (self.debugger.shown.as_ref()).is_some_and(|(shown, _)| *shown == prompt) {
            // It shows the test at the cursor alone.
            return;
        }
        let root = self.debug_root(buffer);
        let from = self.editor.process_directory(buffer);
        let Some(trust) = self.run_trust(&root) else {
            return;
        };
        self.debug_on_thread(move || {
            let trusted = trust.check().is_ok();
            let found = trusted.then(|| programs::programs(&root, &from));
            Done::Programs(prompt, root, found.unwrap_or_default())
        });
    }

    /// Lists the programs `found` under their prompt, if it is still the innermost. None is chosen until
    /// the person moves to it.
    fn list_programs(&mut self, prompt: PromptId, root: &Path, found: &[programs::Offered]) {
        let open = self.editor.prompt().map(Prompt::id) == Some(prompt);
        if open && !found.is_empty() && self.run_trust(root).is_some() {
            let rows = found.iter();
            let rows = rows.map(|of| Candidate::new(of.line.as_str(), "", of.file.as_str()));
            self.editor.list_under_text(prompt, rows.collect(), false);
        }
    }

    /// The root that `buffer` is for: that of the programs that print or have their calls in it, or its
    /// own.
    fn debug_root(&self, buffer: BufferId) -> PathBuf {
        let of = &self.debugger;
        let mut printed = of.outputs.iter().chain(&of.terminals);
        let printed = printed.find(|(_, of)| *of == buffer);
        let calls = (self.debugger.windows.iter()).find(|calls| calls.buffer() == buffer);
        (printed.map(|(root, _)| root))
            .or_else(|| calls.map(|calls| &calls.root))
            .map_or_else(|| self.editor.run_root(buffer), PathBuf::clone)
    }

    /// The buffer that the programs of `root` print in, if it is still there.
    fn debug_output(&self, root: &Path) -> Option<BufferId> {
        let (_, output) = (self.debugger.outputs.iter()).find(|(of, _)| of == root)?;
        self.editor.buffer(*output).is_some().then_some(*output)
    }

    /// Runs `job`, which reads the disk, on a thread. Whether it started, which is said if not.
    fn debug_on_thread(&mut self, job: impl FnOnce() -> Done + Send + 'static) -> bool {
        let waker = self.waker.clone();
        let thread = thread::Builder::new()
            .name("oso-debug-look".into())
            // It reads a project's TOML.
            .stack_size(crate::config::STACK);
        let spawned = thread.spawn(move || {
            let _ = waker.send(UserEvent::Debugger(job()));
        });
        if let Err(error) = &spawned {
            (self.editor).error(format!("The program could not be looked at: {error}"));
        }
        spawned.is_ok()
    }
}
