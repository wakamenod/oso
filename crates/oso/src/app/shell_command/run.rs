//! A shell command's thread, `oso-shell` (ADR 0261): it finds the person's shell, starts
//! `SHELL -c COMMAND` through `oso_platform::process`, reads what it writes and waits for it,
//! and tells the UI thread through the waker. A justfile's recipe (ADR 0349) runs the same way,
//! but as `just --justfile FILE RECIPE`, with no shell between.
//!
//! Must not depend on: the editor or the UI thread.
//!
//! - The command runs in a session of its own, with no controlling terminal, its standard
//!   input closed and its standard error joined to its standard output. It is git's long run
//!   (`git::Long`): a stop sends its group `SIGTERM`, then `SIGKILL` after `git::GRACE`, and
//!   once the shell has ended what it left in the background is read for 200 ms, then left
//!   running. `swift` alone (ADR 0361, step 7) is asked by `SIGINT` and has [`SWIFT_GRACE`], as only
//!   then it ends its test program, which is in a group of its own.
//! - `M-&`'s output goes on in pieces of at most [`MAX_PIECE`] bytes, at most every [`TICK`],
//!   and at most [`IN_FLIGHT`] wait for the UI thread: past that the thread stops reading, and
//!   the command waits on its pipe. `M-!`'s is kept, the first [`MAX_SYNC_OUTPUT`] bytes of
//!   it, and given whole at its end, with a tick each second meanwhile.
//! - A run of `compile` (ADR 0361) goes as an `M-&` does; the places its output names are read on
//!   this thread (`runs::read`) and go on with it, a piece ending where a line does.
//! - A run may have a second program (ADR 0361, step 9), as `ctest` after `cmake --build`: it starts only if
//!   the first ended with 0 and was not asked to stop, under the same checks, and the output is one.
//! - `just`, and each program that a project's files offer to `compile` (ADR 0361), is the one on
//!   `PATH`, never the project's, and the project's trust is checked just before it starts.
//! - Its argument is never logged: the spawn's log line gives only how many there are.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_core::editor::RunText;
use oso_platform::process::{self, Executable, Signal, Sink, Source, Spawn};

use super::text::{Decoder, End};
use crate::app::runs::built::{self, Builds, Built};
use crate::app::runs::gradle::put_script;
use crate::app::runs::haskell;
use crate::app::runs::program::{PYTHON, Program, installed, outside};
use crate::app::runs::read::{Reader, split_front};
use crate::app::runs::results::{self, TestTool};
use crate::app::runs::{Results, Step};
use crate::app::servers::of_switch;
use crate::app::{UserEvent, Waker};
use crate::git::{Ender, Long, Next, TrustedRoot};
use crate::terminal::hosted::find_shell;
use crate::terminal::shell;

/// How long `swift` has to end its test program once it is asked to stop: it kills one that takes no notice
/// after about 24 s, and ends then.
const SWIFT_GRACE: Duration = Duration::from_secs(30);
/// How often output goes on, and the thread looks at what the UI thread asked.
const TICK: Duration = Duration::from_millis(30);
/// The most bytes of output in one piece handed on.
pub(in crate::app) const MAX_PIECE: usize = 64 * 1024;
/// The most pieces handed on and not yet taken by the UI thread.
pub(in crate::app) const IN_FLIGHT: usize = 16;
/// The most bytes of output an `M-!` keeps: past it, the command is stopped.
#[cfg(not(test))]
pub(in crate::app) const MAX_SYNC_OUTPUT: usize = 32 * 1024 * 1024;
/// The most bytes of output an `M-!` keeps in a test, which need not read 32 MiB.
#[cfg(test)]
pub(in crate::app) const MAX_SYNC_OUTPUT: usize = 256 * 1024;

/// What the UI thread asks of a command that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Control {
    /// `SIGTERM` to its group, then `SIGKILL` after the grace.
    Stop,
    /// `SIGKILL` to its group at once.
    Kill,
    /// `SIGINT` to its group.
    Interrupt,
}

/// What a command's thread tells the UI thread.
#[derive(Debug)]
pub(crate) enum ShellEvent {
    /// `M-&`'s output since the last piece, a run's with the places it names.
    Output { run: u64, text: RunText },
    /// `M-!` has run for `seconds`.
    Tick { run: u64, seconds: u64 },
    /// It ended: how, and the output not given yet, `M-!`'s whole.
    /// With how its tests did, for a run of them.
    Ended {
        run: u64,
        end: End,
        text: RunText,
        results: Option<Results>,
        /// The programs that cargo built, of a run that was asked to tell them.
        built: Vec<Built>,
    },
}

/// What a thread runs.
pub(in crate::app) enum What {
    /// The person's command, by their shell.
    Shell(String),
    /// The recipe `name` of the justfile `file`, in a project the person trusts.
    Recipe {
        name: String,
        file: PathBuf,
        trust: TrustedRoot,
    },
    /// The program `program`, one of oso's own few names, the project's Python, vitest, jest, `gradlew`, `mvnw`,
    /// Dart or Flutter, or the person's own of `[run]`, with `words`, for a project that the person trusts
    /// (ADR 0361).
    Named {
        program: Program,
        words: Vec<String>,
        /// The tool whose tests it runs, by which its output is read.
        tests: Option<TestTool>,
        /// Whose build of a program to be debugged it is, if it is one (ADR 0371). Cargo's lines for programs
        /// are read and not shown.
        builds: Option<Builds>,
        /// What runs after it, if it ended well.
        then: Option<Box<Step>>,
        trust: TrustedRoot,
        /// The roots that the person trusts as it starts, for a worktree's main repository.
        trusted: Vec<PathBuf>,
    },
}

impl What {
    /// What runs once this ended well, in the same project and with the same checks.
    fn after(&self) -> Option<Self> {
        let Self::Named {
            then: Some(step),
            trust,
            trusted,
            ..
        } = self
        else {
            return None;
        };
        Some(Self::Named {
            program: Program::Named(step.program),
            words: step.words.clone(),
            tests: None,
            builds: None,
            then: None,
            trust: trust.clone(),
            trusted: trusted.clone(),
        })
    }
}

/// What a command's thread is given.
pub(in crate::app) struct Start {
    pub run: u64,
    pub what: What,
    pub directory: PathBuf,
    pub project: Option<PathBuf>,
    pub settings: shell::Settings,
    /// `M-&`'s, whose output goes on as it comes.
    pub streamed: bool,
    /// A run's, whose output is read for the places it names (ADR 0361).
    pub read: bool,
}

/// What the UI thread and a command's thread share.
#[derive(Default)]
pub(in crate::app) struct Shared {
    /// What ends its group as oso quits, once it started.
    ender: Mutex<Option<Ender>>,
    /// oso quits: end it at once, if it starts after all.
    ending: AtomicBool,
    /// The pieces handed on and not yet taken.
    pub(in crate::app) in_flight: AtomicUsize,
    pub(in crate::app) wrote: crate::app::runs::LastWrote,
}

impl Shared {
    /// Ends the command's group, `SIGTERM` then `SIGKILL` at once, but dune's by the first alone, waiting for nothing; a
    /// command that has not started yet is ended as it starts.
    pub(in crate::app) fn end(&self) {
        let ender = self.ender.lock().unwrap_or_else(PoisonError::into_inner);
        self.ending.store(true, Ordering::SeqCst);
        if let Some(ender) = ender.as_ref() {
            ender.end();
        }
    }
}

/// What a command's thread tells with: `false` once nothing takes it.
pub(in crate::app) type Send<'a> = &'a dyn Fn(ShellEvent) -> bool;

/// Runs `start` to its end, as `controls` ask, telling `send`.
pub(in crate::app) fn run(
    start: &Start,
    controls: &Receiver<Control>,
    shared: &Shared,
    send: Send<'_>,
) {
    let run = start.run;
    let mut long = match begin(start, &start.what, shared) {
        Ok(long) => long,
        Err(why) => {
            send(ShellEvent::Ended {
                run,
                end: End::Failed(why),
                text: RunText::default(),
                results: None,
                built: Vec::new(),
            });
            return;
        }
    };
    let (status, (mut text, results, built), cut) = read(&mut long, start, controls, shared, send);
    // What waits goes first, a piece at a time, so that no piece is past the limit.
    while start.streamed && text.text.len() > MAX_PIECE {
        send_piece(run, &mut text, shared, send);
    }
    let end = match status {
        Err(why) => End::Failed(why),
        Ok(_) if cut => End::Cut,
        Ok(_) if long.stopped() => End::Stopped,
        Ok(status) => ended(status),
    };
    send(ShellEvent::Ended {
        run,
        end,
        text,
        results,
        built,
    });
}

/// Starts `what`, which oso ends from now on as it quits, or at once if it already does.
fn begin(start: &Start, what: &What, shared: &Shared) -> Result<Long, String> {
    let long = spawn(start, what)?;
    let mut ender = shared.ender.lock().unwrap_or_else(PoisonError::into_inner);
    let ends = ender.insert(long.ender());
    if shared.ending.load(Ordering::SeqCst) {
        ends.end();
    }
    Ok(long)
}

/// The output not handed on yet, how the tests did, and what cargo built.
type Told = (RunText, Option<Results>, Vec<Built>);

/// Reads what `long` writes until it ends, as `controls` ask: how it ended, the output not
/// handed on yet, and whether `M-!`'s passed its limit.
fn read(
    long: &mut Long,
    start: &Start,
    controls: &Receiver<Control>,
    shared: &Shared,
    send: Send<'_>,
) -> (Result<std::process::ExitStatus, String>, Told, bool) {
    let run = start.run;
    let started = Instant::now();
    let mut ticked = 0;
    let mut decoder = Decoder::default();
    let mut text = RunText::default();
    let mut reading = Reading::of(start);
    let mut kept = 0usize;
    let mut cut = false;
    let mut last_sent = Instant::now();
    let mut after = start.what.after();
    let status = loop {
        match controls.try_recv() {
            Ok(Control::Stop) => long.stop(),
            Ok(Control::Kill) => long.kill(),
            Ok(Control::Interrupt) => long.interrupt(),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        let seconds = started.elapsed().as_secs();
        if !start.streamed && seconds > ticked {
            ticked = seconds;
            send(ShellEvent::Tick { run, seconds });
        }
        if start.streamed {
            if !text.text.is_empty() && last_sent.elapsed() >= TICK {
                send_piece(run, &mut text, shared, send);
                last_sent = Instant::now();
            }
            // The UI thread is behind: the command waits on its pipe.
            if shared.in_flight.load(Ordering::SeqCst) >= IN_FLIGHT || text.text.len() >= MAX_PIECE
            {
                std::thread::sleep(TICK);
                continue;
            }
        }
        match long.next(TICK) {
            Ok(Next::Out(piece)) if !cut => {
                shared.wrote.note();
                let room = if start.streamed {
                    piece.len()
                } else {
                    MAX_SYNC_OUTPUT.saturating_sub(kept).min(piece.len())
                };
                kept += room;
                reading.add(&mut text, &decoder.feed(&piece[..room]));
                if room < piece.len() {
                    cut = true;
                    long.stop();
                }
            }
            Ok(Next::Out(_) | Next::Quiet) => {}
            Ok(Next::Ended(status)) => match after.take() {
                Some(what) if status.success() && !long.stopped() && !cut => {
                    match begin(start, &what, shared) {
                        Ok(second) => *long = second,
                        Err(why) => break Err(why),
                    }
                }
                _ => break Ok(status),
            },
            Err(e) => break Err(e.to_string()),
        }
    };
    reading.add(&mut text, &decoder.finish());
    let (results, built) = reading.finish(&mut text);
    (status, (text, results, built), cut)
}

/// What reads a command's output as it comes: a run's for its places, one of tests for them too, and
/// cargo's build for what it built.
struct Reading {
    built: Option<built::Reader>,
    places: Option<Reader>,
    tests: Option<results::Reader>,
}

impl Reading {
    fn of(start: &Start) -> Self {
        let tests = match &start.what {
            What::Named { tests, .. } => tests.as_ref(),
            What::Shell(_) | What::Recipe { .. } => None,
        };
        let builds = match &start.what {
            What::Named { builds, .. } => builds.as_ref(),
            What::Shell(_) | What::Recipe { .. } => None,
        };
        Self {
            built: builds.and_then(built::Reader::of),
            places: start.read.then(Reader::default),
            tests: tests.map(TestTool::reader),
        }
    }

    /// Adds `piece`, whole cleaned lines, to `text`, as it is to be shown.
    fn add(&mut self, text: &mut RunText, piece: &str) {
        let shown = (self.built.as_mut()).map(|built| built.shown(piece));
        let piece = shown.as_deref().unwrap_or(piece);
        let places = &mut self.places;
        let mut show = |piece: &str, at: Option<&Arc<str>>| match places {
            Some(places) => places.read_in(piece, at, text),
            None => text.text.push_str(piece),
        };
        match &mut self.tests {
            Some(tests) => tests.read(piece, &mut show),
            None => show(piece, None),
        }
    }

    /// How the tests did, with what is left to show added to `text`, and what was built.
    fn finish(mut self, text: &mut RunText) -> (Option<Results>, Vec<Built>) {
        let built = self
            .built
            .take()
            .map_or_else(Vec::new, built::Reader::finish);
        let Some((results, rest)) = self.tests.take().map(results::Reader::finish) else {
            return (None, built);
        };
        self.add(text, &rest);
        (Some(results), built)
    }
}

/// Hands on the front of `text`, at most [`MAX_PIECE`] bytes of it, whole lines unless one is
/// longer than that.
fn send_piece(run: u64, text: &mut RunText, shared: &Shared, send: Send<'_>) {
    let whole = &text.text;
    let at = if whole.len() <= MAX_PIECE {
        whole.len()
    } else {
        let most = whole.floor_char_boundary(MAX_PIECE);
        whole[..most].rfind('\n').map_or(most, |at| at + 1)
    };
    let piece = split_front(text, at);
    shared.in_flight.fetch_add(1, Ordering::SeqCst);
    if !send(ShellEvent::Output { run, text: piece }) {
        shared.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The program that `what` runs, and its arguments, given `shell`, the person's.
fn program(what: &What, shell: Executable) -> Result<(Executable, Vec<OsString>), String> {
    match what {
        What::Shell(command) => Ok((shell, vec!["-c".into(), command.into()])),
        What::Recipe { name, file, trust } => {
            Ok((trusted_program("just", trust)?, recipe_args(file, name)))
        }
        What::Named {
            program,
            words,
            trust,
            trusted,
            tests,
            builds: _,
            then: _,
        } => {
            trust.check()?;
            if matches!(tests, Some(TestTool::Gradle)) {
                put_script()?;
            }
            let program = match program {
                Program::Named(name) => trusted_program(name, trust)?,
                Program::Own(own) => {
                    let program = if Path::new(own).is_absolute() {
                        Executable::absolute(own).map_err(|e| e.to_string())?
                    } else {
                        trusted_program(own, trust)?
                    };
                    outside(program, trust.path())?
                }
                Program::Package(package) => package.executable(trust.path())?,
                Program::Wrapper(wrapper) => wrapper.executable(trust.path())?,
                Program::Dart(dart) => dart.executable(trust.path(), trusted)?,
                Program::Dune => of_switch(trust.path(), "dune")?,
                Program::Python(python) => match python.executable(trust.path(), trusted)? {
                    Some(program) => program,
                    None => trusted_program(PYTHON, trust)?,
                },
            };
            Ok((program, words.iter().map(OsString::from).collect()))
        }
    }
}

/// The program `name` on `PATH`, never one in the project that `trust` stands for, once that is
/// still trusted.
pub(in crate::app) fn trusted_program(
    name: &str,
    trust: &TrustedRoot,
) -> Result<Executable, String> {
    trust.check()?;
    match dev_tool(name) {
        Some(tool) => Ok(tool),
        None => installed(name, trust.path()),
    }
}

/// The arguments that run the recipe `name` of `file`, each passed as it is.
fn recipe_args(file: &Path, name: &str) -> Vec<OsString> {
    vec!["--justfile".into(), file.into(), name.into()]
}

/// A dev build's end-to-end flow's stand-in for `just`, `cargo`, `go`, `rustc`, `node`, `swift`, `cabal`, or `cmake` and `ctest`, at the absolute path
/// that `OSO_DEV_JUST`, `OSO_DEV_CARGO`, `OSO_DEV_GO`, `OSO_DEV_RUSTC`, `OSO_DEV_NODE`, `OSO_DEV_SWIFT`, `OSO_DEV_CABAL` or `OSO_DEV_CMAKE` names, as `PATH` is the
/// platform's own and cannot be given to an instance.
#[cfg(feature = "dev")]
fn dev_tool(name: &str) -> Option<Executable> {
    let named = match name {
        "just" => "OSO_DEV_JUST",
        "cargo" => "OSO_DEV_CARGO",
        "go" => "OSO_DEV_GO",
        "rustc" => "OSO_DEV_RUSTC",
        "node" => "OSO_DEV_NODE",
        "swift" => "OSO_DEV_SWIFT",
        "cmake" | "ctest" => "OSO_DEV_CMAKE",
        "cabal" => "OSO_DEV_CABAL",
        "uv" => "OSO_DEV_UV",
        "poetry" => "OSO_DEV_POETRY",
        _ => return None,
    };
    Executable::absolute(std::env::var_os(named)?).ok()
}

#[cfg(not(feature = "dev"))]
fn dev_tool(_: &str) -> Option<Executable> {
    None
}

/// Finds the program and starts it, or says why it could not.
fn spawn(start: &Start, what: &What) -> Result<Long, String> {
    let found = find_shell(&start.settings).map_err(|e| format!("no shell: {e}"))?;
    let (executable, args) = program(what, found.executable)?;
    let mut inherit = shell::inherit(&start.settings.env);
    if let What::Named { program, .. } = what {
        inherit.extend(program.variables());
    }
    if let What::Named { program, .. } = &start.what {
        let names = haskell::variables(program).iter();
        inherit.extend(names.map(|name| (*name).to_owned()));
    }
    let inherit: Vec<&str> = inherit.iter().map(String::as_str).collect();
    let mut set = vec![
        ("SHELL", found.path.as_os_str()),
        ("TERM", OsStr::new("dumb")),
    ];
    if let What::Named {
        builds: Some(Builds::ByCargo(variable)),
        ..
    } = what
    {
        set.push((variable, OsStr::new("true")));
    }
    if let What::Named {
        tests: Some(of), ..
    } = what
    {
        set.extend((of.variables().iter()).map(|(name, value)| (*name, OsStr::new(value))));
    }
    let child = process::spawn(&Spawn {
        executable: &executable,
        args: &args,
        cwd: Some(&start.directory),
        project: start.project.as_deref(),
        inherit: &inherit,
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Stdout,
        own_process_group: false,
        own_session: true,
        set: &set,
        terminal: None,
        pass_fd: None,
        // The person's command.
        args_logged: false,
    })
    .map_err(|e| e.to_string())?;
    let mut long = Long::adopt(child, None).map_err(|e| e.to_string())?;
    if let What::Named { program, words, .. } = what {
        // `swift test` runs the tests in a process group of their own, which a signal to the run's does not reach,
        // and ends that one itself on `SIGINT` alone.
        if is_called("swift", program) {
            long.stops_by(Signal::Interrupt, SWIFT_GRACE);
        }
        // So does dune, but on `SIGTERM`, and within 0.2 s; `dune exec` starts the program in its own group.
        if is_called("dune", program) && words.first().is_none_or(|word| word != "exec") {
            long.only_asked_to_quit();
        }
    }
    Ok(long)
}

/// Whether `program` is `tool`, by its name.
fn is_called(tool: &str, program: &Program) -> bool {
    match program {
        Program::Named(name) => *name == tool,
        Program::Own(own) => Path::new(own).file_name() == Some(OsStr::new(tool)),
        Program::Dune => tool == "dune",
        Program::Python(_) | Program::Package(_) | Program::Wrapper(_) | Program::Dart(_) => false,
    }
}

/// How `status` says the command ended.
fn ended(status: std::process::ExitStatus) -> End {
    if let Some(code) = status.code() {
        return End::Code(code);
    }
    match signal_of(status) {
        Some(signal) => End::Signal(super::text::signal_name(signal)),
        None => End::Failed("it ended in a way not told".to_owned()),
    }
}

/// The signal that ended a command, on Unix.
#[cfg(unix)]
fn signal_of(status: std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

/// No signal ends a command elsewhere.
#[cfg(not(unix))]
fn signal_of(_: std::process::ExitStatus) -> Option<i32> {
    None
}

/// Starts `start`'s thread, which tells `waker`; what the UI thread keeps of it.
///
/// # Errors
///
/// If no thread could be started.
pub(in crate::app) fn start(
    start: Start,
    waker: Waker,
) -> std::io::Result<(mpsc::Sender<Control>, Arc<Shared>)> {
    let (controls, taken) = mpsc::channel();
    let shared = Arc::new(Shared::default());
    let theirs = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("oso-shell".into())
        .spawn(move || {
            run(&start, &taken, &theirs, &|event| {
                waker.send(UserEvent::Shell(event))
            });
        })?;
    Ok((controls, shared))
}

#[cfg(all(test, unix))]
#[path = "run_tests.rs"]
mod tests;
