//! One `flutter run` (ADR 0343, `flutter run`): found, started, read and stopped on a thread of
//! its own, `oso-flutter-run`, which tells the UI thread what it wrote and how it ended.
//!
//! Must not depend on: the editor or how a frame is drawn; [`Shared::leave`] and [`Shared::end`]
//! alone are for the UI thread, and wait at most as long as they are told.
//!
//! - It starts at the person's command only, for a project whose trust is checked here just
//!   before, from the SDK `find` gives, by absolute path, in the package's directory, with no shell.
//! - **Its stop** (the author, 2026-12-23): an app that runs is asked to stop by `app.stop`, then
//!   its group gets `SIGTERM` after [`Times::grace`] and `SIGKILL` as long after. One not started
//!   yet has its input closed and `SIGTERM` at once. The signals go to its whole group, unlike the
//!   daemon's: what it started builds the app, or is the app. A group is signalled only while
//!   the tool that leads it is not waited for.
//! - **A reload or a restart** is `app.restart`, one at a time: its answer is told once the text
//!   before it is.
//! - Once the tool has ended, all it wrote is read, however long that takes; what it left behind is
//!   read for [`LEFT`] in all, then left running.
//! - Pieces wait unread while the UI thread is behind, so the tool waits on its pipe.
//! - Nothing it writes reaches oso's log, nor do its arguments.

mod heard;
mod piece;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::{ChildStdin, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Child, Signal};
use serde_json::{Value, json};

use super::daemon::Project;
use super::pipes::{Ender, Pipe, Stream};
use super::tool;
use super::wire::{self, Lines};
use heard::{Ear, Heard};
pub(super) use piece::Piece;

/// How often the text waiting goes on, and a run that is stopping is looked at.
const TICK: Duration = Duration::from_millis(30);
/// How often a run that says nothing is looked at, as its tool can end while what it started
/// holds its output.
const LOOK: Duration = Duration::from_secs(1);
/// How long what the tool left behind is read.
const LEFT: Duration = Duration::from_millis(200);
/// The most bytes of text in one piece handed on.
const MAX_PIECE: usize = 64 * 1024;
/// The most pieces handed on and not yet taken by the UI thread.
const IN_FLIGHT: usize = 16;

/// How long things may take.
#[derive(Debug, Clone, Copy)]
pub(super) struct Times {
    /// From `app.stop` to `SIGTERM`, and from that to `SIGKILL`.
    pub(super) grace: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(5),
        }
    }
}

/// What a run is started with.
pub(super) struct Start {
    pub(super) project: Project,
    /// The package's directory.
    pub(super) directory: PathBuf,
    /// The device's id.
    pub(super) device: String,
    /// What the person gave besides.
    pub(super) arguments: Vec<String>,
}

/// What a run's thread tells the UI thread.
#[derive(Debug)]
pub(crate) enum Ran {
    /// The SDK it is started from.
    From(PathBuf),
    /// The app runs.
    Started,
    /// Whole lines for its log.
    Text(Piece),
    /// The reload asked for last, or with `full` the restart, is done, or why not; `took` is how
    /// long it took.
    Reloaded {
        full: bool,
        result: Result<(), String>,
        took: Duration,
    },
    Ended(Ended),
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ended {
    /// It did not start, and why.
    NotStarted(String),
    /// The person ended it, its log went, or its project is no longer trusted.
    Stopped,
    /// By itself, with no error.
    Done,
    /// By itself, and how.
    Failed(String),
}

enum Input {
    Stop,
    /// Reload the app, or restart it.
    Reload {
        full: bool,
    },
    /// oso exits: the app is asked to stop, and the tool's input closes.
    Leave,
    Out(Vec<u8>),
    Err(Vec<u8>),
    /// The tool ended, and all it wrote in one of its streams came before this.
    Drained,
    /// One of its two streams ended.
    Closed,
}

/// What the UI thread and the run's thread share.
#[derive(Default)]
struct Shared {
    child: Mutex<Slot>,
    ended: Condvar,
    /// The pieces handed on and not yet taken.
    in_flight: AtomicUsize,
}

#[derive(Default)]
struct Slot {
    child: Option<Child>,
    /// oso exits: one that starts after all is ended at once.
    leaving: bool,
    /// The thread is done.
    over: bool,
}

impl Shared {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends `signal` to the tool's group, if the tool was not waited for yet.
    fn signal(&self, signal: Signal) {
        if let Some(child) = &mut self.slot().child {
            let _ = child.signal_group(signal);
        }
    }
}

/// A run, as the UI holds it.
pub(super) struct Handle {
    input: Sender<Input>,
    shared: Arc<Shared>,
}

impl Handle {
    /// Ends the run, by the rule of the module; asking again changes nothing.
    pub(super) fn stop(&self) {
        let _ = self.input.send(Input::Stop);
    }

    /// Has the app's code reloaded, or with `full` the app restarted: [`Ran::Reloaded`] tells how
    /// it went, unless the run ends first.
    pub(super) fn reload(&self, full: bool) {
        let _ = self.input.send(Input::Reload { full });
    }

    /// The UI thread took a piece of text.
    pub(super) fn taken(&self) {
        self.shared.in_flight.fetch_sub(1, Ordering::SeqCst);
    }

    /// At oso's exit: has the app asked to stop and the tool's input closed, waiting for nothing.
    pub(super) fn leave(&self) {
        self.shared.slot().leaving = true;
        let _ = self.input.send(Input::Leave);
    }

    /// After [`Handle::leave`]: waits until `until` for the run's end, then sends its group
    /// `SIGTERM`.
    pub(super) fn end(&self, until: Instant) {
        let mut slot = self.shared.slot();
        while !slot.over {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            slot = (self.shared.ended.wait_timeout(slot, left))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if !slot.over
            && let Some(child) = &mut slot.child
        {
            let _ = child.signal_group(Signal::Terminate);
        }
    }
}

/// Starts the thread of `start`, which hands `tell` what happens.
pub(super) fn start(
    start: Start,
    times: Times,
    tell: impl Fn(Ran) + Send + 'static,
) -> io::Result<Handle> {
    let (input, waiting) = mpsc::channel();
    let shared = Arc::new(Shared::default());
    let (theirs, sender) = (Arc::clone(&shared), input.clone());
    thread::Builder::new()
        .name("oso-flutter-run".into())
        .spawn(move || {
            let ended = match Runner::begin(&start, times, &sender, &theirs, &tell) {
                Ok(runner) => runner.run(&waiting),
                Err(why) => Ended::NotStarted(why),
            };
            theirs.slot().over = true;
            theirs.ended.notify_all();
            tell(Ran::Ended(ended));
        })?;
    Ok(Handle { input, shared })
}

/// A reload or a restart not answered yet, by its request's number.
struct Reloading {
    id: u64,
    full: bool,
    asked: Instant,
}

/// A run asked to end.
struct Stopping {
    /// When the next signal is due.
    due: Instant,
    terminated: bool,
}

struct Runner<'a> {
    shared: &'a Shared,
    times: Times,
    tell: &'a (dyn Fn(Ran) + Send),
    stdin: Option<ChildStdin>,
    /// Its output and its errors.
    streams: [(Stream, Ender); 2],
    lines: [Lines; 2],
    ear: Ear,
    open: usize,
    /// Those of which not all the tool wrote is known to be read.
    undrained: usize,
    /// The pieces not read yet, each of the stream of this number.
    pieces: VecDeque<(usize, Vec<u8>)>,
    /// Text not handed on yet.
    text: Piece,
    sent: Instant,
    /// The app's id, whether its code can be reloaded, and whether it runs.
    app: Option<String>,
    reloads: bool,
    started: bool,
    /// How many requests were made.
    requests: u64,
    reloading: Option<Reloading>,
    stopping: Option<Stopping>,
}

impl<'a> Runner<'a> {
    fn begin(
        start: &Start,
        times: Times,
        input: &Sender<Input>,
        shared: &'a Shared,
        tell: &'a (dyn Fn(Ran) + Send),
    ) -> Result<Self, String> {
        let ear = Ear::new()?;
        let project = &start.project;
        let found = project.flutter()?;
        tell(Ran::From(found.sdk.clone()));
        let fixed = ["--suppress-analytics", "--no-version-check", "run"];
        let device = ["--machine", "-d", &start.device];
        let args: Vec<OsString> = (fixed.into_iter().chain(device))
            .chain(start.arguments.iter().map(String::as_str))
            .map(OsString::from)
            .collect();
        let mut child = tool::spawn(
            &found,
            &args,
            &start.directory,
            &project.trust,
            &project.env,
        )?;
        let stdin = child.stdin.take();
        match (child.stdout.take(), child.stderr.take()) {
            (Some(stdout), Some(stderr)) => {
                let out = stream("oso-flutter-out", stdout, input, Input::Out);
                let err = stream("oso-flutter-err", stderr, input, Input::Err);
                match (out, err) {
                    (Ok(out), Ok(err)) => {
                        let mut slot = shared.slot();
                        if slot.leaving {
                            let _ = child.signal_group(Signal::Terminate);
                        }
                        slot.child = Some(child);
                        drop(slot);
                        Ok(Self {
                            shared,
                            times,
                            tell,
                            stdin,
                            streams: [out, err],
                            lines: Default::default(),
                            ear,
                            open: 2,
                            undrained: 2,
                            pieces: VecDeque::new(),
                            text: Piece::default(),
                            sent: Instant::now(),
                            app: None,
                            reloads: false,
                            started: false,
                            requests: 0,
                            reloading: None,
                            stopping: None,
                        })
                    }
                    (Err(e), _) | (_, Err(e)) => Err(not_read(&mut child, &e.to_string())),
                }
            }
            _ => Err(not_read(&mut child, "no output")),
        }
    }

    /// Carries the run to its end.
    fn run(mut self, waiting: &Receiver<Input>) -> Ended {
        // How, and until when what it left is read.
        let mut ended: Option<(Result<ExitStatus, String>, Instant)> = None;
        loop {
            match waiting.recv_timeout(self.wait(ended.is_some())) {
                Ok(input) => self.take(input),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
            self.read_pieces();
            self.hand_on(false);
            if ended.is_none() {
                self.signal_if_due();
                ended = self.exited().map(|how| (how, Instant::now() + LEFT));
                if ended.is_some() {
                    self.streams.iter().for_each(|(_, end)| end.tool_ended());
                }
            }
            let Some((how, until)) = &mut ended else {
                continue;
            };
            if self.behind() {
                // Its last words wait for the UI thread.
                *until = Instant::now() + LEFT;
                continue;
            }
            let left = self.undrained == 0 && Instant::now() >= *until;
            if (self.open == 0 && self.pieces.is_empty()) || left {
                let how = how.clone();
                self.finish();
                return self.how_ended(how);
            }
        }
    }

    /// How long to sleep with nothing told.
    fn wait(&self, ended: bool) -> Duration {
        let soon = ended
            || self.stopping.is_some()
            || self.open == 0
            || !self.text.text.is_empty()
            || !self.pieces.is_empty();
        if soon { TICK } else { LOOK }
    }

    /// Whether the UI thread has not taken what it was handed.
    fn behind(&self) -> bool {
        self.shared.in_flight.load(Ordering::SeqCst) >= IN_FLIGHT
    }

    fn take(&mut self, input: Input) {
        match input {
            Input::Stop => self.stop(),
            Input::Reload { full } => self.reload(full),
            Input::Leave => {
                self.ask_to_stop();
                self.stdin = None;
            }
            Input::Out(piece) => self.pieces.push_back((0, piece)),
            Input::Err(piece) => self.pieces.push_back((1, piece)),
            Input::Drained => self.undrained = self.undrained.saturating_sub(1),
            Input::Closed => self.open = self.open.saturating_sub(1),
        }
    }

    /// Asks the app to stop, if it runs and the tool takes it; whether it was asked.
    fn ask_to_stop(&mut self) -> bool {
        let app = self.app.clone();
        self.started && self.ask("app.stop", json!({ "appId": app })).is_some()
    }

    /// Asks the tool to do `method`; the request's number, if it takes it.
    fn ask(&mut self, method: &str, params: Value) -> Option<u64> {
        self.requests += 1;
        let line = wire::request(self.requests, method, Some(params));
        let taken = self.stdin.as_mut()?.write_all(&line).is_ok();
        taken.then_some(self.requests)
    }

    fn reload(&mut self, full: bool) {
        if self.stopping.is_some() || self.reloading.is_some() {
            return;
        }
        let asked = Instant::now();
        let params = json!({
            "appId": self.app, "fullRestart": full, "pause": false, "reason": "manual",
        });
        let refused = if !self.started {
            "it does not run yet"
        } else if !self.reloads {
            "this device takes no new code"
        } else if let Some(id) = self.ask("app.restart", params) {
            self.reloading = Some(Reloading { id, full, asked });
            return;
        } else {
            "Flutter's tool takes no more requests"
        };
        self.reloaded(full, Err(refused.to_owned()), Duration::ZERO);
    }

    fn reloaded(&mut self, full: bool, result: Result<(), String>, took: Duration) {
        // What the tool said on the way goes first.
        self.hand_on(true);
        (self.tell)(Ran::Reloaded { full, result, took });
    }

    fn stop(&mut self) {
        if self.stopping.is_some() {
            return;
        }
        let asked = self.ask_to_stop();
        self.stopping = Some(Stopping {
            due: Instant::now() + self.times.grace,
            terminated: !asked,
        });
        if !asked {
            self.terminate();
        }
    }

    fn terminate(&mut self) {
        self.stdin = None;
        self.shared.signal(Signal::Terminate);
    }

    fn signal_if_due(&mut self) {
        let now = Instant::now();
        let Some(stopping) = self.stopping.as_mut().filter(|s| now >= s.due) else {
            return;
        };
        stopping.due = now + self.times.grace;
        if std::mem::replace(&mut stopping.terminated, true) {
            self.shared.signal(Signal::Kill);
        } else {
            self.terminate();
        }
    }

    /// How the tool ended, if it has.
    fn exited(&self) -> Option<Result<ExitStatus, String>> {
        let mut slot = self.shared.slot();
        // One that cannot be asked about is gone too.
        (slot.child.as_mut()?.try_wait())
            .map_err(|e| e.to_string())
            .transpose()
    }

    /// Reads the pieces there are, as long as the UI thread takes what they say.
    fn read_pieces(&mut self) {
        while self.text.text.len() < MAX_PIECE
            && !self.behind()
            && let Some((of, piece)) = self.pieces.pop_front()
        {
            self.read(of, &piece);
            self.streams[of].0.handled();
        }
    }

    fn read(&mut self, of: usize, piece: &[u8]) {
        let mut heard = Vec::new();
        self.lines[of].feed(piece, |line| heard.push(self.ear.hear_of(of, line)));
        for heard in heard {
            self.heard(heard);
        }
        for _ in 0..self.lines[of].take_dropped() {
            self.text.push("(oso left out a line longer than 4 MiB)\n");
        }
    }

    fn heard(&mut self, heard: Heard) {
        match heard {
            Heard::Nothing => {}
            Heard::Begun { app, reloads } => (self.app, self.reloads) = (Some(app), reloads),
            Heard::Started => {
                if !std::mem::replace(&mut self.started, true) {
                    (self.tell)(Ran::Started);
                }
            }
            Heard::Text(text) => self.text.push(&text),
            Heard::Error(text) => self.text.push_error(&text),
            Heard::Answer { id, result } => {
                if let Some(done) = self.reloading.take_if(|reloading| reloading.id == id) {
                    self.reloaded(done.full, result, done.asked.elapsed());
                } else if let Err(why) = result {
                    self.text.push_error(&format!("{why}\n"));
                }
            }
        }
    }

    /// Hands on the text there is, a piece at a time: with `all` whatever waits, else as the UI
    /// thread takes it.
    fn hand_on(&mut self, all: bool) {
        if !all && self.sent.elapsed() < TICK && self.text.text.len() < MAX_PIECE {
            return;
        }
        while !self.text.text.is_empty() && (all || !self.behind()) {
            let piece = self.text.take(MAX_PIECE);
            self.shared.in_flight.fetch_add(1, Ordering::SeqCst);
            (self.tell)(Ran::Text(piece));
            self.sent = Instant::now();
        }
    }

    /// Reads and hands on all that is left.
    fn finish(&mut self) {
        while let Some((of, piece)) = self.pieces.pop_front() {
            self.read(of, &piece);
        }
        for of in 0..self.lines.len() {
            if let Some(line) = self.lines[of].rest() {
                self.heard(self.ear.hear_of(of, &line));
            }
        }
        self.hand_on(true);
    }

    fn how_ended(&self, how: Result<ExitStatus, String>) -> Ended {
        match how {
            _ if self.stopping.is_some() => Ended::Stopped,
            Ok(status) if status.success() => Ended::Done,
            Ok(status) => Ended::Failed(status.to_string()),
            Err(why) => Ended::Failed(why),
        }
    }
}

fn stream(
    name: &str,
    from: impl Pipe,
    input: &Sender<Input>,
    piece: fn(Vec<u8>) -> Input,
) -> io::Result<(Stream, Ender)> {
    let (pieces, drained, end) = (input.clone(), input.clone(), input.clone());
    Stream::read_past_end(
        name,
        from,
        move |read| pieces.send(piece(read)).is_ok(),
        move || drop(drained.send(Input::Drained)),
        move || drop(end.send(Input::Closed)),
    )
}

/// Ends `child`, whose output cannot be read; why, for a person.
fn not_read(child: &mut Child, why: &str) -> String {
    let _ = child.signal_group(Signal::Kill);
    let _ = child.wait();
    format!("flutter's output could not be read: {why}")
}

#[cfg(all(test, unix))]
mod tests;
