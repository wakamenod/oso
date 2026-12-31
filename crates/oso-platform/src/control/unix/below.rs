//! Waiting for the one connection of a process that oso started (ADR 0371): a debug adapter that
//! connects to oso instead of speaking over its own streams.
//!
//! Must not depend on: what is said over the connection, or how the process was started.
//!
//! - **The check counts, not the path:** the process gets the path as an argument, which every program
//!   of the user can read in the system's list. So who is at the other end is asked of the system, of
//!   the very connection, as soon as it is taken.
//! - A foreign connection is closed unread, and the wait goes on: an oso that removes old files
//!   ([`ControlDir::remove_stale`](super::ControlDir::remove_stale)) knocks on every socket there.
//! - Nothing here blocks but the pause between two looks, which comes after a foreign connection too.
//!   So many of them neither spin the thread nor move the end of the wait.

use std::io;
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::{Duration, Instant};

use super::{ControlListener, ControlStream, peer};

/// The pause between two looks for a connection.
const PAUSE: Duration = Duration::from_millis(10);

impl ControlListener {
    /// Waits for the connection of `process`, a child of this one that is not reaped yet, or of a
    /// process below it, and then listens no more: the socket's file is gone when this returns. `None`
    /// if `stop` said so, which is asked every few milliseconds.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::TimedOut`] if none came until `until`, whatever else connected, or if the
    /// system refuses to listen on.
    pub fn accept_below(
        self,
        process: u32,
        until: Instant,
        mut stop: impl FnMut() -> bool,
    ) -> io::Result<Option<ControlStream>> {
        self.listener.set_nonblocking(true)?;
        while !stop() {
            if Instant::now() >= until {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "no connection came in time",
                ));
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Ok(stream) = judged(stream, process) {
                        return Ok(Some(stream));
                    }
                }
                Err(error) if passes(&error) => {}
                Err(error) => return Err(error),
            }
            thread::sleep(PAUSE);
        }
        Ok(None)
    }
}

/// Whether the listener is as good as before `error`: nobody waits, or one who did is gone.
fn passes(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
    )
}

/// `stream` if its other end runs as the same user, is there still, and is `process` or below it.
fn judged(stream: UnixStream, process: u32) -> io::Result<ControlStream> {
    // macOS hands the listener's mode on.
    stream.set_nonblocking(false)?;
    let stream = ControlStream::verified(stream)?;
    if peer::runs_below(&stream.0, process) {
        Ok(stream)
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write};
    use std::path::PathBuf;
    use std::thread;
    use std::time::{Duration, Instant};
    use std::{env, fs, process};

    use super::{ControlListener, PAUSE};
    use crate::control::{ControlDir, Socket};

    /// Long enough for a busy machine; no test waits for it.
    const LONG: Duration = Duration::from_secs(30);

    struct Scratch(PathBuf);

    impl Scratch {
        /// A private directory of its own, and a socket in it for a debug adapter.
        fn listening(test: &str) -> (Self, ControlDir, ControlListener) {
            let path = env::temp_dir().join(format!("osob-{}-{test}", process::id()));
            let _ = fs::remove_dir_all(&path);
            let dir = ControlDir::at(&path).unwrap();
            let listener = dir.listen(Socket::Debug(1)).unwrap();
            (Self(path), dir, listener)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The process that started this one, below which this one is.
    fn parent() -> u32 {
        std::os::unix::process::parent_id()
    }

    #[test]
    fn the_process_or_one_below_it_is_taken_and_the_socket_goes() {
        for (name, process) in [("own", process::id()), ("up", parent())] {
            let (_scratch, dir, listener) = Scratch::listening(name);
            let path = listener.socket_path();
            let (_, mut theirs) = dir.connect(Socket::Debug(1), Some(process::id())).unwrap();
            let mut ours = (listener.accept_below(process, Instant::now() + LONG, || false))
                .unwrap()
                .unwrap();
            assert!(!path.exists());
            assert!(dir.connect(Socket::Debug(1), Some(process::id())).is_err());
            // A read waits for what comes, as before the wait.
            let writes = thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                theirs.write_all(b"hi").unwrap();
            });
            let mut read = [0; 2];
            ours.read_exact(&mut read).unwrap();
            assert_eq!(&read, b"hi");
            writes.join().unwrap();
        }
    }

    #[test]
    fn a_foreign_process_is_closed_unread_and_the_wait_goes_on() {
        let (_scratch, dir, listener) = Scratch::listening("one");
        // No process has this number, so this one is not below it.
        let waits = thread::spawn(move || {
            listener.accept_below(1 << 30, Instant::now() + Duration::from_millis(300), || {
                false
            })
        });
        for _ in 0..3 {
            let (_, mut knock) = dir.connect(Socket::Debug(1), Some(process::id())).unwrap();
            let _ = knock.write_all(b"let me in");
            // Its end, or its end with what was not read thrown away.
            match knock.read(&mut [0; 8]) {
                Ok(read) => assert_eq!(read, 0),
                Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
            }
        }
        let error = waits.join().unwrap().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn many_knocks_neither_move_the_limit_nor_spin() {
        let (_scratch, dir, listener) = Scratch::listening("many");
        let started = Instant::now();
        let limit = Duration::from_millis(300);
        let waits = thread::spawn(move || {
            let mut looks = 0;
            let end = listener.accept_below(1 << 30, Instant::now() + limit, || {
                looks += 1;
                false
            });
            (end.unwrap_err().kind(), looks, started.elapsed())
        });
        // Until nobody listens any more.
        let mut open = Vec::new();
        while !waits.is_finished() {
            open.extend(dir.connect(Socket::Debug(1), Some(process::id())));
            open.truncate(64);
        }
        let (kind, looks, took) = waits.join().unwrap();
        assert_eq!(kind, ErrorKind::TimedOut);
        assert!(took >= limit);
        // Each look but the last is followed by the pause.
        let most = took.as_millis() / PAUSE.as_millis() + 1;
        assert!(looks <= most, "{looks} looks in {took:?}");
    }

    #[test]
    fn a_stop_ends_the_wait_and_takes_the_socket_along() {
        let (_scratch, _, listener) = Scratch::listening("stop");
        let path = listener.socket_path();
        let mut looks = 0;
        let stopped = listener.accept_below(process::id(), Instant::now() + LONG, || {
            looks += 1;
            looks == 3
        });
        assert!(stopped.unwrap().is_none());
        assert!(!path.exists());
    }

    #[test]
    fn a_path_that_is_one_byte_too_long_is_said_and_the_longest_works() {
        let (scratch, ..) = Scratch::listening("long");
        let name = Socket::Debug(1).file_name(process::id());
        let fits = |length: usize| {
            let path = PathBuf::from("/").join("x".repeat(length - 1));
            std::os::unix::net::SocketAddr::from_pathname(path).is_ok()
        };
        let longest = (1..200).take_while(|&length| fits(length)).last().unwrap();
        // The directory, a slash and the name.
        let used = scratch.0.as_os_str().len() + 1 + 1 + name.len();
        let in_dir = |length: usize| ControlDir::at(scratch.0.join("d".repeat(length))).unwrap();
        let dir = in_dir(longest - used);
        let listener = dir.listen(Socket::Debug(1)).unwrap();
        assert_eq!(listener.socket_path().as_os_str().len(), longest);
        drop(listener);
        let error = in_dir(longest - used + 1)
            .listen(Socket::Debug(1))
            .unwrap_err();
        assert!(error.to_string().contains("too long"), "{error}");
    }
}
