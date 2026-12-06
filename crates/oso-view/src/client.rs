//! oso's side of the view helper (ADR 0231): a thread, `oso-view`, that starts the helper at the
//! first request, sends it one request at a time with its file, checks each reply again, and
//! copies a reply's pixels out of the mapping before the next request.
//!
//! Must not depend on: the crate root's wiring, a window, the UI thread or any decoder; it moves
//! requests, checks replies and watches the helper.
//!
//! - A request waits in its slot, and a new one for the slot replaces one still waiting, whose
//!   file is closed at once.
//! - The helper has [`Bounds::time`] for each request and [`Bounds::memory`] in all. Past
//!   either it is killed and reaped, and the next request starts another. Its memory is read
//!   each 50 ms while a reply is awaited, so a spike shorter than that can pass unseen; the
//!   time bounds it all the same.
//! - A helper that ends with exit 3 has no sandbox here, and one that ends with exit 5 is of
//!   another build than oso, as after an install beside a running oso: either way nothing is
//!   decoded for the rest of the viewer's life, and no helper is started again. Three that end
//!   before they are ready, in a row, leave the viewer unavailable for a minute.
//! - A reply that names another request, is of the wrong kind, or claims more than was asked
//!   is the helper's fault: it is killed, and the request failed.
//! - Dropping the [`Viewer`] ends its thread and the helper within a slice, without waiting.

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_platform::process::{Child, Executable, PassedFd, Sink, Source, Spawn, spawn};
use oso_platform::shared_map::SharedMap;

use crate::channel::Channel;
use crate::limits;
use crate::message::{Format, PROTOCOL_VERSION, Refusal, Reply, Request};

/// Called on the viewer's thread each time an answer is ready to [`Viewer::take`].
pub type Wake = Box<dyn Fn() + Send>;

/// How often the helper is looked at while a reply is awaited.
const SLICE: Duration = Duration::from_millis(50);

/// Helpers that end before they are ready, in a row, past which none is started for a while.
const EARLY_DEATHS: u32 = 3;

/// How long the viewer stays unavailable after [`EARLY_DEATHS`].
const BROKEN_FOR: Duration = Duration::from_secs(60);

/// The helper's exit code when it cannot enter its sandbox.
const NO_SANDBOX: i32 = 3;

/// The helper's exit code when it speaks another version of the protocol.
const WRONG_VERSION: i32 = 5;

/// How long a helper whose channel closed is given to end by itself before it is killed.
const ENDING: Duration = Duration::from_millis(200);

/// What the helper may take before it is killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// For each request, and for the start until the helper is ready.
    pub time: Duration,
    /// Its memory, in bytes, as the system counts it.
    pub memory: u64,
}

impl Default for Bounds {
    /// [`limits::REQUEST_TIME`] and [`limits::KILL_MEMORY`].
    fn default() -> Self {
        Self {
            time: limits::REQUEST_TIME,
            memory: limits::KILL_MEMORY,
        }
    }
}

/// What is asked of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Its format, size and frames, from its header.
    Probe,
    /// One frame, scaled down to fit.
    Decode {
        max_width: u32,
        max_height: u32,
        frame: u32,
    },
}

/// A request for one picture: its slot, which a later request for the same picture reuses, the
/// file opened as oso opens any file, and what is asked of it.
#[derive(Debug)]
pub struct Job {
    pub slot: u64,
    pub file: OwnedFd,
    pub ask: Ask,
}

/// What came of a [`Job`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// As [`Reply::Info`]: `orientation` is the EXIF code it is shown in, 1 for none.
    Info {
        format: Format,
        width: u32,
        height: u32,
        frames: u32,
        orientation: u8,
    },
    /// The frame as `width` × `height` RGBA, premultiplied as a renderer draws it, rows top to
    /// bottom: multiplied on the viewer's thread, so the UI thread neither converts nor copies
    /// it.
    Pixels {
        width: u32,
        height: u32,
        frame: u32,
        delay_ms: u32,
        rgba: Arc<[u8]>,
    },
    Refused(Refusal),
    /// The file could not be read, or the helper broke the protocol or ended.
    Failed,
    /// The helper took longer than [`Bounds::time`] and was killed.
    TimedOut,
    /// The helper took more than [`Bounds::memory`] and was killed.
    TooMuchMemory,
    Unavailable(Unavailable),
}

/// Why no helper answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// It cannot enter a sandbox on this system: final for the viewer.
    NoSandbox,
    /// It is of another build than oso, which must be started again: final for the viewer.
    Mismatch,
    /// The program could not be started.
    NotStarted,
    /// Helpers kept ending before they were ready: none starts for a minute.
    Broken,
}

/// The view helper, as oso drives it: requests in, answers out, on a thread of its own.
#[derive(Debug)]
pub struct Viewer {
    shared: Arc<Shared>,
}

impl Viewer {
    /// Starts the viewer's thread. The helper, `program` with `args`, starts at the first
    /// request.
    pub fn start(
        program: Executable,
        args: Vec<OsString>,
        bounds: Bounds,
        wake: Wake,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            shared: Arc::clone(&shared),
            program,
            args,
            bounds,
            wake,
            life: Life::Idle,
            early_deaths: 0,
            next_id: 0,
        };
        std::thread::Builder::new()
            .name("oso-view".into())
            .spawn(move || worker.run())?;
        Ok(Self { shared })
    }

    /// Queues `job`, in place of one still waiting in its slot.
    pub fn ask(&self, job: Job) {
        let mut state = self.shared.lock();
        state.waiting.retain(|waiting| waiting.slot != job.slot);
        state.waiting.push(job);
        drop(state);
        self.shared.changed.notify_one();
    }

    /// The answers ready, each with its job's slot, oldest first.
    pub fn take(&self) -> Vec<(u64, Answer)> {
        std::mem::take(&mut self.shared.lock().answers)
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_one();
    }
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Default)]
struct State {
    waiting: Vec<Job>,
    answers: Vec<(u64, Answer)>,
    closed: bool,
}

/// Where the helper is in its life.
enum Life {
    Idle,
    Running(Helper),
    /// Final: no helper starts again, for this reason.
    Over(Unavailable),
    Broken {
        until: Instant,
    },
}

/// A helper that is ready: its process, the channel to it, the mapping it writes, and the
/// replies its reader thread has read.
struct Helper {
    child: Child,
    channel: Channel,
    map: SharedMap,
    replies: Receiver<io::Result<Reply>>,
}

impl Drop for Helper {
    /// Killed and reaped: no helper outlives the one oso holds. Neither does anything once
    /// it has been waited for.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How a helper's turn ended early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    NotStarted,
    NoSandbox,
    Mismatch,
    Time,
    Memory,
    Died,
    /// A reply the protocol does not allow here.
    Wrong,
    /// The viewer was dropped.
    Closing,
}

struct Worker {
    shared: Arc<Shared>,
    program: Executable,
    args: Vec<OsString>,
    bounds: Bounds,
    wake: Wake,
    life: Life,
    early_deaths: u32,
    next_id: u64,
}

impl Worker {
    fn run(mut self) {
        while let Some(job) = self.next() {
            let answer = self.answer(&job);
            let slot = job.slot;
            // The file is closed before the answer is seen.
            drop(job);
            self.shared.lock().answers.push((slot, answer));
            (self.wake)();
        }
    }

    /// The next job, waiting for one; none once the viewer is dropped.
    fn next(&self) -> Option<Job> {
        let mut state = self.shared.lock();
        loop {
            if state.closed {
                return None;
            }
            if !state.waiting.is_empty() {
                return Some(state.waiting.remove(0));
            }
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn answer(&mut self, job: &Job) -> Answer {
        if let Some(unavailable) = self.unavailable() {
            return Answer::Unavailable(unavailable);
        }
        let mut helper = match std::mem::replace(&mut self.life, Life::Idle) {
            Life::Running(helper) => helper,
            _ => match self.start_helper() {
                Ok(helper) => {
                    self.early_deaths = 0;
                    helper
                }
                Err(ended) => return self.died_early(ended),
            },
        };
        match self.exchange(&mut helper, job) {
            Ok(answer) => {
                self.life = Life::Running(helper);
                answer
            }
            // Dropping the helper kills and reaps it.
            Err(ended) => answer_for(ended),
        }
    }

    /// Why no helper may start now, if none may.
    fn unavailable(&mut self) -> Option<Unavailable> {
        match self.life {
            Life::Over(why) => Some(why),
            Life::Broken { until } if Instant::now() < until => Some(Unavailable::Broken),
            Life::Broken { .. } => {
                self.life = Life::Idle;
                self.early_deaths = 0;
                None
            }
            Life::Idle | Life::Running(_) => None,
        }
    }

    /// The answer when a helper ended before it was ready, and what that leaves for the next.
    fn died_early(&mut self, ended: Ended) -> Answer {
        let over = match ended {
            Ended::NoSandbox => Some(Unavailable::NoSandbox),
            Ended::Mismatch => Some(Unavailable::Mismatch),
            _ => None,
        };
        if let Some(why) = over {
            self.life = Life::Over(why);
            return Answer::Unavailable(why);
        }
        self.early_deaths += 1;
        if self.early_deaths >= EARLY_DEATHS {
            self.life = Life::Broken {
                until: Instant::now() + BROKEN_FOR,
            };
            return Answer::Unavailable(Unavailable::Broken);
        }
        answer_for(ended)
    }

    /// A new helper, given the mapping and ready for requests.
    fn start_helper(&self) -> Result<Helper, Ended> {
        let map = SharedMap::create(limits::MAP_LEN).map_err(|_| Ended::NotStarted)?;
        let (ours, theirs) = ControlStream::pair().map_err(|_| Ended::NotStarted)?;
        let reader = ours.try_clone().map_err(|_| Ended::NotStarted)?;
        let child = spawn(&Spawn {
            executable: &self.program,
            args: &self.args,
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: Some(PassedFd::new(theirs.as_fd())),
            args_logged: true,
        })
        .map_err(|_| Ended::NotStarted)?;
        drop(theirs);
        let (sender, replies) = mpsc::channel();
        let mut helper = Helper {
            child,
            channel: Channel::new(ours),
            map,
            replies,
        };
        std::thread::Builder::new()
            .name("oso-view-replies".into())
            .spawn(move || read_replies(&Channel::new(reader), &sender))
            .map_err(|_| Ended::NotStarted)?;
        let map_len = u32::try_from(limits::MAP_LEN).map_err(|_| Ended::NotStarted)?;
        let hello = Request::Hello {
            version: PROTOCOL_VERSION,
            map_len,
        };
        if helper
            .channel
            .send_request(&hello, helper.map.as_fd())
            .is_err()
        {
            return Err(ending(&mut helper));
        }
        match self.await_reply(&mut helper)? {
            Reply::Ready => Ok(helper),
            _ => Err(Ended::Wrong),
        }
    }

    /// Sends `job` to `helper` and checks what comes back.
    fn exchange(&mut self, helper: &mut Helper, job: &Job) -> Result<Answer, Ended> {
        let id = self.next_id;
        self.next_id += 1;
        let request = match job.ask {
            Ask::Probe => Request::Probe { id },
            Ask::Decode {
                max_width,
                max_height,
                frame,
            } => Request::Decode {
                id,
                max_width,
                max_height,
                frame,
            },
        };
        if helper
            .channel
            .send_request(&request, job.file.as_fd())
            .is_err()
        {
            return Err(ending(helper));
        }
        let reply = self.await_reply(helper)?;
        checked(helper, &request, reply)
    }

    /// The next reply, looking at the helper each slice: past its time or memory, or once the
    /// viewer is dropped, the wait ends.
    fn await_reply(&self, helper: &mut Helper) -> Result<Reply, Ended> {
        let started = Instant::now();
        loop {
            match helper.replies.recv_timeout(SLICE) {
                Ok(Ok(reply)) => return Ok(reply),
                Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => return Err(ending(helper)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.shared.lock().closed {
                return Err(Ended::Closing);
            }
            // An error, as on a system where memory is not read, is no reason to kill it.
            if helper
                .child
                .footprint()
                .is_ok_and(|bytes| bytes > self.bounds.memory)
            {
                return Err(Ended::Memory);
            }
            if started.elapsed() >= self.bounds.time {
                return Err(Ended::Time);
            }
        }
    }
}

/// Reads replies until the channel closes or breaks, or no one awaits them.
fn read_replies(channel: &Channel, sender: &mpsc::Sender<io::Result<Reply>>) {
    loop {
        let reply = channel.receive_reply();
        let end = reply.is_err();
        if sender.send(reply).is_err() || end {
            return;
        }
    }
}

/// How a helper whose channel closed ended: by itself within [`ENDING`], or killed.
fn ending(helper: &mut Helper) -> Ended {
    let started = Instant::now();
    while started.elapsed() < ENDING {
        match helper.child.try_wait() {
            Ok(Some(status)) if status.code() == Some(NO_SANDBOX) => return Ended::NoSandbox,
            Ok(Some(status)) if status.code() == Some(WRONG_VERSION) => return Ended::Mismatch,
            Ok(Some(_)) | Err(_) => return Ended::Died,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    Ended::Died
}

/// The answer `reply` gives to `request`, or [`Ended::Wrong`] if the protocol does not allow
/// it. Pixels are copied out of the mapping here, before the next request.
fn checked(helper: &Helper, request: &Request, reply: Reply) -> Result<Answer, Ended> {
    if reply.id() != request.id() {
        return Err(Ended::Wrong);
    }
    match (*request, reply) {
        (_, Reply::Refused { refusal, .. }) => Ok(Answer::Refused(refusal)),
        (_, Reply::Failed { .. }) => Ok(Answer::Failed),
        (
            Request::Probe { .. },
            Reply::Info {
                format,
                width,
                height,
                frames,
                orientation,
                ..
            },
        ) if limits::allowed(width, height) && (1..=limits::MAX_FRAMES).contains(&frames) => {
            Ok(Answer::Info {
                format,
                width,
                height,
                frames,
                orientation,
            })
        }
        (
            Request::Decode {
                max_width,
                max_height,
                frame,
                ..
            },
            Reply::Pixels {
                width,
                height,
                frame: got,
                delay_ms,
                ..
            },
        ) if got == frame && width <= max_width.max(1) && height <= max_height.max(1) => {
            let len = limits::rgba_len(width, height).ok_or(Ended::Wrong)?;
            let mut rgba = Vec::new();
            helper.map.copy_out(0, len, &mut rgba).ok_or(Ended::Wrong)?;
            premultiply(&mut rgba);
            Ok(Answer::Pixels {
                width,
                height,
                frame,
                delay_ms,
                rgba: rgba.into(),
            })
        }
        _ => Err(Ended::Wrong),
    }
}

/// Multiplies each pixel's colour by its alpha, rounding to the nearest.
fn premultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let product = u16::from(*channel) * alpha + 127;
            // At most 255 × 255 + 127, whose quotient by 255 fits a byte.
            *channel = u8::try_from(product / 255).unwrap_or(u8::MAX);
        }
    }
}

/// The answer for a turn that ended early, after the helper was ready.
fn answer_for(ended: Ended) -> Answer {
    match ended {
        Ended::Time => Answer::TimedOut,
        Ended::Memory => Answer::TooMuchMemory,
        Ended::NoSandbox => Answer::Unavailable(Unavailable::NoSandbox),
        Ended::Mismatch => Answer::Unavailable(Unavailable::Mismatch),
        Ended::NotStarted => Answer::Unavailable(Unavailable::NotStarted),
        Ended::Died | Ended::Wrong | Ended::Closing => Answer::Failed,
    }
}

#[cfg(test)]
mod tests;
