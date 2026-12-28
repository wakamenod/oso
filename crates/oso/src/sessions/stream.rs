//! A native session's `claude -p` once it runs (ADR 0165): its stream read on threads of its
//! own and handed on in batches, its first message written, and its stop.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the start thread starts the process
//! and gives it here, and what is read goes back through the function the app gives.
//!
//! - `oso-native-read` reads standard output in lines of at most [`MAX_LINE`] bytes; a longer
//!   one is unreadable, and the reader goes on from its end. Each line is read into an event
//!   there, off the UI thread, and a call's request is made there into what it shows
//!   ([`Requested`], ADR 0195), as the sessions' socket's thread made it before. Once standard output ends and the process has ended, what is
//!   left of its group, such as a job its tools left in the background, is sent `SIGTERM`
//!   then `SIGKILL`, and only then is the process reaped and its end said, with the end of
//!   what it wrote on standard error. So its group can be reached until then.
//! - `oso-native-batch` hands the events on at most [`BATCHES_PER_SECOND`] times a second, at
//!   most [`MAX_BATCH`] at a time; a full queue holds the reader back, and so the process. A
//!   request goes on at once, after the events before it.
//! - `oso-native-err` keeps the last [`MAX_ERR`] bytes of standard error; nothing of it is
//!   logged, as it may quote the conversation.
//! - `oso-native-write` writes the person's messages on standard input, in order, from a
//!   queue of at most [`MAX_WAITING`] lines: [`Stream::send`] never waits, so a process that
//!   does not read holds back no one but itself, and a full queue refuses the message (ADR
//!   0165, step 2). The control layer's `initialize` goes first, then the first message, the
//!   same way, once the readers run, so that a process that writes before it reads never
//!   waits on oso; its requests share the queue, in order with the messages (step 2c). If
//!   anything fails once the process runs, its group is killed and it is reaped. The answers to
//!   the CLI's requests have a place of their own beside it, of [`MAX_ANSWERS`], so that no
//!   message that waits refuses one; the writer makes their lines, as an input may be large
//!   (ADR 0195).
//!   What a driver itself answers to a line it read has a third place, of [`MAX_REPLIES`],
//!   counted until it is written. When that is full, the process does not read: the stream ends,
//!   and [`Stream::failed`] says why (ADR 0341, step 6.1).
//! - A start that reads the session's earlier turns (ADR 0165, part 5a) hands them on first,
//!   as [`Out::Past`], through the same delivery, before these threads run.
//! - An interrupt by signal (`SIGINT`) reaches the process alone: the CLI ends its own tools,
//!   as a terminal's `C-c`, a byte, would have it do.
//! - One that tells the process that Remote Control is off closes standard input and gives it
//!   [`TELL_WAIT`] before `SIGTERM` (ADR 0181).
//! - A stop closes standard input and sends the group `SIGTERM` at once, and `SIGKILL` after
//!   [`STOP_WAIT`] if it has not ended (`stop.rs`). oso's exit kills the group at once.
//! - At `oso-restart`, a stream pauses: what waits for its input is written, and its readers
//!   stop between lines, saying [`Out::Paused`] after every event before it; the export then
//!   takes copies of its pipes, or it resumes and nothing was lost (ADR 0281, `pause.rs`). The
//!   instance that takes it over adopts the process and its pipes ([`Stream::adopt`]): it knows
//!   the process by its id and start time, and says its end with no status (`process.rs`).
//! - A dev build may start the process through its host (ADR 0312, step 3b, `host.rs`): the
//!   same threads then read and write the host's connection, and the stream never pauses.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oso_platform::process::Child;
use oso_platform::process::pty::{Waker, Wakeup, wake_pair};

use super::driver::claude::wire::remote::{Asked, Enable};
use super::driver::event::Event;
use super::driver::event::ask;
use super::driver::event::options::Of;
use super::driver::opencode::plugin::lines::How;
use super::driver::request::Request;
use super::driver::talk::Talk;
use super::driver::{Driver, Lines};
use super::native::asks::Made;
use super::native::side;
use ids::Ids;
pub use kept::Kept;
use pause::Pausing;
pub use pause::Pipes;
use process::Process;
use read::Waiting;
#[cfg(test)]
pub use stop::CANCEL_WAIT;
pub use stop::cancel_turns;
use write::{Input, Line, Queue};

/// How often a batch of events goes to the UI thread, at most.
pub const BATCHES_PER_SECOND: u32 = 30;
/// The most events one batch holds.
pub const MAX_BATCH: usize = 1024;
/// The most of standard error kept, its end.
pub const MAX_ERR: usize = 16 << 10;
/// How long a stop waits before `SIGKILL`.
pub const STOP_WAIT: Duration = Duration::from_secs(5);
/// How long a process told that Remote Control is off has to end by itself.
pub const TELL_WAIT: Duration = Duration::from_secs(1);
/// How many events wait for the batcher before the reader waits.
const QUEUE: usize = 1024;
/// The most lines waiting for the writer.
pub const MAX_WAITING: usize = 16;
/// The most answers to the CLI's requests waiting for the writer, beside them.
pub const MAX_ANSWERS: usize = 16;
/// The most of a driver's own replies not written yet, beside them.
pub const MAX_REPLIES: usize = 64;
/// The longest message the person sends a session, in bytes: a brief's (ADR 0121) and a
/// composer's (ADR 0165, step 2).
pub const MAX_MESSAGE: usize = 64 << 10;

/// Why a message was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSent {
    /// [`MAX_WAITING`] lines wait already: the process does not read.
    Full,
    /// Its input is closed: the process stops, or could not be written to.
    Closed,
    /// The agent has no such request, or can take none now.
    Unable,
}

/// Why a stream ended the process itself (ADR 0341, step 6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    /// [`MAX_REPLIES`] of the driver's replies were not read: an unanswered request would leave the
    /// agent waiting without a word.
    NotReading,
    /// What the driver remembers broke, as a thread panicked while it changed it.
    Broken,
}

/// Why a stream ended the process itself, the first reason noted.
#[derive(Debug, Default)]
struct Noted(Mutex<Option<Failed>>);

impl Noted {
    fn note(&self, why: Failed) {
        (self.0.lock().unwrap_or_else(PoisonError::into_inner)).get_or_insert(why);
    }

    fn first(&self) -> Option<Failed> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the threads hand on.
#[derive(Debug)]
pub enum Out {
    /// Events read, in order.
    Events(Vec<Event>),
    /// The process ended, with its status if it exited, and the end of its standard error.
    Ended { status: Option<i32>, stderr: String },
    /// The session's earlier turns, read from its transcript before its stream (step 5):
    /// handed on first, by the start thread. On opencode they come in its stream, before the session is
    /// open (ADR 0341, step 7.2).
    Past(Box<super::native::past::Past>),
    /// A call's request, and what it shows (ADR 0195).
    Asked(Box<Requested>),
    /// The stream paused as [`Stream::pause`] asked, after every event before it: what was read
    /// past the last whole line (ADR 0281).
    Paused { rest: Vec<u8>, kept: Box<Kept> },
}

/// A call's request of the CLI's, and what it shows, made as it was read.
#[derive(Debug)]
pub struct Requested {
    pub asked: ask::Asked,
    pub made: Made,
    /// The id of the process that asked, which its answer goes to.
    pub pid: u32,
}

impl Requested {
    /// `asked` of process `pid`, with its block or blocks made.
    fn of(asked: ask::Asked, pid: u32) -> Self {
        let made = Made::of(&asked.call.tool_name, &asked.about);
        Self { asked, made, pid }
    }
}

/// The call's request `line`, one of `driver`'s, asks of process `pid`, read as the reader reads one (ADR 0195), if
/// it is one: a request carried over `oso-restart` as the CLI wrote it (ADR 0281).
pub fn asked(driver: Lines, line: &[u8], pid: u32) -> Option<Requested> {
    match read::item(driver.parse(line), pid) {
        read::Item::Asked(requested) => Some(*requested),
        _ => None,
    }
}

/// A stream taken over, with the requests that were open, or why it was not.
pub type Adopted = Result<(Stream, Vec<Requested>), String>;

/// What a native session's threads hand their reports to.
pub type Deliver = Box<dyn FnMut(Out) + Send>;

/// A native session's running process.
#[derive(Debug)]
pub struct Stream {
    /// What makes and reads its lines.
    talk: Talk,
    process: Arc<Process>,
    /// The writer's queue, until standard input closes.
    input: Input,
    /// The process was reaped, or, carried, has gone: its id may be another's now.
    reaped: Arc<AtomicBool>,
    pausing: Arc<Pausing>,
    /// Why the reader ended the process, if it did.
    failed: Arc<Noted>,
    /// The ids of the messages for a turn under way, once a thread of the stream's made them; never,
    /// where the system gives no random bytes.
    ids: Arc<Ids>,
}

/// A wake pair for the reader and one for the error reader, so that a pause ends their waits
/// (ADR 0281, step 3); none off Unix, where a read waits for its pipe and a pause for the next
/// output.
fn readers_wakes() -> std::io::Result<[Option<(Waker, Wakeup)>; 2]> {
    if cfg!(unix) {
        Ok([Some(wake_pair()?), Some(wake_pair()?)])
    } else {
        Ok([None, None])
    }
}

impl Stream {
    /// Reads `child`'s stream on threads of their own, handing what they read to `deliver`,
    /// then writes `initialize` and `first` as the person's first message, if any. `child` was started with
    /// piped standard input, output and error, in a session of its own. On any error, its group
    /// is killed and it is reaped.
    pub fn run(
        talk: impl Into<Talk>,
        mut child: Child,
        first: Option<&str>,
        deliver: Deliver,
    ) -> std::io::Result<Self> {
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            process::end(&mut child);
            return Err(std::io::Error::other(
                "a pipe of the session's process is missing",
            ));
        };
        let pipes = Pipes {
            stdin: process::file(stdin),
            stdout: process::file(stdout),
            stderr: process::file(stderr),
        };
        let process = Process::Child(Mutex::new(child));
        let stream = Self::start(talk.into(), process, pipes, Vec::new(), deliver)?;
        if stream.begin(first).is_err() {
            stream.kill();
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        Ok(stream)
    }

    /// Writes the driver's first line, then `first` as the person's first message, if any.
    fn begin(&self, first: Option<&str>) -> Result<(), NotSent> {
        self.made(|| self.talk.first())?;
        first.map_or(Ok(()), |first| self.send(first))
    }

    /// Reads and writes the pipes of `process`, which the instance before this one started and
    /// handed over at `oso-restart`, as [`Stream::run`] does, after `rest`, what it had read
    /// past its last whole line; it writes nothing first (ADR 0281). Refused unless each pipe is
    /// one. If the threads cannot start, its group is killed.
    #[cfg(unix)]
    pub fn adopt(
        talk: impl Into<Talk>,
        process: oso_platform::process::Carried,
        pipes: Pipes,
        rest: Vec<u8>,
        deliver: Deliver,
    ) -> std::io::Result<Self> {
        use std::os::unix::fs::FileTypeExt;
        for pipe in [&pipes.stdin, &pipes.stdout, &pipes.stderr] {
            if !pipe.metadata()?.file_type().is_fifo() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "a descriptor handed over is not a pipe",
                ));
            }
        }
        Self::start(talk.into(), Process::Carried(process), pipes, rest, deliver)
    }

    /// Starts the threads over `pipes`, the reader after `rest`.
    fn start(
        talk: Talk,
        process: Process,
        pipes: Pipes,
        rest: Vec<u8>,
        deliver: Deliver,
    ) -> std::io::Result<Self> {
        let process = Arc::new(process);
        let [(read_waker, read_wakeup), (err_waker, err_wakeup)] = match readers_wakes() {
            Ok(wakes) => wakes.map(Option::unzip),
            Err(e) => {
                process.abandon();
                return Err(e);
            }
        };
        let wakers = [read_waker, err_waker].into_iter().flatten().collect();
        let pausing = Arc::new(Pausing::new(wakers));
        let reaped = Arc::new(AtomicBool::new(false));
        let (input, lines) = Queue::new();
        let stream = Self {
            talk: talk.clone(),
            process: Arc::clone(&process),
            input: Input::new(input),
            reaped: Arc::clone(&reaped),
            pausing: Arc::clone(&pausing),
            failed: Arc::default(),
            ids: Arc::default(),
        };
        let (replies, failed) = (stream.input.replies(), Arc::clone(&stream.failed));
        let reads = talk.clone();
        let Pipes {
            stdin,
            stdout,
            stderr,
        } = pipes;
        let err = Arc::new(Mutex::new(Vec::new()));
        let (queue, events) = mpsc::sync_channel(QUEUE);
        let paused = (Arc::clone(&pausing), Arc::clone(&pausing));
        let started = (stream.batching(events, deliver, None))
            .and_then(|()| {
                let (kept, paused) = (Arc::clone(&err), paused.0);
                let mut stderr = Waiting {
                    pipe: stderr,
                    wakeup: err_wakeup,
                };
                named("oso-native-err", move || {
                    read::keep_end(&mut stderr, &kept, &paused);
                })
            })
            .and_then(|()| {
                let paused = paused.1;
                let mut stdout = Waiting {
                    pipe: stdout,
                    wakeup: read_wakeup,
                };
                named("oso-native-read", move || {
                    let ours = read::Ours {
                        process: &process,
                        reaped: &reaped,
                        replies,
                        failed: &failed,
                    };
                    read::read(&reads, &mut stdout, rest, &queue, &ours, &err, &paused);
                })
            })
            .and_then(|()| {
                named("oso-native-write", move || {
                    write::write(talk, stdin, &lines, &pausing, |stdin| {
                        stdin.try_clone().ok()
                    });
                })
            });
        if let Err(e) = started {
            stream.kill();
            return Err(e);
        }
        Ok(stream)
    }

    /// Hands `text` to the writer as the person's message, never waiting: refused if the
    /// writer's queue is full or the input closed.
    pub fn send(&self, text: &str) -> Result<(), NotSent> {
        self.made(|| self.talk.message(text))
    }

    /// The name of the last message's prompt, if it has one.
    pub fn last_prompt(&self) -> Option<String> {
        self.talk.last_prompt()
    }

    /// What the process runs.
    pub fn driver(&self) -> Driver {
        match self.talk {
            Talk::Claude => Driver::Claude,
            Talk::Opencode(_) => Driver::Opencode,
        }
    }

    /// Notes whether the word of the agent's plugin stands (ADR 0341, section 10), and hands the
    /// first message to the writer if it goes now. That the word went is noted whatever waits;
    /// that it stands only where the message has a place, so a refusal is to be tried again.
    pub fn word(&self, stands: bool) -> Result<(), NotSent> {
        if !stands {
            self.talk.word(false);
            return Ok(());
        }
        match self.made(|| self.talk.word(true)) {
            // It went before, or goes with the session's answer.
            Err(NotSent::Unable) => Ok(()),
            sent => sent,
        }
    }

    /// Whether the agent takes messages, but for a turn under way.
    pub fn takes_messages(&self) -> bool {
        self.talk.takes_messages()
    }

    /// Whether a prompt of oso's to opencode waits for its answer.
    pub fn prompted(&self) -> bool {
        self.talk.prompted()
    }

    /// What the end of a turn that opencode started itself gives, as [`Talk::over`] has it.
    pub fn over(&self, how: How, cut: bool) -> Vec<Event> {
        self.talk.over(how, cut)
    }

    /// Cancels the turn of a prompt with no answer, which its plugin says ended as `how`.
    pub fn free(&self, how: How) -> Result<(), NotSent> {
        self.made(|| self.talk.free(how))
    }

    /// Hands the line that sets `of` to `value` to the writer, never waiting (ADR 0341, step 8.1).
    pub fn set(&self, of: Of, value: &str) -> Result<(), NotSent> {
        self.made(|| self.talk.set(of, value))
    }

    /// Whether a set waits for its answer.
    pub fn setting(&self) -> bool {
        self.talk.setting()
    }

    /// Asks for the session once more, after the agent answered that it is not ready.
    pub fn again(&self) -> Result<(), NotSent> {
        self.made(|| self.talk.again())
    }

    /// Hands the control request `request`, with id `id`, to the writer, never waiting:
    /// refused as [`Stream::send`] refuses.
    pub fn request(&self, id: u64, request: Request) -> Result<(), NotSent> {
        self.made(|| self.talk.request(id, request))
    }

    /// Hands a side question's line, its request or its cancel, to the writer, never waiting:
    /// refused as [`Stream::send`] refuses (ADR 0239).
    pub fn side(&self, line: side::Line) -> Result<(), NotSent> {
        self.offer(Line::Text(line.into_text()))
    }

    /// Hands the request `asked`, which connects the session to claude.ai as `enable` says, to
    /// the writer, never waiting: refused as [`Stream::send`] refuses (ADR 0181).
    pub fn enable(&self, asked: &Asked, enable: &Enable<'_>) -> Result<(), NotSent> {
        self.made(|| Some(self.talk.plain()?.enable(asked, enable)))
    }

    /// Hands `reply`, the answer to the CLI's request `request_id`, to the writer, in the answers'
    /// place, never waiting: refused if [`MAX_ANSWERS`] wait or the input closed (ADR 0195). The
    /// writer makes its line.
    pub fn answer(&self, request_id: &str, reply: ask::Reply) -> Result<(), NotSent> {
        self.offer(Line::Answer {
            request_id: request_id.to_owned(),
            reply,
        })
    }

    /// Hands the line `make` makes to the writer, never waiting. If the driver's memory is found
    /// broken, the process is stopped, as it may be silent and so give the reader no line to find
    /// it by.
    fn made(&self, make: impl FnOnce() -> Option<String>) -> Result<(), NotSent> {
        let sent = self.input.made(make);
        if self.talk.broken() {
            self.failed.note(Failed::Broken);
            self.stop();
        }
        sent
    }

    /// Hands `line` to the writer, never waiting.
    fn offer(&self, line: Line) -> Result<(), NotSent> {
        self.input.with(|queue| write::offer(queue, line))
    }

    /// Why the stream ended the process itself, if it did. Said before the stream's end is handed
    /// on.
    pub fn failed(&self) -> Option<Failed> {
        self.failed.first()
    }

    /// Asks the stream to pause for `oso-restart`, never waiting: the writer writes what waits,
    /// then the readers stop between lines, and [`Out::Paused`] says so after every event before
    /// it (ADR 0281). A pause asked already stands. Refused once the input closed, while an
    /// earlier pause that was resumed still waits for the writer, or through a host.
    pub fn pause(&self) -> Result<(), NotSent> {
        if self.hosted() {
            return Err(NotSent::Closed);
        }
        self.input.with(|queue| {
            let Some(n) = self.pausing.ask()? else {
                return Ok(());
            };
            queue.pause(n).inspect_err(|_| self.pausing.resume())
        })
    }

    /// Copies of the paused stream's pipes, for the instance that takes it over: once, after
    /// [`Out::Paused`].
    pub fn take_pipes(&self) -> Option<Pipes> {
        self.pausing.take()
    }

    /// Lets a paused stream go on where it stopped, as when the restart stays here: nothing
    /// read or waiting was lost.
    pub fn resume(&self) {
        self.pausing.resume();
    }

    /// Interrupts the process with `SIGINT`, the process alone: the CLI ends the turn, then
    /// itself (ADR 0165, measured).
    pub fn interrupt(&self) {
        self.process.interrupt();
    }

    /// Closes standard input once the writer has written what waits: the writer's queue goes,
    /// and a pause no longer holds it.
    fn close_input(&self) {
        self.input.close();
        self.pausing.end();
    }

    /// Whether a host runs the process (ADR 0312, step 3b): a restart lets its host go for the
    /// new instance to attach, or ends and resumes it (step 5).
    pub fn hosted(&self) -> bool {
        self.process.hosted()
    }

    /// The process ID of the process's host, if a host runs it: one this oso started or
    /// attached (ADR 0312, step 6b).
    #[cfg(unix)]
    pub fn host_pid(&self) -> Option<u32> {
        self.process.host_id()
    }

    /// Whether the process's host ended with no end of its said: it crashed, or was killed
    /// (ADR 0312, section 9). Said before the stream's end is handed on.
    pub fn host_crashed(&self) -> bool {
        self.process.host_crashed()
    }

    /// Keeps `blob` in the process's host for the next oso (`carry::host_blob`), in place of
    /// what it held; nothing without a host (ADR 0312, step 4a).
    pub fn keep_in_host(&self, blob: Vec<u8>) {
        self.process.keep_in_host(blob);
    }

    /// Lets the process's host go, as this oso exits for a restart whose new instance attaches
    /// it: `claude` runs on with its input open, and nothing is signalled (ADR 0312, step 5).
    /// Nothing without a host.
    pub fn detach(&self) {
        self.process.detach();
    }

    /// The process's id, until it is reaped, or, carried, has gone.
    pub fn pid(&self) -> Option<u32> {
        (!self.reaped.load(Ordering::Acquire)).then(|| self.process.id())
    }

    /// Kills the process's group at once if it is not reaped yet: its end was said with no
    /// reap, as when its reader failed. Whether it was not.
    pub fn kill_unreaped(&self) -> bool {
        let unreaped = self.pid().is_some();
        if unreaped {
            self.kill();
        }
        unreaped
    }

    /// Kills the process's group at once, as oso exits.
    pub fn kill(&self) {
        self.close_input();
        self.process.kill();
    }
}

fn named(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .map(drop)
}

mod batch;
#[cfg(unix)]
pub(crate) mod host;
mod ids;
mod kept;
pub mod leads;
mod pause;
mod process;
mod read;
mod stop;
mod write;

#[cfg(all(test, unix))]
mod replies_tests;
#[cfg(test)]
mod tests;
