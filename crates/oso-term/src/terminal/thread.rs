//! A terminal's thread (ADR 0120, Q4): it makes the engine, opens the PTY and starts the child
//! in it, and then reads at most 64 KiB at a time, parses for at most 4 ms (and at most 1 MiB)
//! before it looks at the UI's requests again, encodes and writes what is queued, judges each
//! effect, looks at the PTY's flags for a password prompt around input and output (Q17), and
//! at the same looks whether a job holds its foreground (ADR 0133), and sends a snapshot when the last one was taken and no synchronized update holds it back,
//! nor output that has not settled (`settle`),
//! with the live screen's rows while the view is scrolled back, as the UI asked (`live`), and
//! a copy when it asks (`copy`, ADR 0203). When the PTY ends it reaps the child and sends the end.
//!
//! Must not depend on: the UI thread's state; it shares only the channels and `Shared`.

mod copy;
mod echo;
mod handoff;
mod hold;
mod inputs;
mod judge;
mod live;
mod pointer;
mod settle;
mod write;

use std::collections::VecDeque;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitStatus;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use oso_platform::process::pty::{self, Master, Size, Wakeup};
use oso_platform::process::{self as spawning, Child, Sink, Source, Spawn};

use super::halted::HELD_MAX;
use super::{Input, Request, Shared, Start};
use crate::engine::ghostty::Ghostty;
use crate::engine::{Effect, Engine};
use crate::event::{End, Event};
use crate::limits::{self, Waits};
use crate::policy;
use crate::snapshot::{Row, Snapshot};
use echo::EchoWatch;
pub(super) use handoff::adopt;
pub(super) use hold::Hold;
pub(super) use inputs::Inputs;
pub(super) use judge::{judge, keep};
pub(super) use live::Live;
use settle::Settle;
use write::Chunk;

/// How often, and for how long, a child is looked for after the PTY ended.
const REAP_EVERY: Duration = Duration::from_millis(50);
const REAP_FOR: Duration = Duration::from_secs(2);

/// Runs a terminal to its end, and sends the end as the last snapshot's event, whatever
/// holds snapshots back. A synchronized update holds them for at most
/// `waits.hold`, and output still coming for at most `waits.most`. With `halts` the child is left
/// halted before its first instruction.
pub(super) fn run(start: Start, waits: Waits, halts: bool, channels: Channels<'_>) {
    let size = limits::clamp(start.size);
    let mut last = Snapshot::new(size);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let opened = Running::open(start, size, waits, halts, channels);
        // The pid is set if the child runs: a caller waiting for it goes on now.
        channels.shared.mark_started();
        let mut running = opened?;
        let end = running.run();
        if running.released() {
            // The next instance has the terminal: its child is not waited for here, and the
            // system takes it over once this instance exits.
            drop(running.child.take());
            running.channels.shared.pid.store(0, Ordering::Release);
            return Ok(None);
        }
        last = running.finish();
        if running.detached {
            // No one waits for the end: the child is left to a reaper at once.
            running.ends_held();
            if let Some(child) = running.child.take() {
                running.channels.shared.pid.store(0, Ordering::Release);
                reap_later(child);
            }
        }
        Ok(Some(match end {
            End::Closed => running.reap().map_or(End::Closed, End::Exited),
            other => other,
        }))
    }));
    // A start that panicked started nothing: no one waits for it any longer.
    channels.shared.mark_started();
    send_end(outcome, last, channels);
}

/// Sends the end as the last snapshot's event, unless the terminal was released.
fn send_end(
    outcome: std::thread::Result<io::Result<Option<End>>>,
    mut last: Snapshot,
    channels: Channels<'_>,
) {
    let end = match outcome {
        Ok(Ok(None)) => return,
        Ok(Ok(Some(end))) => end,
        Ok(Err(error)) => End::Failed(error),
        Err(_) => End::Failed(io::Error::other("the terminal's thread failed")),
    };
    log::debug!("a terminal ended: {end:?}");
    last.events.push(Event::Ended(end));
    // The end goes even with a snapshot in flight; nothing follows it.
    if channels.snapshots.send(last).is_ok() {
        (channels.wake)();
    }
}

/// What the thread shares with the handle.
#[derive(Clone, Copy)]
pub(super) struct Channels<'a> {
    pub wakeup: &'a Wakeup,
    pub requests: &'a mpsc::Receiver<Request>,
    pub snapshots: &'a mpsc::Sender<Snapshot>,
    pub shared: &'a Shared,
    pub wake: &'a dyn Fn(),
}

/// How a read slice ended.
enum Slice {
    /// The PTY would block: nothing more to read now.
    Drained,
    /// The slice's time or bytes ran out, or the UI wants something: more may wait.
    Cut,
    /// The PTY ended.
    Ended,
}

/// Whether the last look saw a job in the terminal's foreground, and what the last snapshot
/// said of it.
#[derive(Default)]
struct Job {
    seen: bool,
    said: bool,
}

/// A running terminal, on its thread.
struct Running<'a> {
    master: Master,
    child: Option<Child>,
    /// The child was left halted, and its number is held until a debugger has it.
    halts: bool,
    engine: Ghostty,
    channels: Channels<'a>,
    /// Replies to the program, written before its input.
    replies: Vec<u8>,
    /// The input queued, in the chunks it came in, and what of the first is written.
    input: VecDeque<Chunk>,
    written: usize,
    /// A resize waiting to be applied, the last of those asked, and whether the program is told.
    resize: Option<(Size, bool)>,
    /// The size that the program was told last.
    told: Size,
    read: Vec<u8>,
    effects: Vec<Effect>,
    /// The snapshot being filled until the UI took the last one.
    next: Snapshot,
    spare: Vec<Row>,
    /// A snapshot the UI gave back, reused as the next `next`.
    recycled: Option<Snapshot>,
    /// Whether `next` holds anything worth sending.
    changed: bool,
    hold: Hold,
    /// The output no snapshot shows yet, which waits to settle.
    settle: Settle,
    waits: Waits,
    inputs: Inputs,
    /// What the thread knows of a password prompt.
    echo: EchoWatch,
    /// What the thread knows of a job in the foreground (ADR 0133).
    job: Job,
    /// The live screen's rows while the view is scrolled back.
    live: Live,
    /// Output was read since the flags were last looked at.
    fed: bool,
    /// Output, input or a request reached the engine since it last built a snapshot: a wake
    /// that only looked at the flags builds none.
    touched: bool,
    /// The requests ended: the handle is gone.
    detached: bool,
    /// a restart: whether the thread stopped reading for it, and since when, and
    /// what else it keeps for it (ADR 0120, step 11).
    handoff: handoff::Handoff,
}

impl<'a> Running<'a> {
    fn open(
        start: Start,
        size: Size,
        waits: Waits,
        halts: bool,
        channels: Channels<'a>,
    ) -> io::Result<Running<'a>> {
        // The engine first: once a child runs, an error must not leave it unreaped.
        let scrollback = start.scrollback.min(limits::SCROLLBACK_MAX);
        let mut engine = Ghostty::new(size, scrollback, policy::XTVERSION)
            .ok_or_else(|| io::Error::other("the terminal engine could not start"))?;
        engine.set_palette(&start.palette);
        let (mut master, slave) = pty::open(size)?;
        let slave = if halts { slave.halting()? } else { slave };
        let inherit: Vec<&str> = start.inherit.iter().map(String::as_str).collect();
        let set: Vec<(&str, &std::ffi::OsStr)> = start
            .set
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_os_str()))
            .collect();
        let child = spawning::spawn(&Spawn {
            executable: &start.executable,
            args: &start.args,
            cwd: start.cwd.as_deref(),
            project: start.project.as_deref(),
            inherit: &inherit,
            set: &set,
            stdin: Source::Closed,
            stdout: Sink::Inherit,
            stderr: Sink::Inherit,
            own_process_group: false,
            own_session: false,
            terminal: Some(&slave),
            pass_fd: None,
            args_logged: start.args_logged,
        })?;
        // It holds the slave or closes it, as the system needs to give the last words and the end.
        master.keep(slave);
        // Until the reap: `reap` and `reap_later` clear it first.
        channels.shared.pid.store(child.id(), Ordering::Release);
        let mut running = Running::with(master, Some(child), engine, size, waits, channels);
        running.halts = halts;
        Ok(running)
    }

    /// A terminal over `master`, whose child is `child` if it is this instance's.
    fn with(
        master: Master,
        child: Option<Child>,
        engine: Ghostty,
        size: Size,
        waits: Waits,
        channels: Channels<'a>,
    ) -> Running<'a> {
        Running {
            master,
            child,
            halts: false,
            engine,
            channels,
            replies: Vec::new(),
            input: VecDeque::new(),
            written: 0,
            resize: None,
            told: size,
            read: vec![0; limits::READ_CHUNK],
            effects: Vec::new(),
            next: Snapshot::new(size),
            spare: Vec::new(),
            recycled: None,
            changed: true,
            hold: Hold::default(),
            settle: Settle::default(),
            waits,
            inputs: Inputs::new(),
            echo: EchoWatch::default(),
            job: Job::default(),
            live: Live::default(),
            fed: false,
            touched: true,
            detached: false,
            handoff: handoff::Handoff::default(),
        }
    }

    /// Serves the terminal until its PTY ends or its handle is dropped.
    fn run(&mut self) -> End {
        loop {
            self.serve_requests();
            if self.released() {
                return End::Closed;
            }
            if self.handoff.paused() && !self.pause() {
                continue;
            }
            if self.echo.due().is_some_and(|due| Instant::now() >= due) {
                self.look();
            }
            if self.detached {
                let _ = self.master.hang_up();
                return End::Closed;
            }
            if let Err(error) = self.write() {
                return End::Failed(error);
            }
            let slice = match self.read() {
                Ok(slice) => slice,
                Err(error) => return End::Failed(error),
            };
            if std::mem::take(&mut self.fed) {
                self.touched = true;
                self.live.touched();
                // A PTY that ended has no flags worth reading: a failed look would read as a
                // password prompt.
                if !matches!(slice, Slice::Ended) {
                    self.echo.activity(Instant::now());
                    self.look();
                }
            }
            self.engine.take_effects(&mut self.effects);
            let (next, hold) = (&mut self.next, &mut self.hold);
            self.changed |= judge(
                &mut self.effects,
                &mut self.replies,
                next,
                hold,
                Instant::now(),
            );
            self.publish();
            let now = Instant::now();
            let timeout = match slice {
                Slice::Ended => return End::Closed,
                Slice::Cut => Some(Duration::ZERO),
                // An open hold is looked at again when it stops holding, output once it is
                // settled, and the flags when they are due.
                Slice::Drained => {
                    let echo = self
                        .echo
                        .due()
                        .map(|due| due.saturating_duration_since(now));
                    let hold = self.hold.left(now, self.waits.hold);
                    let settled = self
                        .settle
                        .due(now, &self.waits)
                        .map(|due| due.saturating_duration_since(now));
                    hold.into_iter().chain(echo).chain(settled).min()
                }
            };
            let writable = !self.replies.is_empty() || !self.input.is_empty();
            let channels = &self.channels;
            if let Err(error) = self.master.wait(channels.wakeup, writable, timeout) {
                return End::Failed(error);
            }
        }
    }

    fn serve_requests(&mut self) {
        // A released terminal is the next instance's: not even a hang-up is served.
        if self.released() {
            return;
        }
        self.channels
            .shared
            .requested
            .store(false, Ordering::Release);
        loop {
            let request = self.channels.requests.try_recv();
            self.touched |= request.is_ok();
            match request {
                Ok(request) => {
                    if self.serve_request(request) {
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.detached = true;
                    break;
                }
            }
        }
        // What a restart carries is the terminal as it was when it stopped reading.
        if self.handoff.paused() {
            return;
        }
        // Resizes coalesce: a drag asks many, and each makes the program redraw.
        let Some((size, tell)) = self.resize.take() else {
            return;
        };
        if tell && size != self.told {
            let _ = self.master.resize(size);
            self.told = size;
        }
        if size != self.next.size {
            self.engine.resize(size);
            self.next.size = size;
            self.changed = true;
            self.live.touched();
        }
    }

    /// Serves one request; returns whether nothing more may be served after it.
    fn serve_request(&mut self, request: Request) -> bool {
        match request {
            Request::Input(input) => self.serve_input(input),
            Request::Scroll(scroll) => {
                self.engine.scroll(scroll);
                self.changed = true;
            }
            Request::Resize(size, tell) => self.resize = Some((limits::clamp(size), tell)),
            Request::Live(rows) => self.live.ask(rows),
            Request::Copy(ask, region) => self.serve_copy(ask, region),
            Request::Palette(palette) => {
                self.engine.set_palette(&palette);
                self.changed = true;
            }
            Request::Recycle(mut snapshot) => {
                snapshot.clear(&mut self.spare);
                self.recycled = Some(snapshot);
            }
            Request::HangUp => {
                let _ = self.master.hang_up();
            }
            Request::Foreground(tell) => tell(self.master.foreground_group().ok().flatten()),
            Request::Handoff(request) => return self.serve_handoff(request),
        }
        false
    }

    /// Whether the thread let the terminal go to the next instance, untouched.
    fn released(&self) -> bool {
        self.handoff.released()
    }

    /// Encodes one input and queues its bytes, correcting what the handle held of the queue
    /// for it to what it took.
    fn serve_input(&mut self, input: Input) {
        let reserved = input.reserved();
        let unless_busy = matches!(input, Input::UnlessBusy(_));
        let (bytes, evented) = self.inputs.serve(input, &mut self.engine, &mut self.next);
        self.changed |= evented;
        let shared = self.channels.shared;
        if let Some(unused) = reserved.checked_sub(bytes.len()) {
            shared.release(unused);
        } else if shared.reserve(bytes.len() - reserved).is_err() {
            // Only a focus report takes more than it held: past a full queue it is dropped.
            return;
        }
        if !bytes.is_empty() {
            self.settle.input(Instant::now());
            self.input.push_back(Chunk { bytes, unless_busy });
        }
    }

    /// Reads and parses until the PTY would block or ends, the slice's time or bytes run out,
    /// or the UI asked for something or took the last snapshot.
    fn read(&mut self) -> io::Result<Slice> {
        let started = Instant::now();
        let mut parsed = 0;
        loop {
            match self.master.read(&mut self.read) {
                Ok(0) => return Ok(Slice::Ended),
                Ok(n) => {
                    self.engine.feed(&self.read[..n]);
                    parsed += n;
                    self.fed = true;
                    self.settle.output(Instant::now(), &self.waits);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Slice::Drained),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
            let shared = self.channels.shared;
            let wanted = shared.requested.load(Ordering::Acquire)
                || !(shared.in_flight.load(Ordering::Acquire) || self.waits(Instant::now()));
            if wanted || parsed >= limits::PARSE_SLICE || started.elapsed() >= limits::PARSE_TIME {
                return Ok(Slice::Cut);
            }
        }
    }

    /// Whether a snapshot waits at `now`: for a synchronized update's end, or for output to
    /// settle. Stopped for a restart, the thread reads nothing more that could settle.
    fn waits(&self, now: Instant) -> bool {
        self.hold.holds(now, self.waits.hold)
            || (!self.handoff.paused() && self.settle.due(now, &self.waits).is_some())
    }

    /// Sends a snapshot if the UI took the last one, something changed since, and nothing
    /// makes it wait: the next one sends all that waited. A password prompt
    /// coming or going never waits, as the UI must hear of it at once (ADR 0120, Q17).
    fn publish(&mut self) {
        let shared = self.channels.shared;
        let held = self.waits(Instant::now()) && !self.echo.changed();
        if shared.in_flight.load(Ordering::Acquire) || held {
            return;
        }
        let built = std::mem::take(&mut self.touched);
        if built {
            self.changed |= self.engine.snapshot(&mut self.next, &mut self.spare);
            self.changed |= self.live.read(&mut self.engine, &mut self.next);
        }
        if !std::mem::take(&mut self.changed) {
            return;
        }
        // A snapshot always carries the cursor, the modes and the scroll: one that goes for the
        // flags alone builds them now, which costs little with nothing changed.
        if !built {
            self.engine.snapshot(&mut self.next, &mut self.spare);
        }
        self.next.echo_off = self.echo.echo_off();
        self.echo.published();
        self.next.foreground_job = self.job.seen;
        self.job.said = self.job.seen;
        // A prompt said once that has ended since is said to be over in the next snapshot.
        self.changed |= self.echo.changed();
        let size = self.next.size;
        let fresh = self.recycled.take().unwrap_or_else(|| Snapshot::new(size));
        let snapshot = std::mem::replace(&mut self.next, fresh);
        self.next.size = size;
        shared.in_flight.store(true, Ordering::Release);
        self.hold.published();
        self.settle.published();
        if self.channels.snapshots.send(snapshot).is_ok() {
            (self.channels.wake)();
        }
    }

    /// The last snapshot: what the output did before it ended.
    fn finish(&mut self) -> Snapshot {
        self.engine.take_effects(&mut self.effects);
        let (next, hold) = (&mut self.next, &mut self.hold);
        judge(
            &mut self.effects,
            &mut self.replies,
            next,
            hold,
            Instant::now(),
        );
        self.engine.snapshot(&mut self.next, &mut self.spare);
        self.next.echo_off = self.echo.echo_off();
        self.next.foreground_job = false;
        let size = self.next.size;
        std::mem::replace(&mut self.next, Snapshot::new(size))
    }

    /// Looks at the PTY's flags for a password prompt. A failed look reads as one, the safe
    /// side, as on systems with no such flags.
    fn look(&mut self) {
        let off = self.master.reads_secret().unwrap_or(true);
        self.echo.saw(off, Instant::now());
        self.changed |= self.echo.changed();
        // A job in the foreground, for a quit that waits (ADR 0133). A failed look says none.
        // The child's id, also of a terminal adopted over a restart, which holds no `Child`.
        let child = self.channels.shared.pid.load(Ordering::Acquire);
        self.job.seen = child != 0
            && (self.master.foreground_group().ok().flatten()).is_some_and(|group| group != child);
        self.changed |= self.job.seen != self.job.said;
    }

    /// Ends the child if a debugger was still to have it: nobody else would. Its number stays its own until the hold is let
    /// go.
    fn ends_held(&mut self) {
        if self.halts
            && !self.channels.shared.hold.is_let_go()
            && let Some(child) = &mut self.child
        {
            let _ = child.kill();
            self.channels.shared.hold.wait(HELD_MAX);
        }
    }

    /// The child's exit status, if it exits within `REAP_FOR`. One that outlives its
    /// terminal is left to a thread of its own, so that no zombie stays.
    fn reap(&mut self) -> Option<ExitStatus> {
        let mut child = self.child.take()?;
        if self.halts {
            self.channels.shared.hold.wait(HELD_MAX);
        }
        // Before the reap, after which the id may be another process's.
        self.channels.shared.pid.store(0, Ordering::Release);
        let since = Instant::now();
        while since.elapsed() < REAP_FOR {
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => std::thread::sleep(REAP_EVERY),
                Err(_) => return None,
            }
        }
        reap_later(child);
        None
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = self.reap();
    }
}

fn reap_later(mut child: Child) {
    let spawned = std::thread::Builder::new()
        .name("oso-terminal-reaper".into())
        .spawn(move || child.wait());
    if spawned.is_err() {
        log::warn!("a terminal's child could not be reaped");
    }
}
