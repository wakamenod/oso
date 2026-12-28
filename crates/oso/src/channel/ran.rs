//! The socket on which the hooks of a worker in Claude Code's own interface tell of its commands, and a hook's
//! end of it (ADR 0352, section 5).
//!
//! Must not depend on: `app`, `sessions`, or what a line says; the caller judges who connects and takes the line.
//!
//! - **Who connects is judged before a byte is read,** by its process and its parent's. Any other than a
//!   worker's hook is closed at once and takes no place.
//! - A connection is one line, and it is answered by being closed: a hook that waited for that still ran as it
//!   was judged.
//! - No line wakes the UI thread.

use std::io::{self, BufReader, Read as _, Write as _};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{ControlDir, ControlListener, ControlStream, Peer, Socket};

use super::mcp::follower;
use super::{Channel, server};

/// The longest line of a hook's, in bytes.
pub const MAX_LINE: usize = 32 << 10;
/// How long a connection has to send its line.
#[cfg(not(test))]
const LINE_WITHIN: Duration = Duration::from_secs(1);
#[cfg(test)]
const LINE_WITHIN: Duration = Duration::from_millis(300);
/// How long a hook waits for oso in all.
const GIVE_UP: Duration = Duration::from_secs(2);
/// How long this oso's own listener before may take to close, and how often it is looked for.
const CLOSES: Duration = Duration::from_millis(500);
const AGAIN: Duration = Duration::from_millis(20);
/// How the accept loop pauses after an error, so that one that lasts cannot spin.
const BACKOFF: Duration = Duration::from_millis(100);

/// Who connected, and when its parent started, as the system says.
#[derive(Debug)]
pub struct Caller {
    pub peer: Peer,
    pub parent_started: Option<SystemTime>,
}

/// What takes a caller's line: `None` for one that did not come whole in time.
pub type Take = Box<dyn FnOnce(Option<&str>) + Send>;

/// Listens on `<pid>-ran.sock` until the channel is dropped. `judge` says of each caller, on the thread that
/// accepts, whether its line is taken, and by what. It binds in the file system, so call it off the UI thread.
///
/// # Errors
///
/// Why the socket cannot be listened on, or no thread be started.
pub fn start_ran<J>(judge: J) -> io::Result<Channel>
where
    J: Fn(&Caller) -> Option<Take> + Send + 'static,
{
    listen_in(ControlDir::open()?, judge)
}

fn listen_in<J>(dir: ControlDir, judge: J) -> io::Result<Channel>
where
    J: Fn(&Caller) -> Option<Take> + Send + 'static,
{
    let until = Instant::now() + CLOSES;
    let listener = loop {
        match dir.listen(Socket::Ran) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && Instant::now() < until => {
                thread::sleep(AGAIN);
            }
            listener => break listener?,
        }
    };
    let cleanup = listener.cleanup_guard();
    let path = listener.socket_path();
    let shared = Arc::new(server::Shared::default());
    let stops = Arc::clone(&shared);
    thread::Builder::new()
        .name("oso-ran-accept".into())
        .spawn(move || accept(&listener, &stops, &judge))?;
    Ok(Channel {
        dir,
        socket: Socket::Ran,
        path,
        pid: std::process::id(),
        shared,
        cleanup: Some(cleanup),
    })
}

fn accept<J>(listener: &ControlListener, shared: &server::Shared, judge: &J)
where
    J: Fn(&Caller) -> Option<Take>,
{
    loop {
        let accepted = listener.accept();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let stream = match accepted {
            Ok(stream) => stream,
            Err(e) => {
                log::warn!("the hooks' socket: {e}");
                if e.kind() != io::ErrorKind::PermissionDenied {
                    thread::sleep(BACKOFF);
                }
                continue;
            }
        };
        let peer = stream.peer();
        let parent_started = (peer.parent.as_ref()).and_then(|parent| {
            oso_platform::process::start_time(parent.pid())
                .ok()
                .flatten()
        });
        let caller = Caller {
            peer,
            parent_started,
        };
        // Dropped here, a connection is closed.
        let Some(take) = judge(&caller) else { continue };
        let spawned = (thread::Builder::new().name("oso-ran-read".into()))
            .spawn(move || take(read(stream).as_deref()));
        if let Err(e) = spawned {
            log::warn!("the hooks' socket: cannot start a thread: {e}");
        }
    }
}

/// The one line of `stream`, if it comes whole in time. Closes `stream` once it is read.
fn read(stream: ControlStream) -> Option<String> {
    let until = Instant::now() + LINE_WITHIN;
    let mut reader = BufReader::new(stream.take(MAX_LINE as u64 + 1));
    let mut line = Vec::new();
    loop {
        let left = until.checked_duration_since(Instant::now())?;
        let left = left.max(Duration::from_millis(1));
        let _ = reader.get_ref().get_ref().set_read_timeout(Some(left));
        match std::io::BufRead::read_until(&mut reader, b'\n', &mut line) {
            Ok(_) if line.last() == Some(&b'\n') => {
                line.pop();
                return String::from_utf8(line).ok();
            }
            Ok(_) => return None,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Tells the oso `pid`, or the one that took over from it, `line`, and waits until it has it, [`GIVE_UP`] at
/// most: a hook's end.
///
/// # Errors
///
/// Why `line` did not reach an oso.
pub fn tell(pid: u32, line: &str) -> io::Result<()> {
    let dir = ControlDir::open_existing()?;
    let connect = |pid| dir.connect(Socket::Ran, Some(pid));
    let (found, stream) = connect(pid).or_else(|e| follower(pid).map_or(Err(e), connect))?;
    tell_on(found, stream, line)
}

fn tell_on(oso: u32, mut stream: ControlStream, line: &str) -> io::Result<()> {
    // The directory keeps other users out. The name is the listener's own, unless another process of the user's
    // took it.
    let served = stream.peer().process.is_some_and(|peer| peer.pid() == oso);
    if !served {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the socket is another process's",
        ));
    }
    stream.set_write_timeout(Some(GIVE_UP))?;
    stream.set_read_timeout(Some(GIVE_UP))?;
    stream.write_all(format!("{line}\n").as_bytes())?;
    // oso says nothing: it closes.
    stream.read(&mut [0; 1]).map(|_| ())
}

#[cfg(all(test, unix))]
mod tests;
