//! `oso FILE` in a terminal of an oso that runs: the socket on which that oso is asked to open the
//! files, and the command's end of it (ADR 0394).
//!
//! Must not depend on: `app`, the terminals, or how a command line is written; the caller says
//! which terminal has a process group in the foreground, and opens the files.
//!
//! - **Who asks is judged before a byte is read,** and again just before the files open
//!   ([`asker`]). The person is asked nothing.
//! - **A connection is one request and one answer,** each a line of JSON. The answer is one of
//!   oso's own words. It never says whether a file was open or what it holds.
//! - **The command asks each oso of the user's in turn,** as a terminal's foreground is one oso's
//!   alone. Any program of the user can listen there, and the command cannot tell it from oso: such
//!   a one learns the paths, which it could as well by other ways.

pub mod asker;
pub mod command;
pub mod wire;

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{ControlDir, ControlListener, ControlStream, Socket};

use self::asker::{Asker, Refusal};
use self::wire::{Answer, Request};
use super::{Channel, server};

/// The longest request, in bytes: 64 paths of 4 KiB, escaped.
pub const MAX_LINE: usize = 1 << 20;
/// How long a connection has to send its request.
#[cfg(not(test))]
const LINE_WITHIN: Duration = Duration::from_secs(2);
#[cfg(test)]
const LINE_WITHIN: Duration = Duration::from_millis(300);
/// How long the command waits for one oso's answer: longer than that oso takes to give a request up,
/// so that the command never starts an oso for files that another still opens.
const ANSWER_WITHIN: Duration = Duration::from_secs(20);
/// How long the person may keep the files waiting by typing on, and how often oso looks.
const QUIET_WITHIN: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// How long a waiting program's end, and the person's, may go unseen.
const GONE_LOOK: Duration = Duration::from_millis(100);
/// The most connections served at once: one that says nothing holds its place for
/// [`LINE_WITHIN`], and one that waits for as long as the person takes.
const MAX_SERVED: usize = 16;
/// How the accept loop pauses after an error, so that one that lasts cannot spin.
const BACKOFF: Duration = Duration::from_millis(100);

/// How the person ended a program's wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Done with every file, each saved.
    Done,
    GaveUp,
}

/// A program's wait, as its connection holds it.
#[derive(Debug)]
pub struct Waiting {
    pub ended: mpsc::Receiver<End>,
    /// Dropped as the program goes, which the app sees once [`Host::went`] tells it to look.
    pub program: Arc<()>,
}

/// What the app did with files asked for.
#[derive(Debug)]
pub enum Opened {
    Yes,
    /// For a request that waits: they are open, and the end comes there.
    Waits(Waiting),
    /// The person is typing or answers a question: ask again. Asked with `anyway`, the app opens
    /// them without taking the keyboard.
    NotYet,
    /// The terminal is a hosted session's, and the person did not just press a key there.
    TooLate,
    /// The terminal is gone, or oso is ending.
    Gone,
}

/// The oso that listens: which of its terminals has a process group in the foreground, and the
/// opening of files for a program in one.
pub trait Host<T>: Send + Sync + 'static {
    /// The terminal that has `group` in the foreground now, if one of oso's has.
    fn in_front(&self, group: u32) -> Option<T>;
    /// Opens what a program in `terminal` asks for, even where the person is busy if `anyway`.
    /// The program started at `started`.
    fn open(&self, terminal: &T, asked: &Request, started: SystemTime, anyway: bool) -> Opened;
    /// A program that waited went before the person was done.
    fn went(&self);
}

/// Listens on `<pid>-edit.sock` until the channel is dropped, for `host`. It binds in the file
/// system, so call it off the UI thread.
///
/// # Errors
///
/// Why the socket cannot be listened on, or no thread be started.
pub fn start_edit<T: 'static>(host: impl Host<T>) -> io::Result<Channel> {
    listen_in(ControlDir::open()?, host)
}

fn listen_in<T: 'static>(dir: ControlDir, host: impl Host<T>) -> io::Result<Channel> {
    let listener = dir.listen(Socket::Edit)?;
    let cleanup = listener.cleanup_guard();
    let path = listener.socket_path();
    let shared = Arc::new(server::Shared::default());
    let stops = Arc::clone(&shared);
    let host = Arc::new(host);
    thread::Builder::new()
        .name("oso-edit-accept".into())
        .spawn(move || accept(&listener, &stops, &host))?;
    Ok(Channel {
        dir,
        socket: Socket::Edit,
        path,
        pid: std::process::id(),
        shared,
        cleanup: Some(cleanup),
    })
}

fn accept<T: 'static, H: Host<T>>(
    listener: &ControlListener,
    shared: &server::Shared,
    host: &Arc<H>,
) {
    let served = Arc::new(AtomicUsize::new(0));
    loop {
        let accepted = listener.accept();
        // Noted at once: a process that started later is not the one that connected.
        let connected = SystemTime::now();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let mut stream = match accepted {
            Ok(stream) => stream,
            Err(e) => {
                log::warn!("the edit socket: {e}");
                if e.kind() != io::ErrorKind::PermissionDenied {
                    thread::sleep(BACKOFF);
                }
                continue;
            }
        };
        if served.fetch_add(1, Ordering::AcqRel) >= MAX_SERVED {
            served.fetch_sub(1, Ordering::AcqRel);
            answer(&mut stream, Answer::Busy);
            continue;
        }
        let (host, done) = (Arc::clone(host), Arc::clone(&served));
        let spawned = (thread::Builder::new().name("oso-edit-client".into())).spawn(move || {
            serve(&mut stream, connected, &*host);
            done.fetch_sub(1, Ordering::AcqRel);
        });
        if let Err(e) = spawned {
            served.fetch_sub(1, Ordering::AcqRel);
            log::warn!("the edit socket: cannot start a thread: {e}");
        }
    }
}

/// Serves one connection, made at `connected`, to its answer.
fn serve<T>(stream: &mut ControlStream, connected: SystemTime, host: &impl Host<T>) {
    let judge = |stream: &ControlStream| {
        asker::judge(
            connected,
            || Asker::at(stream),
            |group| host.in_front(group),
        )
    };
    let first = match judge(stream) {
        Ok((asker, _)) => asker,
        // One that is gone hears nothing.
        Err(Refusal::Unknown) => return,
        Err(_) => return answer(stream, Answer::NotYours),
    };
    let Some(asked) = read(stream).as_deref().and_then(Request::of) else {
        return answer(stream, Answer::NoRequest);
    };
    let until = Instant::now() + QUIET_WITHIN;
    loop {
        // Again, as the files open only for a program that is in front as they do.
        let terminal = match judge(stream) {
            Ok((asker, terminal)) if asker == first => terminal,
            _ => return answer(stream, Answer::NotYours),
        };
        let anyway = Instant::now() >= until;
        match host.open(&terminal, &asked, first.started, anyway) {
            Opened::Yes => return answer(stream, Answer::Opened),
            Opened::Waits(Waiting { ended, program }) => {
                answer(stream, Answer::Opened);
                let end = wait(stream, &ended);
                drop(program);
                match end {
                    Some(End::Done) => answer(stream, Answer::Done),
                    Some(End::GaveUp) => answer(stream, Answer::GaveUp),
                    None => host.went(),
                }
                return;
            }
            Opened::TooLate => return answer(stream, Answer::TooLate),
            Opened::NotYet if !anyway => thread::sleep(LOOK_AGAIN),
            Opened::NotYet | Opened::Gone => return answer(stream, Answer::Busy),
        }
    }
}

/// Waits for the person's end, as long as they take. `None` once the program went, or oso lets the
/// wait go.
fn wait(stream: &mut ControlStream, ends: &mpsc::Receiver<End>) -> Option<End> {
    let _ = stream.set_read_timeout(Some(GONE_LOOK));
    loop {
        match ends.try_recv() {
            Ok(end) => return Some(end),
            Err(mpsc::TryRecvError::Disconnected) => return None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // It says nothing more: anything that comes, its end above all, ends the wait.
        match stream.read(&mut [0; 1]) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Ok(_) | Err(_) => return None,
        }
    }
}

fn answer(stream: &mut ControlStream, answer: Answer) {
    let _ = stream.set_write_timeout(Some(LINE_WITHIN));
    let _ = stream.write_all(format!("{}\n", answer.word()).as_bytes());
}

/// The one line of `stream`, if it comes whole within [`LINE_WITHIN`].
fn read(stream: &mut ControlStream) -> Option<String> {
    read_line(stream, MAX_LINE, LINE_WITHIN)
}

fn read_line(stream: &mut ControlStream, most: usize, within: Duration) -> Option<String> {
    let until = Instant::now() + within;
    let mut reader = BufReader::new(stream.take(most as u64 + 1));
    let mut line = Vec::new();
    loop {
        let left = until.checked_duration_since(Instant::now())?;
        let left = left.max(Duration::from_millis(1));
        let _ = reader.get_ref().get_ref().set_read_timeout(Some(left));
        match reader.read_until(b'\n', &mut line) {
            Ok(_) if line.last() == Some(&b'\n') => {
                line.pop();
                return String::from_utf8(line).ok();
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Ok(_) | Err(_) => return None,
        }
    }
}

/// How a command's wait ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Waited {
    Done,
    GaveUp,
    /// The oso that had the files went before the person was done.
    OsoWent,
    /// It did not come to waiting.
    Not(Asked),
}

/// As [`ask`], for a request that waits: returns once the person is done or gave up.
pub fn ask_and_wait(asked: &Request) -> Waited {
    let Ok(dir) = ControlDir::open_existing() else {
        return Waited::Not(Asked::NoOso);
    };
    // Whatever build it is, a program that waits goes to the oso whose terminal it is in.
    let mut taken = None;
    match ask_in(&dir, asked, |_| true, &mut taken) {
        Asked::Opened => taken.map_or(Waited::OsoWent, waited),
        not => Waited::Not(not),
    }
}

/// How the wait on `stream` ends: by oso's last word, however long it takes.
fn waited(mut stream: ControlStream) -> Waited {
    let _ = stream.set_read_timeout(None);
    let mut word = String::new();
    let _ = BufReader::new((&mut stream).take(64)).read_line(&mut word);
    match Answer::of(word.trim_end()) {
        Some(Answer::Done) => Waited::Done,
        Some(Answer::GaveUp) => Waited::GaveUp,
        _ => Waited::OsoWent,
    }
}

/// How the command's asking ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// The oso that holds this terminal opened the files.
    Opened,
    /// That oso could not take them now.
    Busy,
    /// The terminal is a session's, and the person's last key there was too long ago.
    TooLate,
    /// No oso that runs this same program holds this terminal: the command starts one.
    NoOso,
}

/// Asks the running osos for the one that holds this process's terminal, and has it open what
/// `asked` names.
pub fn ask(asked: &Request) -> Asked {
    let Ok(dir) = ControlDir::open_existing() else {
        return Asked::NoOso;
    };
    // Another build, as a development one started in a terminal of the installed oso, opens its files
    // itself.
    ask_in(
        &dir,
        asked,
        |stream| stream.peer().runs_this_program,
        &mut None,
    )
}

fn ask_in(
    dir: &ControlDir,
    asked: &Request,
    same_program: impl Fn(&ControlStream) -> bool,
    taken: &mut Option<ControlStream>,
) -> Asked {
    let request = asked.line();
    for pid in dir.pids(Socket::Edit).unwrap_or_default() {
        let Ok((_, mut stream)) = dir.connect(Socket::Edit, Some(pid)) else {
            continue;
        };
        if !same_program(&stream) {
            continue;
        }
        match ask_one(&mut stream, &request) {
            Some(Answer::Opened) => {
                *taken = Some(stream);
                return Asked::Opened;
            }
            Some(Answer::Busy) => return Asked::Busy,
            Some(Answer::TooLate) => return Asked::TooLate,
            _ => {}
        }
    }
    Asked::NoOso
}

fn ask_one(stream: &mut ControlStream, request: &str) -> Option<Answer> {
    stream.set_write_timeout(Some(LINE_WITHIN)).ok()?;
    // A refusal may come before the request is read, and closes the socket: it is read still.
    let _ = stream.write_all(format!("{request}\n").as_bytes());
    Answer::of(&read_line(stream, 64, ANSWER_WITHIN)?)
}

#[cfg(all(test, unix))]
mod tests;
