//! A server's session thread (ADR 0138, Threads and Lifetime): the gate, the spawn in a
//! process group of its own, `initialize`, the messages of the run, and its end. A crash ends
//! the run with `SIGTERM` to the group, then `SIGKILL` after [`Waits::exit`], and starts it again
//! after the policy's wait, or stops it for the session; a stop the person asked for sends
//! `shutdown` and `exit` first. What the thread learns goes to the outbox.
//!
//! Must not depend on: the UI thread or the tip crate; this runs on its own thread, and only
//! the events and the outbox cross to the UI.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_platform::process::{Child, Executable, Signal};

use crate::limits::{INITIALIZE_WAIT, LIVENESS_INTERVAL};
use crate::protocol::{self, ClassText, Initialize, Severity};
use crate::uri;

use super::outbox::Reporter;
use super::pipes::{self};
use super::policy::{Crashes, Flood};
use super::{Diagnosed, Event, Gate, Refused, Start, State, Waits, shown_wait};

mod actions;
mod apply;
mod asks;
mod classes;
mod codes;
mod commands;
mod edits;
mod ending;
mod files;
mod format;
mod hints;
mod importing;
mod incoming;
mod language;
mod pulls;
mod rename;
mod run;
mod spawning;
mod sync;

use run::Run;
use spawning::{reap, spawn_server};

/// How often the writer's queue is looked at while whole texts wait for room in it.
const WAITING_POLL: Duration = Duration::from_millis(20);

/// How long the last of the standard error is waited for once the server's process is gone.
const LAST_ERRORS_WAIT: Duration = Duration::from_millis(250);

/// What the session does after a run, or a wait.
enum Next {
    Start,
    After(Duration),
    Stopped,
    NotStarted,
    Ended,
    Quit,
}

/// How a run ended.
enum End {
    Crashed(String),
    /// Stopped as asked, then this.
    Stopped(After),
    Quit,
}

/// What a stop the person asked for leads to.
enum After {
    Ended,
    Restart(Box<(Start, Gate)>),
}

/// A request of oso's in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Initialize,
    Shutdown,
    /// An ask of the UI's about a document (step 8).
    Ask(super::Ask),
    /// A pull of a document's diagnostics (ADR 0192, step 4).
    Pull(pulls::Pull),
    /// A command of the server's, by its name (ADR 0356).
    Command(&'static str),
    /// An import of the project (ADR 0359), and its import off again after one.
    Import,
    ImportOff,
}

/// Where a stop the person asked for is: waiting for `shutdown`'s answer, for the process to
/// end after `exit`, or after `SIGTERM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Shutdown,
    Exit,
    Terminate,
}

pub(in crate::server) struct Session {
    start: Start,
    gate: Gate,
    reporter: Reporter,
    events: Receiver<Event>,
    sender: Sender<Event>,
    child: Arc<Mutex<Option<Child>>>,
    crashes: Crashes,
    /// How long it waits for answers, a stop and a start after a crash.
    waits: Waits,
    run: u64,
    /// The documents the server knows, across its runs.
    documents: super::documents::Documents,
    /// The run's diagnostics reports, each document's last (step 6).
    /// The last token given a `workspace/applyEdit`, across runs, so that no answer the UI
    /// gives one run reaches another's (step 13b).
    apply_serial: u64,
    diagnosed: super::diagnosed::Store,
    /// The classes of libraries its answers led to (ADR 0356).
    classes: classes::Classes,
    /// Which language this run leaves out, and whether that was said.
    left_out: language::LeftOut,
}

impl Session {
    pub(in crate::server) fn new(
        start: Start,
        gate: Gate,
        reporter: Reporter,
        events: Receiver<Event>,
        sender: Sender<Event>,
        child: Arc<Mutex<Option<Child>>>,
        waits: Waits,
    ) -> Self {
        Self {
            start,
            gate,
            reporter,
            events,
            sender,
            child,
            crashes: Crashes::default(),
            waits,
            run: 0,
            documents: super::documents::Documents::default(),
            apply_serial: 0,
            diagnosed: super::diagnosed::Store::default(),
            classes: classes::Classes::default(),
            left_out: language::LeftOut::default(),
        }
    }

    /// Runs the server until it is shut down or oso quits.
    pub(in crate::server) fn run(mut self) {
        let mut next = Next::Start;
        loop {
            next = match next {
                Next::Start => self.one_run(),
                Next::After(delay) => {
                    // The line first: the state's wake then carries it.
                    self.reporter
                        .log(format!("starting again in {}", shown_wait(delay)));
                    self.reporter.state(State::Waiting);
                    self.idle(Some(Instant::now() + delay))
                }
                Next::Stopped => {
                    self.reporter.state(State::Stopped);
                    self.idle(None)
                }
                Next::NotStarted => {
                    self.reporter.state(State::NotStarted);
                    self.idle(None)
                }
                Next::Ended => {
                    self.reporter.state(State::Ended);
                    return;
                }
                Next::Quit => return,
            };
        }
    }

    /// Waits with no process, until `until` if given, for an ask.
    fn idle(&mut self, until: Option<Instant>) -> Next {
        loop {
            let event = match until {
                Some(at) => match self
                    .events
                    .recv_timeout(at.saturating_duration_since(Instant::now()))
                {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => return Next::Start,
                    Err(RecvTimeoutError::Disconnected) => return Next::Ended,
                },
                None => match self.events.recv() {
                    Ok(event) => event,
                    Err(_) => return Next::Ended,
                },
            };
            match event {
                Event::Restart(again) => {
                    (self.start, self.gate) = *again;
                    self.crashes.forget();
                    return Next::Start;
                }
                Event::ShutDown => return Next::Ended,
                Event::Quit => return Next::Quit,
                Event::Open(..) | Event::Change(..) | Event::Close(..) | Event::Save(..) => {
                    if let Some(ask) = sync::Ask::of(event) {
                        let _ = self.document(None, ask);
                    }
                }
                // The next run reads the files as they are.
                Event::FilesChanged(..) => {}
                Event::Ask(ask) | Event::Rename(ask, _) => self.ask_idle(ask),
                Event::AskClass(asked) => self.ask_idle(asked.0),
                Event::ImportAgain => self.say(commands::NOT_READY.to_owned()),
                // Nothing waits.
                Event::Cancel(..) => {}
                // No run waits for it.
                Event::AnswerApplyEdit(..) => {}
                // An earlier run's news.
                Event::Frame(..) | Event::ReadEnd(..) | Event::WriteFailed(..) => {}
            }
        }
    }

    /// One process's life, from the gate to its end.
    fn one_run(&mut self) -> Next {
        self.reporter.state(State::Starting);
        let found = match (self.gate)() {
            Ok(found) => found,
            Err(Refused::Because(why)) => {
                self.say(format!("not started: {why}"));
                return Next::NotStarted;
            }
            Err(Refused::Quietly) => return Next::NotStarted,
        };
        self.reporter.found(found.notes, found.said);
        self.left_out = language::LeftOut::lacking(found.lacks);
        // A gate that completes the settings does so at each start, so each run has its own.
        self.start.options = found.options.or(self.start.options.take());
        // Dropped as this returns, once the process has ended.
        let lock = found.lock;
        let run = match self.spawn(&found.executable, &found.args, &found.set, lock.as_ref()) {
            Ok(mut run) => {
                run.importing.first = found.first_import;
                run
            }
            Err(error) => {
                self.say(format!("could not start: {error}"));
                return Next::NotStarted;
            }
        };
        let errors = Arc::clone(&run.stderr);
        let end = self.drive(run);
        self.documents.forget_sent();
        self.diagnosed.clear();
        self.reporter.diagnostics(Diagnosed::Forgotten);
        match end {
            End::Crashed(why) => {
                self.reporter.log(format!("crashed: {why}"));
                self.end_process();
                self.last_errors(&errors);
                match self
                    .crashes
                    .record(Instant::now(), &self.waits.restart_delays)
                {
                    Some(delay) => Next::After(delay),
                    None => {
                        self.say(format!(
                            "stopped after crashing 3 times within 3 minutes, last as it {why}; \
                             lsp-restart starts it again"
                        ));
                        Next::Stopped
                    }
                }
            }
            End::Stopped(after) => {
                self.end_process();
                self.last_errors(&errors);
                match after {
                    After::Ended => Next::Ended,
                    After::Restart(again) => {
                        (self.start, self.gate) = *again;
                        self.crashes.forget();
                        Next::Start
                    }
                }
            }
            End::Quit => Next::Quit,
        }
    }

    /// A message for the person, also in `*LSP*`.
    fn say(&mut self, text: String) {
        self.reporter.log(text.clone());
        self.reporter
            .show(Severity::Error, text, false, Instant::now());
    }

    /// Spawns the process and its pipe threads, and sends `initialize`.
    fn spawn(
        &mut self,
        executable: &Executable,
        args: &[OsString],
        set: &[(String, OsString)],
        lock: Option<&File>,
    ) -> io::Result<Run> {
        let start = &self.start;
        let mut child = spawn_server(start, executable, args, set, lock)?;
        let pipes = match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
            (Some(stdin), Some(stdout), Some(stderr)) => (stdin, stdout, stderr),
            _ => {
                reap(&mut child);
                return Err(io::Error::other("the process has no pipes"));
            }
        };
        self.run += 1;
        let started = pipes::start(start.number, self.run, pipes, &self.sender);
        let (writer, credit, stderr) = match started {
            Ok(threads) => threads,
            Err(error) => {
                reap(&mut child);
                return Err(error);
            }
        };
        self.reporter.log(format!(
            "started {} (process {}) in {}",
            executable.path().display(),
            child.id(),
            start.root.display()
        ));
        *self.child.lock().unwrap_or_else(PoisonError::into_inner) = Some(child);
        let now = Instant::now();
        let mut run = Run {
            id: self.run,
            waits: self.waits,
            writer: Some(writer),
            credit,
            stderr,
            next_id: 1,
            pending: HashMap::new(),
            started: now,
            ready: false,
            tokens: HashMap::new(),
            percent: None,
            flood: Flood::new(now),
            stopping: None,
            output_ended: false,
            diagnostics_dropped: 0,
            diagnostics_said: now,
            look_at: now + LIVENESS_INTERVAL,
            encoding: crate::position::Encoding::Utf16,
            sync: run::NO_SYNC,
            changed: Vec::new(),
            resolves: false,
            last_items: None,
            resolving: None,
            actions: run::Actions::default(),
            renaming: crate::protocol::Renaming::default(),
            pulls: pulls::Pulls::default(),
            formatting: crate::protocol::Formatting::default(),
            hinting: crate::protocol::Hinting::default(),
            implementing: crate::protocol::Implementing::default(),
            build_changed: false,
            importing: importing::Importing::default(),
            classes: HashMap::new(),
            classes_open: Vec::new(),
        };
        let root_uri = uri::from_path(&start.root).unwrap_or_default();
        let root_name = folder_name(&start.root);
        let off = self
            .reloads()
            .then(|| importing::import_off(start.options.as_ref(), &root_uri));
        let params = protocol::initialize_params(&Initialize {
            root_uri: &root_uri,
            root_name: &root_name,
            options: off.as_ref().or(start.options.as_ref()),
            under: (start.section.as_deref()).filter(|_| start.settings_by_section),
            trigger_file: start.trigger_file.as_deref(),
            shows_classes: start.shows_classes == Some(ClassText::Contents),
            snippets: start.snippets,
            root_alone: start.root_alone,
        });
        self.say_codes_left_out();
        // A queue that is empty takes it.
        let _ = run.request(Asked::Initialize, "initialize", params, INITIALIZE_WAIT);
        Ok(run)
    }

    /// The run's loop, until it ends.
    fn drive(&mut self, mut run: Run) -> End {
        let end = loop {
            let now = Instant::now();
            if let Some(end) = self.tick(&mut run, now) {
                break end;
            }
            let wait = run
                .next_deadline()
                .min(self.reporter.flush(now).map_or(run.look_at, |d| now + d))
                .saturating_duration_since(now);
            let event = match self.events.recv_timeout(wait) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break End::Quit,
            };
            if let Some(end) = self.event(&mut run, event) {
                break end;
            }
        };
        run.credit.close();
        drop(run.writer.take());
        self.fail_asks(&mut run);
        if matches!(end, End::Crashed(_)) {
            self.import_cut_off(&run);
        }
        if run.diagnostics_dropped > 0 {
            self.dropped_diagnostics(&mut run);
        }
        end
    }

    /// The standard error's lines not yet in `*LSP*`.
    fn log_errors(&mut self, errors: &pipes::Stderr) {
        let (lines, dropped) = errors.take();
        if dropped > 0 {
            self.reporter
                .log(format!("({dropped} lines of standard error dropped)"));
        }
        for line in lines {
            self.reporter.log(format!("stderr: {line}"));
        }
    }

    /// What the server wrote to its standard error last, often why it ended. Its process is
    /// gone, so the wait is for the error reader alone.
    fn last_errors(&mut self, errors: &pipes::Stderr) {
        errors.wait_for_end(LAST_ERRORS_WAIT);
        self.log_errors(errors);
    }

    /// What is due at `now`: the stderr's lines, the waits of requests and of a stop, and a
    /// look at whether the process ended.
    fn tick(&mut self, run: &mut Run, now: Instant) -> Option<End> {
        // Whole texts that wait for room; while some do, the queue is looked at again soon.
        if let Err(full) = self.send_waiting(run) {
            return Some(End::Crashed(full));
        }
        if self.documents.waiting() {
            run.look_at = run.look_at.min(now + WAITING_POLL);
        }
        self.log_errors(&run.stderr);
        if run.diagnostics_dropped > 0
            && now.duration_since(run.diagnostics_said) >= Duration::from_secs(1)
        {
            run.diagnostics_said = now;
            self.dropped_diagnostics(run);
        }
        for (id, ask) in run.overdue_asks(now) {
            if let Err(full) = self.overdue_ask(run, id, ask) {
                return Some(End::Crashed(full));
            }
        }
        let sent = (self.pulls_tick(run, now)).and_then(|()| Self::close_classes(run));
        if let Err(full) = sent {
            return Some(End::Crashed(full));
        }
        if let Some((asked, _)) = run.overdue(now) {
            run.pending.retain(|_, (_, deadline)| *deadline > now);
            match asked {
                Asked::Ask(_) | Asked::Pull(_) | Asked::Command(_) | Asked::ImportOff => {}
                Asked::Import => return self.imported(run, None).err().map(End::Crashed),
                Asked::Initialize => {
                    return Some(End::Crashed(format!(
                        "did not answer initialize within {} s",
                        INITIALIZE_WAIT.as_secs()
                    )));
                }
                Asked::Shutdown => run.exit(now),
            }
        }
        if let Some((phase, deadline, _)) = &run.stopping
            && *deadline <= now
        {
            match phase {
                Phase::Shutdown => run.exit(now),
                Phase::Exit => {
                    self.signal(Signal::Terminate);
                    if let Some(stopping) = &mut run.stopping {
                        stopping.0 = Phase::Terminate;
                        stopping.1 = now + self.waits.exit;
                    }
                }
                Phase::Terminate => {
                    self.signal(Signal::Kill);
                    return run.stopping.take().map(|(.., after)| End::Stopped(after));
                }
            }
        }
        if run.look_at <= now {
            run.look_at = now + LIVENESS_INTERVAL;
            if self.exited() {
                return Some(match run.stopping.take() {
                    Some((.., after)) => End::Stopped(after),
                    None => End::Crashed("exited".into()),
                });
            }
        }
        None
    }

    /// Handles one event; `Some` when it ends the run.
    fn event(&mut self, run: &mut Run, event: Event) -> Option<End> {
        match event {
            Event::Restart(again) => run.stop(After::Restart(again), Instant::now()),
            Event::ShutDown => run.stop(After::Ended, Instant::now()),
            Event::Quit => {
                self.signal(Signal::Terminate);
                return Some(End::Quit);
            }
            Event::Open(..) | Event::Change(..) | Event::Close(..) | Event::Save(..) => {
                if let Some(ask) = sync::Ask::of(event) {
                    return self.document(Some(run), ask).err().map(End::Crashed);
                }
            }
            Event::FilesChanged(changes) => {
                return self.files_changed(run, changes).err().map(End::Crashed);
            }
            Event::Ask(ask) => return self.ask(run, ask, None).err().map(End::Crashed),
            Event::AskClass(asked) => {
                return self.ask_class(run, *asked).err().map(End::Crashed);
            }
            Event::Rename(ask, name) => {
                return self.ask(run, ask, Some(name)).err().map(End::Crashed);
            }
            Event::ImportAgain => return self.import_again(run).err().map(End::Crashed),
            Event::Cancel(document, kind) => {
                return self
                    .cancel_ask(run, (document, kind))
                    .err()
                    .map(End::Crashed);
            }
            Event::AnswerApplyEdit(token, outcome) => {
                return (self.answer_apply_edit(run, token, outcome))
                    .err()
                    .map(End::Crashed);
            }
            Event::Frame(id, frame) if id == run.id => {
                return self.frame(run, frame).err().map(End::Crashed);
            }
            Event::ReadEnd(id, error) if id == run.id => {
                run.output_ended = true;
                if run.stopping.is_none() {
                    return Some(End::Crashed(pipes::ended(error.as_ref())));
                }
                // Asked to stop: the process's end is looked for at once.
                run.look_at = Instant::now();
            }
            Event::WriteFailed(id, kind) if id == run.id && run.stopping.is_none() => {
                return Some(End::Crashed(format!(
                    "its input could not be written: {kind}"
                )));
            }
            Event::Frame(..) | Event::ReadEnd(..) | Event::WriteFailed(..) => {}
        }
        None
    }
}

/// The name of the folder at `root`, its last component.
fn folder_name(root: &std::path::Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
