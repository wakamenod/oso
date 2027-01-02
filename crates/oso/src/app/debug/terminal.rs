//! A program under the debugger in a terminal of oso's (ADR 0371): which lines are started so, the terminal, where it stands,
//! and what ends with it. oso starts the program there itself, halted before its first instruction, and the adapter attaches to it.
//! A Python program is the adapter's to start, and gets a terminal that oso opens (`python_terminal`).
//!
//! Must not depend on: the messages an adapter sends.
//!
//! - For `lldb-dap` only on macOS so far, for debugpy on Linux too, and for no program of tests.
//! - The terminal is the debugger's: no agent ever reads it, a restart does not carry it, and the exit does not ask
//!   about it beside the program.
//! - It stands where the output stands. Once the program has ended its last screen stays, until the next start of the
//!   project takes its place.
//! - Closing its buffer ends the program.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::DebugPlace;
use oso_dap::ask::Command;
use oso_dap::session::{Halted, Starts, State};
use oso_platform::process::pty::Size;
use oso_platform::process::{Executable, handles_size_change};

use super::line::Line;
use super::look::Language;
use super::program::Named;
use super::python_terminal::InTerminal;
use super::sessions::{Live, StopPlace};
use crate::app::{App, UserEvent};
use crate::git::TrustedRoot;
use crate::terminal::hosted::{Launched, Started};
use crate::terminal::shell;

/// The most lines remembered as started in a terminal.
const MAX_LINES: usize = 200;
/// How long the program may take to be there once it was started.
const STARTS: Duration = Duration::from_secs(5);
/// How long a terminal may take to say why its program did not start.
const SAYS_WHY: Duration = Duration::from_secs(1);
/// How often a program that was not told its size is looked at again.
const LOOKS_AGAIN: Duration = Duration::from_millis(250);
/// The size where no window shows it.
const SIZE: Size = Size {
    rows: 24,
    columns: 80,
    width: 0,
    height: 0,
};
/// Said behind a start as last time, with the way out of it.
pub(super) const AS_LAST: &str = " in a terminal, as last time (C-u C-c b d: without one)";

/// Whether the program of `line` can run in a terminal, or why not, for a person.
pub(super) fn can(line: &Line, named: Option<&Named>) -> Result<(), &'static str> {
    let python = matches!(line, Line::Python(_) | Line::Tool(..));
    if !(cfg!(target_os = "macos") || python && cfg!(unix)) {
        return Err("Programs are debugged in a terminal on macOS only so far");
    }
    let tests = match line {
        Line::Program => false,
        Line::Cargo(run) => run.tests,
        Line::Go(..) => return Err("Go programs are not debugged in a terminal"),
        Line::Python(run) => run.tests().is_some(),
        Line::Tool(of, _) => of.run.tests().is_some(),
    };
    if tests || named.is_some_and(|named| named.tests.is_some()) {
        return Err("Tests are debugged without a terminal, as their words are read");
    }
    Ok(())
}

/// The lines that were started in a terminal last, each with its project's root, until oso ends.
#[derive(Debug, Default)]
pub(super) struct Lines(Vec<(PathBuf, String)>);

impl Lines {
    /// Whether the program that `typed` names in the project at `root` is to run in a terminal, as `place` says, and
    /// whether that is as last time. It is remembered. `can` is whether it can, or why not.
    ///
    /// # Errors
    ///
    /// For a person, if a terminal is asked for and cannot be.
    pub(super) fn place(
        &mut self,
        (root, typed): (&Path, &str),
        can: Result<(), &'static str>,
        place: DebugPlace,
    ) -> Result<(bool, bool), &'static str> {
        let typed = typed.trim();
        let known = (self.0.iter()).position(|(of, line)| of == root && line == typed);
        match place {
            DebugPlace::AsLast => Ok((known.is_some(), known.is_some())),
            DebugPlace::Output => {
                known.map(|at| self.0.remove(at));
                Ok((false, false))
            }
            DebugPlace::Terminal => {
                can?;
                if known.is_none() {
                    if self.0.len() == MAX_LINES {
                        self.0.remove(0);
                    }
                    self.0.push((root.to_owned(), typed.to_owned()));
                }
                Ok((true, false))
            }
        }
    }
}

impl App {
    /// Makes the terminal of the project of `trust` ready for the program of the session `number`, and shows it. Gives its
    /// buffer, and what the session starts the program with there, halted, on its own thread.
    pub(super) fn ready_in_terminal(
        &mut self,
        number: u64,
        trust: &TrustedRoot,
    ) -> (BufferId, Starts) {
        let trust = trust.clone();
        let (terminal, size) = self.empty_terminal_of(trust.path());
        let (settings, palette) = (self.terminal_settings(), self.terminal_palette());
        let (waker, ready) = (self.waker.clone(), self.waker.clone());
        let starts = move |command: Command| {
            let of = |executable, command: &Command| oso_term::Start {
                executable,
                args: command.args.iter().map(OsString::from).collect(),
                cwd: Some(command.cwd.clone()),
                project: Some(trust.path().to_owned()),
                inherit: Vec::new(),
                set: variables(command),
                size: size.unwrap_or(SIZE),
                scrollback: settings.scrollback,
                palette,
                // They name the person's program.
                args_logged: false,
            };
            let ready = Box::new(move || {
                ready.send(UserEvent::Terminal(terminal));
            });
            let (outcome, halted) = match start(&trust, command, of, ready) {
                Ok((launched, halted)) => (Ok(launched), Ok(halted)),
                Err(why) => {
                    let said = format!("it did not start in the terminal: {why}");
                    (Err(why), Err(said))
                }
            };
            let started = Started {
                buffer: terminal,
                outcome,
            };
            let done = super::Done::Terminal(number, Box::new(started));
            let _ = waker.send(UserEvent::Debugger(done));
            halted
        };
        (terminal, Box::new(starts))
    }

    /// Makes the terminal of the project of `trust` ready for a Python program, which the adapter of the session `number`
    /// starts, and shows it.
    pub(super) fn opens_for_python(&mut self, number: u64, trust: &TrustedRoot) -> InTerminal {
        let (buffer, size) = self.empty_terminal_of(trust.path());
        let screen = oso_term::Screen {
            size: size.unwrap_or(SIZE),
            scrollback: self.terminal_settings().scrollback,
            palette: self.terminal_palette(),
        };
        let (waker, ready) = (self.waker.clone(), self.waker.clone());
        let opens = move || {
            let ready = Box::new(move || {
                let _ = ready.send(UserEvent::Terminal(buffer));
            });
            let (terminal, name) = oso_term::Terminal::open(screen, ready)
                .map_err(|why| format!("there is no terminal for it: {why}"))?;
            let launched = Launched {
                terminal,
                cwd: None,
                shell: PathBuf::new(),
                passed_over: Vec::new(),
            };
            let started = Started {
                buffer,
                outcome: Ok(launched),
            };
            let done = super::Done::Terminal(number, Box::new(started));
            let _ = waker.send(UserEvent::Debugger(done));
            Ok(name)
        };
        InTerminal {
            buffer,
            number,
            opens: Box::new(opens),
        }
    }

    /// The terminal for the project at `root`, empty and shown, and its size if a window shows it.
    fn empty_terminal_of(&mut self, root: &Path) -> (BufferId, Option<Size>) {
        let terminal = self.terminal_of(root);
        self.show_debugged_output(terminal);
        let window = self.window_of_terminal(terminal);
        let size = window.and_then(|window| self.window_size(window));
        if let Some(hosted) = self.terminals.map.get_mut(terminal) {
            hosted.owner = window;
            hosted.sized = size;
        }
        (terminal, size)
    }

    /// The terminal of the session `number` started, or did not. The session has been told by the thread that started it.
    pub(super) fn debug_terminal_started(&mut self, number: u64, started: Started) {
        let Started { buffer, outcome } = started;
        let goes_on = (self.debugger.live.iter()).any(|live| live.number() == number);
        match outcome {
            // Without its session or its buffer it is let go, which ends it.
            Ok(Launched { terminal, .. }) if goes_on => {
                if self.install_terminal(buffer, terminal, &[]) {
                    // The program is the debugger's: neither the exit nor a restart asks about it here.
                    self.editor.set_running(buffer, false);
                }
            }
            Ok(_) => {}
            Err(why) => self.terminal_failed(buffer, &why.to_string()),
        }
    }

    /// The buffer of the terminal for the project at `root`, with an empty screen: the one of the start before, if it
    /// is still there, else a new one.
    fn terminal_of(&mut self, root: &Path) -> BufferId {
        let known = (self.debugger.terminals.iter()).find(|(of, _)| of == root);
        if let Some(id) = known.map(|(_, id)| *id)
            && self.editor.buffer(id).is_some()
        {
            self.terminals.map.restart(id);
            // The header's word of how the program before ended.
            self.editor.set_mode_note(id, String::new());
            return id;
        }
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        let name = oso_dap::limits::shown(&name, 60);
        let id = (self.editor).add_terminal_buffer(&format!("*debug terminal: {name}*"));
        self.editor.keep_from_agents(id);
        self.editor.set_buffer_directory(id, root.to_owned());
        self.terminals.map.add(id);
        self.debugger.terminals.retain(|(of, _)| of != root);
        self.debugger.terminals.push((root.to_owned(), id));
        id
    }

    /// The first window that shows `terminal`.
    fn window_of_terminal(&self, terminal: BufferId) -> Option<oso_core::window::WindowId> {
        (self.editor.frame().windows().iter())
            .map(|(id, _)| *id)
            .find(|id| {
                (self.editor.window_by_id(*id)).is_some_and(|window| window.buffer() == terminal)
            })
    }

    /// Whether the program of `terminal` may be told a new size now. One that no debugger has always may. macOS tells it by a
    /// signal, and with a debugger there that does two things:
    ///
    /// - It breaks off a read of a program with no handler for it, which C's library takes for the end of the input. So such
    ///   a program is not told, unless another group has the terminal's foreground, which gets the signal in its place.
    /// - As LLDB goes on from a breakpoint, a handler runs first and comes back to the same instruction, where the program
    ///   then stands again. So none is told while it stands, or has only just gone on.
    pub(in crate::app) fn debug_tells_size(&self, terminal: BufferId) -> bool {
        let live = (self.debugger.live.iter()).find(|live| live.terminal == Some(terminal));
        let Some(live) = live else {
            return true;
        };
        // debugpy is in the program and traces nothing: a stop there is no stop of the process.
        if live.language() == Language::Python {
            return true;
        }
        if matches!(live.state(), State::Standing(_)) || live.goes.is_some() {
            return false;
        }
        (self.terminals.map.get(terminal)).is_none_or(|hosted| {
            hosted.other_in_front
                || (hosted.child())
                    .is_none_or(|program| handles_size_change(program).unwrap_or(true))
        })
    }

    /// When to look once more whether a program may be told its size, if one that runs was not.
    pub(super) fn held_sizes_due(&self) -> Option<Instant> {
        let held = |live: &Live| {
            let terminal = live
                .terminal
                .filter(|_| matches!(live.state(), State::Running));
            terminal
                .and_then(|terminal| self.terminals.map.get(terminal))
                .is_some_and(|hosted| hosted.untold)
        };
        (self.debugger.live.iter().any(held)).then(|| Instant::now() + LOOKS_AGAIN)
    }

    /// A program stands at `place`: a person who is in its terminal is taken to the code, once a stop, as the next keys
    /// are for the debugger.
    pub(super) fn leave_debug_terminal(&mut self, place: &StopPlace) {
        let new = |live: &&Live| {
            live.number() == place.session && live.known_and_left().0 != Some(place.stop)
        };
        let live = (self.debugger.live.iter()).find(new);
        let Some(live) = live else {
            return;
        };
        let here = self.editor.tiled().0.buffer();
        if live.terminal != Some(here) || self.editor.prompt().is_some() {
            return;
        }
        let root = live.root().to_owned();
        let code = (self.editor.frame().windows().iter())
            .map(|(id, _)| *id)
            .find(|id| {
                let shown = self.editor.window_by_id(*id).map(|window| window.buffer());
                shown.is_some_and(|shown| {
                    (self.editor.buffer(shown)).is_some_and(|buffer| buffer.path().is_some())
                        && self.debug_root(shown) == root
                })
            });
        if let Some(code) = code {
            self.editor.select_window(code);
        }
    }

    /// The session whose terminal was `terminal`, if it had one, is over: what may still run there is hung up, and its last
    /// screen stays.
    pub(super) fn debug_terminal_over(&mut self, terminal: Option<BufferId>) {
        let hosted = terminal.and_then(|terminal| self.terminals.map.get_mut(terminal));
        let Some(hosted) = hosted else {
            return;
        };
        match &hosted.terminal {
            Some(terminal) => terminal.hang_up(),
            // It was never started.
            None => drop(hosted.ended.get_or_insert_with(|| "ended".to_owned())),
        }
    }
}

/// Starts `command` halted in a terminal made by `of`, once the project of `trust` was looked at again. It waits until the program
/// is there, so never on the UI thread.
fn start(
    trust: &TrustedRoot,
    command: Command,
    of: impl FnOnce(Executable, &Command) -> oso_term::Start,
    ready: Box<dyn Fn() + Send>,
) -> std::io::Result<(Launched, Halted)> {
    let executable = Executable::absolute(&command.program)?;
    trust.check().map_err(std::io::Error::other)?;
    let (terminal, held) = oso_term::Terminal::start_halted(of(executable, &command), ready)?;
    let Some(number) = terminal.wait_started(STARTS) else {
        return Err(why_not(&terminal));
    };
    let halted = Halted {
        number,
        held: Box::new(held),
    };
    let launched = Launched {
        terminal,
        cwd: Some(command.cwd),
        shell: command.program,
        passed_over: Vec::new(),
    };
    Ok((launched, halted))
}

/// Why the program of `terminal` did not start, as its last snapshot says.
fn why_not(terminal: &oso_term::Terminal) -> std::io::Error {
    let asked = Instant::now();
    while asked.elapsed() < SAYS_WHY {
        let events = terminal.take_snapshot().map(|snapshot| snapshot.events);
        for event in events.into_iter().flatten() {
            if let oso_term::Event::Ended(oso_term::End::Failed(why)) = event {
                return why;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::io::ErrorKind::TimedOut.into()
}

/// What is said of a program in a terminal for why the adapter `failed` it: the adapter's words name no way out for the two
/// that a person can meet.
pub(super) fn said_why(program: &str, failed: &str) -> String {
    if failed.contains("Not allowed to attach to process") {
        return format!(
            "macOS does not let {program} be debugged, by how it is signed (it has no get-task-allow)"
        );
    }
    if failed.contains("no process found with process ID") {
        return format!("{program} ended before the debugger had it");
    }
    failed.to_owned()
}

/// What the program gets beside the process module's list: what says which terminal it is in, and the variables that
/// the person named for its project.
fn variables(command: &Command) -> Vec<(String, OsString)> {
    let mut set = shell::set_without_shell();
    set.extend((command.env.iter()).map(|(name, value)| (name.clone(), value.into())));
    set
}

#[cfg(test)]
mod tests;
