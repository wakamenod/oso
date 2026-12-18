//! A host's life (ADR 0312, sections 2 to 5): its start, its sandbox, then one thread that owns
//! the log and decides, told by the others what came.
//!
//! Must not depend on: the stream's own format; it moves lines and parses none.
//!
//! - The first owner is the oso that started the host, proven by the inherited pair alone; a
//!   later one is judged by `proof` before the decider sees it, and is refused while there is
//!   an owner.
//! - A new owner gets the host's hello, then every line the log keeps, then the live lines.
//! - A peer that only looks (step 6a) is told what the host is; it is never an owner, and the
//!   host stays orphaned or owned as it was, its orphan timeout running on.
//! - The host ends once its owner acks `claude`'s end; after the orphan timeout with no owner;
//!   or at `SIGTERM`. Before the last two it ends `claude` as a stop does: its input closed,
//!   `SIGTERM` to its group, `SIGKILL` after the grace.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::time::{Duration, Instant};

use oso_platform::control::{ControlStream, Cut};
use oso_platform::process::{Child, Signal as ProcessSignal, take_termination};

use crate::limits::{LOOK_AGAIN, ORPHAN_TIMEOUT, QUIET_PEER, STOP_GRACE};
use crate::log::Log;
use crate::proof::Expected;
use crate::start::{Started, read_start, start};
use crate::wire::{
    Claude, End, FromHost, Hello, Kind, Line, Looked, Refusal, Signal, Spec, StateDir, ToHost,
    VERSIONS, write_frame,
};

#[cfg(test)]
mod tests;
mod threads;

use threads::{Event, Gate};

/// The exit statuses before the host serves: no channel at descriptor 3, no sandbox, a start
/// that was not one, a start that failed, signals not taken, a start in versions this build
/// does not share, and its own signature unreadable.
const NO_CHANNEL: u8 = 2;
const NO_SANDBOX: u8 = 3;
const MALFORMED: u8 = 4;
const NOT_STARTED: u8 = 5;
const NO_SIGNALS: u8 = 6;
const NO_VERSION: u8 = 7;
const NO_SIGNATURE: u8 = 8;

/// How often an ended output's process is asked whether it has ended.
const REAP_POLL: Duration = Duration::from_millis(50);

/// The events waiting for the decider: past this, the threads wait.
const EVENTS: usize = 64;

/// Runs a host, as [`crate::run`] says; its exit status.
pub(crate) fn run() -> u8 {
    // Before any thread starts, so that every thread leaves `SIGTERM` to the waiter.
    let Ok(termination) = take_termination() else {
        return NO_SIGNALS;
    };
    let Ok(mut first) = ControlStream::inherited() else {
        return NO_CHANNEL;
    };
    let spec = match read_start(&mut first) {
        Ok(spec) => spec,
        Err(why) => {
            refuse(&mut first, why);
            return if why == Refusal::Version {
                NO_VERSION
            } else {
                MALFORMED
            };
        }
    };
    // Every later owner is judged against the host's own signature: a host that cannot read it
    // could never be attached once its first owner went, so it starts nothing.
    if !reads_own_signature() {
        return NO_SIGNATURE;
    }
    let Ok(Started {
        mut child,
        started_ns,
        listener,
    }) = start(&spec)
    else {
        return NOT_STARTED;
    };
    if enter_sandbox().is_err() {
        stop_and_reap(&mut child);
        return NO_SANDBOX;
    }
    let (sender, events) = mpsc::sync_channel(EVENTS);
    let expected = Expected {
        oso: PathBuf::from(OsStr::from_bytes(&spec.oso)),
        claude: child.id(),
        state_dir: spec.state_dir,
    };
    let gate = Gate::new();
    let input = wire_up(&mut child, &gate, &sender);
    threads::accept(listener, expected, sender.clone());
    threads::wait_termination(termination, sender.clone());
    let mut host = Host::new(&spec, child, started_ns, input, gate, sender);
    host.attach(first);
    host.serve(&events)
}

/// Starts the threads over `claude`'s pipes, and returns the sender of its input.
fn wire_up(
    child: &mut Child,
    gate: &Arc<Gate>,
    events: &SyncSender<Event>,
) -> Option<Sender<Vec<u8>>> {
    if let Some(stdout) = child.stdout.take() {
        threads::read_output(stdout, gate.clone(), events.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        threads::read_stderr(stderr, events.clone());
    }
    let stdin = child.stdin.take()?;
    let (lines, taken) = mpsc::channel();
    threads::write_input(stdin, taken, events.clone());
    Some(lines)
}

/// Whether this process can read its own signature, as each judgment of a later owner does.
#[cfg(target_os = "macos")]
fn reads_own_signature() -> bool {
    oso_platform::signature::own_signer().is_ok()
}

/// No peer is proven by a signature elsewhere (`proof`), so there is nothing to read.
#[cfg(not(target_os = "macos"))]
fn reads_own_signature() -> bool {
    true
}

#[cfg(target_os = "macos")]
fn enter_sandbox() -> std::io::Result<()> {
    oso_platform::sandbox::enter(oso_platform::sandbox::Profile::SessionHost)
}

/// No host runs on Linux before its step (ADR 0312, step 8); its tests run unsandboxed.
#[cfg(not(target_os = "macos"))]
fn enter_sandbox() -> std::io::Result<()> {
    Ok(())
}

fn refuse(stream: &mut ControlStream, why: Refusal) {
    let _ = stream.set_write_timeout(Some(QUIET_PEER));
    let _ = write_frame(stream, &FromHost::Refused(why).to_bytes());
}

/// Ends `child` as a stop does and waits for it, at most the grace and then `SIGKILL`.
fn stop_and_reap(child: &mut Child) {
    drop(child.stdin.take());
    let _ = child.signal_group(ProcessSignal::Terminate);
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(REAP_POLL);
    }
    let _ = child.signal_group(ProcessSignal::Kill);
    let _ = child.wait();
}

/// The orphan timeout: [`ORPHAN_TIMEOUT`], or in tests what the test asks.
fn orphan_timeout() -> Duration {
    #[cfg(test)]
    if let Some(ms) = std::env::var(tests::ORPHAN_MS)
        .ok()
        .and_then(|ms| ms.parse().ok())
    {
        return Duration::from_millis(ms);
    }
    ORPHAN_TIMEOUT
}

/// The owner: one connection at a time.
struct Owner {
    id: u64,
    stream: ControlStream,
    /// Ends its reader, which reads on this end of the connection (ADR 0312, "Reading a
    /// connection", as amended).
    cut: Cut,
    /// Its process ID, if the system said it.
    pid: Option<u32>,
}

/// Why the host ends once `claude` has: its end acked by an owner, or not waited for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// Once an owner acks the end.
    Acked,
    /// As soon as `claude` has ended: `SIGTERM`, or the orphan timeout.
    Now,
}

struct Host {
    log: Log,
    session: String,
    /// The state directory and executable of the oso that started it, which a look is told.
    state_dir: StateDir,
    oso: Vec<u8>,
    blob: Vec<u8>,
    child: Child,
    started_ns: u64,
    end: Option<End>,
    out_open: bool,
    err_open: bool,
    input: Option<Sender<Vec<u8>>>,
    gate: Arc<Gate>,
    events: SyncSender<Event>,
    owner: Option<Owner>,
    next_id: u64,
    /// Since when the host has had no owner.
    orphaned: Option<Instant>,
    /// How long it waits with no owner: [`orphan_timeout`], or less if an owner asked.
    orphan_after: Duration,
    /// When the stop's `SIGTERM` went, and whether `SIGKILL` has.
    stopping: Option<(Instant, bool)>,
    ending: Ending,
}

impl Host {
    fn new(
        spec: &Spec,
        child: Child,
        started_ns: u64,
        input: Option<Sender<Vec<u8>>>,
        gate: Arc<Gate>,
        events: SyncSender<Event>,
    ) -> Self {
        Self {
            log: Log::new(),
            session: spec.session.clone(),
            state_dir: spec.state_dir,
            oso: spec.oso.clone(),
            blob: spec.blob.clone(),
            child,
            started_ns,
            end: None,
            out_open: true,
            err_open: true,
            input,
            gate,
            events,
            owner: None,
            next_id: 1,
            orphaned: None,
            orphan_after: orphan_timeout(),
            stopping: None,
            ending: Ending::Acked,
        }
    }

    /// Serves until the host ends; its exit status.
    fn serve(&mut self, events: &Receiver<Event>) -> u8 {
        loop {
            let event = match self.timeout() {
                Some(wait) => match events.recv_timeout(wait) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return 1,
                },
                None => match events.recv() {
                    Ok(event) => Some(event),
                    Err(_) => return 1,
                },
            };
            if let Some(event) = event {
                self.on(event);
            }
            self.tick();
            self.gate.set(self.log.full());
            if self.end.is_some() && (self.ending == Ending::Now || self.log.all_acked()) {
                return 0;
            }
        }
    }

    /// How long to wait for the next event, at most: `None` for as long as it takes.
    fn timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        let mut wait: Option<Duration> = None;
        let mut sooner = |at: Instant| {
            let left = at.saturating_duration_since(now);
            wait = Some(wait.map_or(left, |w| w.min(left)));
        };
        if self.end.is_none() && (self.stopping.is_some() || (!self.out_open && !self.err_open)) {
            sooner(now + REAP_POLL);
        }
        if let Some((at, false)) = self.stopping {
            sooner(at + STOP_GRACE);
        }
        if let Some(since) = self.orphaned {
            sooner(since + self.orphan_after);
        }
        wait
    }

    fn on(&mut self, event: Event) {
        match event {
            Event::Out(line) => {
                self.gate.logged(line.len());
                self.log_line(Kind::Out, line);
            }
            Event::Skipped(bytes) => self.log_line(Kind::Skipped { bytes }, Vec::new()),
            Event::OutEnded => self.out_open = false,
            Event::Err(piece) => self.log_line(Kind::Err, piece),
            Event::ErrEnded => self.err_open = false,
            Event::Written(line) => self.log_line(Kind::In, line),
            Event::InputFailed => self.input = None,
            Event::Candidate { stream } => {
                if self.owner.is_some() {
                    let mut stream = stream;
                    refuse(&mut stream, Refusal::Busy);
                } else {
                    self.attach(stream);
                }
            }
            Event::Look { reply } => {
                let _ = reply.try_send(self.looked());
            }
            Event::Frame { id, frame } => {
                if self.owner.as_ref().is_some_and(|owner| owner.id == id) {
                    self.on_frame(frame);
                }
            }
            Event::Gone { id } => {
                if self.owner.as_ref().is_some_and(|owner| owner.id == id) {
                    self.orphan();
                }
            }
            Event::Terminate => {
                self.ending = Ending::Now;
                self.stop();
            }
        }
    }

    /// What the deadlines and `claude`'s end ask, whatever came.
    fn tick(&mut self) {
        let now = Instant::now();
        if self.end.is_none()
            && (self.stopping.is_some() || (!self.out_open && !self.err_open))
            && let Ok(Some(status)) = self.child.try_wait()
        {
            let end = end_of(status);
            self.end = Some(end);
            self.input = None;
            self.log_line(Kind::End(end), Vec::new());
        }
        if let Some((at, false)) = self.stopping
            && self.end.is_none()
            && now >= at + STOP_GRACE
        {
            let _ = self.child.signal_group(ProcessSignal::Kill);
            self.stopping = Some((at, true));
        }
        if let Some(since) = self.orphaned
            && now >= since + self.orphan_after
        {
            self.ending = Ending::Now;
            self.stop();
        }
    }

    fn on_frame(&mut self, frame: ToHost) {
        match frame {
            ToHost::Input(line) => {
                if let Some(input) = &self.input {
                    let _ = input.send(line);
                }
            }
            ToHost::Ack(seq) => self.log.ack(seq),
            ToHost::Pin(seq) => {
                self.log.pin(seq);
            }
            ToHost::Unpin(seq) => self.log.unpin(seq),
            ToHost::Floor(seq) => self.log.set_floor(seq),
            ToHost::Blob(blob) => self.blob = blob,
            ToHost::Signal { signal, group } => {
                // Once `claude` is reaped, its ID and group may be another's: nothing is sent.
                if self.end.is_none() {
                    let _ = match (signal, group) {
                        (Signal::Interrupt, true) => {
                            self.child.signal_group(ProcessSignal::Interrupt)
                        }
                        (Signal::Terminate, true) => {
                            self.child.signal_group(ProcessSignal::Terminate)
                        }
                        (Signal::Kill, true) => self.child.signal_group(ProcessSignal::Kill),
                        (Signal::Interrupt, false) => self.child.interrupt(),
                        (Signal::Terminate, false) => self.child.terminate(),
                        (Signal::Kill, false) => self.child.kill(),
                    };
                }
            }
            ToHost::CloseInput => self.input = None,
            ToHost::Stop => self.stop(),
            ToHost::Detach => self.orphan(),
            // Shorter only: no owner keeps a host longer than the ADR's timeout.
            ToHost::Orphan(ms) => {
                self.orphan_after = self.orphan_after.min(Duration::from_millis(ms));
            }
            // Only the first frame of a connection, and the owner's was taken.
            ToHost::Start(_) | ToHost::Hello(_) | ToHost::Look { .. } => {}
        }
    }

    /// Ends `claude` as a stop does, once.
    fn stop(&mut self) {
        self.input = None;
        if self.stopping.is_none() && self.end.is_none() {
            let _ = self.child.signal_group(ProcessSignal::Terminate);
            self.stopping = Some((Instant::now(), false));
        }
    }

    /// Logs a line and passes it to the owner, who loses the connection if it cannot take it.
    fn log_line(&mut self, kind: Kind, bytes: Vec<u8>) {
        let line = self.log.push(kind, bytes);
        self.send(&FromHost::Line(line));
    }

    fn send(&mut self, frame: &FromHost) {
        let Some(owner) = &mut self.owner else {
            return;
        };
        if write_frame(&mut owner.stream, &frame.to_bytes()).is_err() {
            self.orphan();
        }
    }

    /// How long the host has had no owner, in milliseconds; 0 while it has one.
    fn orphaned_ms(&self) -> u64 {
        self.orphaned.map_or(0, |since| {
            u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
        })
    }

    /// `claude` as a hello or a look says it: running, by its ID and start, or how it ended.
    fn claude(&self) -> Claude {
        match self.end {
            Some(end) => Claude::Ended(end),
            None => Claude::Running {
                pid: self.child.id(),
                started_ns: self.started_ns,
            },
        }
    }

    /// What a look is told: what the host is, and nothing of what it keeps.
    fn looked(&self) -> Looked {
        Looked {
            versions: VERSIONS,
            session: self.session.clone(),
            state_dir: self.state_dir,
            oso: self.oso.clone(),
            claude: self.claude(),
            owner: self.owner.as_ref().and_then(|owner| owner.pid),
            orphaned_ms: self.orphaned_ms(),
        }
    }

    /// Makes `stream` the owner: the hello, every line kept, then its frames are read.
    fn attach(&mut self, mut stream: ControlStream) {
        let orphaned_ms = self.orphaned_ms();
        let Ok((reading, cut)) = stream.rereading(LOOK_AGAIN) else {
            return;
        };
        if stream.set_write_timeout(Some(QUIET_PEER)).is_err() {
            return;
        }
        let hello = FromHost::Hello(Hello {
            versions: VERSIONS,
            session: self.session.clone(),
            claude: self.claude(),
            blob: self.blob.clone(),
            floor: self.log.floor(),
            pins: self.log.pins(),
            orphaned_ms,
        });
        let replay: Vec<Line> = self.log.replay().cloned().collect();
        let sent = std::iter::once(hello)
            .chain(replay.into_iter().map(FromHost::Line))
            .try_for_each(|frame| write_frame(&mut stream, &frame.to_bytes()));
        if sent.is_err() {
            stream.shutdown();
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        threads::read_owner(id, reading, self.events.clone());
        let pid = stream.peer().process.map(|process| process.pid());
        self.owner = Some(Owner {
            id,
            stream,
            cut,
            pid,
        });
        self.orphaned = None;
    }

    /// The owner is gone, on purpose or not: the host is orphaned.
    fn orphan(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.cut.cut();
        }
        self.orphaned.get_or_insert_with(Instant::now);
    }
}

fn end_of(status: std::process::ExitStatus) -> End {
    use std::os::unix::process::ExitStatusExt as _;
    match (status.code(), status.signal()) {
        (Some(code), _) => End::Code(code),
        (None, Some(signal)) => End::Signal(signal),
        (None, None) => End::Unknown,
    }
}
