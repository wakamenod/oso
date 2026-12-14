//! A native session's `claude -p` started through its host (ADR 0312, step 3b): the host
//! spawned, its start sent and its hello read, then the stream's threads over its connection.
//!
//! Must not depend on: `app` or the UI thread; the start thread connects, and the threads read
//! and write the connection.
//!
//! - A dev build starts a session through its host while `OSO_DEV_SESSION_HOST` is `1`, on
//!   macOS, and only if the host is beside oso's executable ([`wanted`]). Otherwise, or if the
//!   host refuses its start, says nothing within [`QUIET_PEER`] or goes, the session starts as
//!   before, `claude` oso's own child.
//! - The host is oso's child, in a session of its own, with one end of a pair as its
//!   descriptor 3, its standard streams closed or discarded. It runs in `/`, and the session's
//!   project is left out of its `PATH`, as of `claude`'s, which it passes on. `claude`'s
//!   variables go in the start by value: the base set comes from the host's own.
//! - `oso-native-host-write` writes every frame for the host, in order, from a queue that never
//!   waits: its input, signals, acks and pins. A write the host does not take within
//!   [`HOST_WRITE`] closes the connection, which ends the stream.
//! - `oso-native-read` reads the host's frames into events, as the pipe's reader reads lines.
//!   It never waits for the batcher: a host drops an owner that does not read within its
//!   [`QUIET_PEER`]. What waits for the batcher is bounded by the host's log instead, as the log
//!   holds `claude` back past its bound until lines are acked, and the batcher acks each line
//!   only once it was handed on. Each line the reader keeps is pinned in the log.
//! - `oso-native-write` writes the person's messages as before, each line as one input frame.
//! - Signals go to the host as frames: an interrupt to `claude` alone, the others to its group.
//!   As oso exits, or a stream is killed, the host is sent `SIGTERM`, and it ends `claude` as a
//!   stop does (question 3, (a)).
//! - `oso-native-host-reap` waits for the host to end: once it acked `claude`'s end, or at
//!   `SIGTERM`.
//! - A stream through a host never pauses for `oso-restart`: a restart ends and resumes it
//!   (question 2, (a)).
//! - The start carries the blob, what the next oso needs back that no line says, and the app
//!   sends it again as it changes (`carry::host_blob`, step 4a). The reader sets the log's floor
//!   at each turn's start: the line that wrote the person's message while no turn ran, so the
//!   next owner sees the turn from there.
//! - At its start, a dev build with the switch on attaches the hosts an earlier oso left
//!   (`found`, step 4b). Such a host is no child of oso's: it is ended by its id and start time,
//!   and the reader reads what it replays (`replay`) before its live lines.

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::fd::AsFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oso_platform::control::ControlStream;
use oso_platform::process::{self, Child, Executable, PassedFd, Signal, Sink, Source, Spawn};
use oso_session_host::limits::{MAX_LINE, QUIET_PEER};
use oso_session_host::wire::{
    Claude, FromHost, Kind, Signal as HostSignal, Spec, StateDir, ToHost, VERSIONS, read_frame,
    write_frame,
};

use replay::{Replay, Settled};

use super::batch::{self, Acks};
use super::kept::Kept;
use super::pause::Pausing;
use super::process::Process;
use super::read::{Item, item};
use super::write::Queue;
use super::{Deliver, MAX_ERR, Stream, named};
use crate::sessions::native::wire::{self, Event};

/// How long a frame may wait for the host to take it before the connection closes.
const HOST_WRITE: Duration = Duration::from_secs(10);
/// How often the reaper asks whether the host has ended.
const REAP_POLL: Duration = Duration::from_millis(200);
/// A variable its host is started with, as `claude`'s private directory is the one oso's
/// environment names.
const HOST_INHERITS: [&str; 1] = ["XDG_RUNTIME_DIR"];

/// Whether this oso attaches at its start the hosts an earlier one left (step 4b): a dev build
/// on macOS, while `OSO_DEV_SESSION_HOST` is `1`. Nothing is read from disk to say so.
pub fn may_attach() -> bool {
    cfg!(all(feature = "dev", target_os = "macos"))
        && std::env::var_os("OSO_DEV_SESSION_HOST").is_some_and(|on| on == "1")
}

/// The host to start sessions through, if any: in a dev build on macOS, while
/// `OSO_DEV_SESSION_HOST` is `1`, the host beside oso's executable.
pub fn wanted() -> Option<Executable> {
    #[cfg(all(feature = "dev", target_os = "macos"))]
    if std::env::var_os("OSO_DEV_SESSION_HOST").is_some_and(|on| on == "1") {
        let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
        let host = oso.with_file_name("oso-session-host");
        std::fs::metadata(&host)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        return Executable::absolute(host).ok();
    }
    None
}

/// What `claude` is started with, as oso would spawn it.
pub struct ClaudeStart<'a> {
    pub program: &'a Executable,
    pub args: &'a [OsString],
    pub directory: &'a Path,
    pub project: Option<&'a Path>,
    /// Names of oso's variables it gets, on top of the base set.
    pub inherit: &'a [&'a str],
    pub set: &'a [(&'a str, &'a std::ffi::OsStr)],
    /// The session's id, which the host's hello names.
    pub session: &'a str,
    /// oso's state directory: the host lets in later only an oso of the same.
    pub state_dir: &'a Path,
    /// What the next oso needs back that no line says (`carry::host_blob`).
    pub blob: &'a [u8],
}

/// A host that started `claude` and said so.
#[derive(Debug)]
pub struct Connected {
    host: Host,
    connection: ControlStream,
    claude: u32,
}

/// A session's host: oso's child, or one an earlier oso started that this one attached.
#[derive(Debug)]
enum Host {
    Child(Arc<Mutex<Child>>),
    Attached(process::Carried),
}

impl Host {
    /// Sends it `SIGTERM`, if it is still the one started then: it ends `claude` as a stop
    /// does, then itself.
    fn terminate(&self) {
        match self {
            Self::Child(child) => {
                let _ = lock(child).terminate();
            }
            Self::Attached(host) => {
                if host.runs().unwrap_or(false) {
                    let _ = host.signal(Signal::Terminate);
                }
            }
        }
    }
}

/// Starts `host`, then `claude` through it as `claude` says, and reads its hello. On any
/// error the host is sent `SIGTERM`, and nothing was started that runs on.
pub fn connect(host: &Executable, claude: &ClaudeStart<'_>) -> io::Result<Connected> {
    let spec = spec(claude)?;
    let (mut ours, theirs) = ControlStream::pair()?;
    let child = process::spawn(&Spawn {
        executable: host,
        args: &[],
        cwd: Some(Path::new("/")),
        project: claude.project,
        inherit: &HOST_INHERITS,
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: true,
        set: &[],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })?;
    drop(theirs);
    let host = Arc::new(Mutex::new(child));
    reap(&host)?;
    let hello = (ours.set_read_timeout(Some(QUIET_PEER)))
        .and_then(|()| ours.set_write_timeout(Some(QUIET_PEER)))
        .and_then(|()| write_frame(&mut ours, &ToHost::Start(spec).to_bytes()))
        .and_then(|()| hello(&mut ours))
        .and_then(|pid| {
            ours.set_read_timeout(None)?;
            ours.set_write_timeout(Some(HOST_WRITE))?;
            Ok(pid)
        });
    match hello {
        Ok(claude) => Ok(Connected {
            host: Host::Child(host),
            connection: ours,
            claude,
        }),
        Err(e) => {
            let _ = lock(&host).terminate();
            Err(e)
        }
    }
}

/// The start for `claude`, by value.
fn spec(claude: &ClaudeStart<'_>) -> io::Result<Spec> {
    let bytes = |text: &std::ffi::OsStr| text.as_bytes().to_vec();
    let meta = std::fs::metadata(claude.state_dir)?;
    let oso = std::env::current_exe()?.canonicalize()?;
    let inherited = (claude.inherit.iter())
        .filter_map(|name| Some(((*name).to_owned(), bytes(&std::env::var_os(name)?))));
    let set = (claude.set.iter()).map(|(name, value)| ((*name).to_owned(), bytes(value)));
    Ok(Spec {
        versions: VERSIONS,
        program: bytes(claude.program.path().as_os_str()),
        args: claude.args.iter().map(|arg| bytes(arg)).collect(),
        env: inherited.chain(set).collect(),
        cwd: bytes(claude.directory.as_os_str()),
        session: claude.session.to_owned(),
        oso: bytes(oso.as_os_str()),
        state_dir: StateDir {
            device: meta.dev(),
            inode: meta.ino(),
        },
        blob: claude.blob.to_vec(),
    })
}

/// The host's hello: its `claude`'s id, if it runs.
fn hello(from: &mut ControlStream) -> io::Result<u32> {
    let body = read_frame(from)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    match FromHost::from_body(&body)? {
        FromHost::Hello(hello) => match hello.claude {
            Claude::Running { pid, .. } => Ok(pid),
            Claude::Ended(_) => Err(io::Error::other("the host's claude has ended")),
        },
        FromHost::Refused(why) => Err(io::Error::other(format!("the host refused: {why:?}"))),
        FromHost::Line(_) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Waits on a thread of its own for `host` to end, and reaps it.
fn reap(host: &Arc<Mutex<Child>>) -> io::Result<()> {
    let reaped = Arc::clone(host);
    let reaping = named("oso-native-host-reap", move || {
        loop {
            if !matches!(lock(&reaped).try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(REAP_POLL);
        }
    });
    reaping.inspect_err(|_| {
        let _ = lock(host).terminate();
    })
}

fn lock(child: &Mutex<Child>) -> std::sync::MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A native session's `claude` through its host, as the stream's threads see it.
#[derive(Debug)]
pub(super) struct Hosted {
    host: Host,
    claude: u32,
    frames: Sender<Vec<u8>>,
    /// `claude` ended, or the connection did.
    ended: AtomicBool,
    /// Its exit code, if it exited and the host said.
    status: Mutex<Option<i32>>,
}

impl Hosted {
    pub(super) fn id(&self) -> u32 {
        self.claude
    }

    /// Asks the host to send `claude`, or its group, `signal`.
    pub(super) fn signal(&self, signal: Signal, group: bool) {
        let signal = match signal {
            Signal::Interrupt => HostSignal::Interrupt,
            Signal::Terminate => HostSignal::Terminate,
            Signal::Kill => HostSignal::Kill,
        };
        let _ = (self.frames).send(ToHost::Signal { signal, group }.to_bytes());
    }

    pub(super) fn exited(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// Sends the host `SIGTERM`: it ends `claude` as a stop does, then itself.
    pub(super) fn kill(&self) {
        self.host.terminate();
    }

    /// Lets the host go: it keeps `claude`, its input open, for the next oso (ADR 0312, step
    /// 5). If this oso has gone before it is written, the connection's close does the same.
    pub(super) fn detach(&self) {
        let _ = self.frames.send(ToHost::Detach.to_bytes());
    }

    /// Keeps `blob` in the host for the next oso, in place of what it held.
    pub(super) fn keep(&self, blob: Vec<u8>) {
        let _ = self.frames.send(ToHost::Blob(blob).to_bytes());
    }

    /// Its status, once it ended.
    pub(super) fn status(&self) -> Option<i32> {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn end(&self, status: Option<i32>) {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
        self.ended.store(true, Ordering::Release);
    }
}

impl Stream {
    /// Reads and writes `connected`'s connection on threads of their own, handing what they
    /// read to `deliver`, then writes `initialize` and `first`, as [`Stream::run`] does. On any
    /// error, the host is sent `SIGTERM`.
    pub fn through(
        connected: Connected,
        first: Option<&str>,
        deliver: Deliver,
    ) -> io::Result<Self> {
        let stream = Self::start_through(connected, None, deliver)?;
        let started = (stream.request(
            wire::control::INITIALIZE,
            wire::control::Request::Initialize,
        ))
        .and_then(|()| first.map_or(Ok(()), |first| stream.send(first)));
        if started.is_err() {
            stream.kill();
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(stream)
    }

    /// The threads over `connected`'s connection, the reader's first lines `replay`'s.
    fn start_through(
        connected: Connected,
        replay: Option<Replay>,
        deliver: Deliver,
    ) -> io::Result<Self> {
        let Connected {
            host,
            connection,
            claude,
        } = connected;
        let (frames, to_write) = mpsc::channel();
        let hosted = Arc::new(Process::Hosted(Hosted {
            host,
            claude,
            frames: frames.clone(),
            ended: AtomicBool::new(false),
            status: Mutex::new(None),
        }));
        let reading = match connection.try_clone() {
            Ok(reading) => reading,
            Err(e) => {
                hosted.kill();
                return Err(e);
            }
        };
        let pausing = Arc::new(Pausing::new(Vec::new()));
        let reaped = Arc::new(AtomicBool::new(false));
        let (input, lines) = Queue::new();
        let stream = Self {
            process: Arc::clone(&hosted),
            input: Mutex::new(Some(input)),
            reaped: Arc::clone(&reaped),
            pausing: Arc::clone(&pausing),
        };
        let (queue, events) = mpsc::channel();
        let acks = frames.clone();
        let acks: Acks = Box::new(move |seq| {
            let _ = acks.send(ToHost::Ack(seq).to_bytes());
        });
        let pins = frames.clone();
        let started = named("oso-native-host-write", move || {
            write_frames(connection, &to_write);
        })
        .and_then(|()| {
            named("oso-native-batch", move || {
                batch::batch(&events, deliver, Some(acks));
            })
        })
        .and_then(|()| {
            let (hosted, pausing) = (Arc::clone(&hosted), Arc::clone(&pausing));
            named("oso-native-read", move || {
                let mut reading = reading;
                read(&mut reading, replay, &queue, &hosted, &pins);
                reaped.store(true, Ordering::Release);
                pausing.end();
            })
        })
        .and_then(|()| {
            named("oso-native-write", move || {
                let input = Input {
                    frames,
                    line: Vec::new(),
                };
                super::write::write(input, &lines, &pausing, |_| None);
            })
        });
        if let Err(e) = started {
            stream.kill();
            return Err(e);
        }
        Ok(stream)
    }
}

/// Writes each frame `to_write` gives to `connection`, until every sender has gone or a write
/// fails; then closes the connection, which ends the reader.
fn write_frames(mut connection: ControlStream, to_write: &Receiver<Vec<u8>>) {
    while let Ok(frame) = to_write.recv() {
        if write_frame(&mut connection, &frame).is_err() {
            break;
        }
    }
    connection.shutdown();
}

/// Reads the host's lines, `replay`'s first, then from `connection`, until `claude` ends or the
/// connection does, handing on its output's events, each line's number after them, and its
/// end with the end of its standard error; pinning in the log each line it keeps.
fn read(
    connection: &mut ControlStream,
    replay: Option<Replay>,
    queue: &Sender<Item>,
    process: &Process,
    pins: &Sender<Vec<u8>>,
) {
    let Process::Hosted(hosted) = process else {
        return;
    };
    let mut reader = Reader {
        pid: hosted.id(),
        kept: Kept::default(),
        pinned: Vec::new(),
        stderr: Vec::new(),
        status: None,
        // No turn runs before the first message, nor after a result.
        between_turns: true,
    };
    let mut ended = false;
    if let Some(replay) = replay {
        reader.pinned.clone_from(&replay.pins);
        let settled = replay.settled;
        for replayed in replay.lines {
            let event = replayed.event;
            if !reader.line(replayed.line, event, Some(&settled), queue, pins) {
                ended = true;
                break;
            }
        }
    }
    while !ended && let Ok(Some(body)) = read_frame(connection) {
        let Ok(FromHost::Line(line)) = FromHost::from_body(&body) else {
            break;
        };
        ended = !reader.line(line, None, None, queue, pins);
    }
    hosted.end(reader.status);
    let stderr = String::from_utf8_lossy(&reader.stderr).into_owned();
    let _ = queue.send(Item::Ended {
        status: reader.status,
        stderr,
    });
}

/// What the reader holds between the host's lines.
struct Reader {
    pid: u32,
    kept: Kept,
    pinned: Vec<u64>,
    stderr: Vec<u8>,
    /// `claude`'s exit code, once its end came with one.
    status: Option<i32>,
    between_turns: bool,
}

impl Reader {
    /// Hands on what `line` says, `event` its output read already, and then its number; of a
    /// line replayed, nothing `settled` says the oso before dealt with. Whether to read on.
    fn line(
        &mut self,
        line: oso_session_host::wire::Line,
        event: Option<Event>,
        settled: Option<&Settled>,
        queue: &Sender<Item>,
        pins: &Sender<Vec<u8>>,
    ) -> bool {
        let handed = match line.kind {
            Kind::Out => {
                let event = event.unwrap_or_else(|| wire::parse(&line.bytes));
                self.between_turns |= matches!(event, Event::Result(_));
                self.kept.note(&line.bytes, &event, Some(line.seq));
                pin(&self.kept, &mut self.pinned, pins);
                let dealt = settled.is_some_and(|settled| settled.dealt_with(&event, line.seq));
                (!dealt).then(|| item(event, self.pid))
            }
            Kind::Err => {
                self.stderr.extend_from_slice(&line.bytes);
                self.stderr
                    .drain(..self.stderr.len().saturating_sub(MAX_ERR));
                None
            }
            Kind::In => {
                let message = is_message(&line.bytes);
                if self.between_turns && message {
                    self.between_turns = false;
                    let _ = pins.send(ToHost::Floor(line.seq).to_bytes());
                }
                // The oso before wrote it: the app shows it as sent, unless its transcript did.
                (settled.is_some() && message)
                    .then(|| replay::wrote(&line.bytes))
                    .flatten()
                    .map(|text| Item::Event(Event::Wrote(text)))
            }
            Kind::Gap { bytes, .. } | Kind::Skipped { bytes } => {
                let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
                Some(Item::Event(Event::Unreadable { bytes }))
            }
            Kind::End(end) => {
                self.status = match end {
                    oso_session_host::wire::End::Code(code) => Some(code),
                    _ => None,
                };
                let _ = queue.send(Item::Seen(line.seq));
                return false;
            }
        };
        let gone = handed.is_some_and(|handed| queue.send(handed).is_err());
        !gone && queue.send(Item::Seen(line.seq)).is_ok()
    }
}

/// Whether `line`, one oso wrote to `claude`, is a message of the person's (`wire::user_message`).
fn is_message(line: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(line)
        .is_ok_and(|line| line.get("type").and_then(serde_json::Value::as_str) == Some("user"))
}

/// Pins in the host's log each line `kept` keeps that is not `pinned` yet, then unpins those
/// it no longer keeps.
fn pin(kept: &Kept, pinned: &mut Vec<u64>, frames: &Sender<Vec<u8>>) {
    let now = kept.pins();
    if now == *pinned {
        return;
    }
    let pin = now.iter().filter(|seq| !pinned.contains(seq));
    let unpin = pinned.iter().filter(|seq| !now.contains(seq));
    let sent = (pin.map(|seq| ToHost::Pin(*seq)))
        .chain(unpin.map(|seq| ToHost::Unpin(*seq)))
        .try_for_each(|frame| frames.send(frame.to_bytes()));
    if sent.is_ok() {
        *pinned = now;
    }
}

/// `claude`'s input through the host: each whole line written goes as one input frame, and
/// its end closes `claude`'s input.
struct Input {
    frames: Sender<Vec<u8>>,
    /// What was written of the line under way.
    line: Vec<u8>,
}

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            let (text, whole) = match piece.strip_suffix(b"\n") {
                Some(text) => (text, true),
                None => (piece, false),
            };
            if self.line.len() + text.len() > MAX_LINE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a line over the host's limit",
                ));
            }
            self.line.extend_from_slice(text);
            if whole {
                let line = std::mem::take(&mut self.line);
                (self.frames.send(ToHost::Input(line).to_bytes()))
                    .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.frames.send(ToHost::CloseInput.to_bytes());
    }
}

pub mod found;
mod replay;
#[cfg(test)]
mod tests;
