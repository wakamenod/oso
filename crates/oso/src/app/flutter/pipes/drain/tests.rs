//! What the reading thread says of a pipe that something still holds.
//!
//! Must not depend on: a run, or how fast this computer is.

use std::io::{self, Write as _};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use super::super::Stream;
use super::Ender;

/// How long a test waits for what must come.
const WAIT: Duration = Duration::from_secs(20);

#[derive(Debug, PartialEq, Eq)]
enum Told {
    Read(usize),
    Drained,
    Closed,
}

/// Reads `from` on its thread, each piece sent only after `slow`.
fn read(from: io::PipeReader, slow: Duration) -> (Stream, Ender, Receiver<Told>) {
    let (tell, told) = mpsc::channel();
    let (drained, closed) = (tell.clone(), tell.clone());
    let (stream, ender) = Stream::read_past_end(
        "test-read",
        from,
        move |piece| {
            thread::sleep(slow);
            tell.send(Told::Read(piece.len())).is_ok()
        },
        move || drop(drained.send(Told::Drained)),
        move || drop(closed.send(Told::Closed)),
    )
    .unwrap();
    (stream, ender, told)
}

#[test]
fn all_that_was_written_is_sent_before_it_is_said_however_slow_the_thread_is() {
    let (from, mut held) = io::pipe().unwrap();
    let (stream, ender, told) = read(from, Duration::from_millis(300));
    held.write_all(b"first").unwrap();
    // The thread is on its way with that one, or not yet at it, as this comes and the tool ends.
    held.write_all(b", and the last").unwrap();
    ender.tool_ended();
    let mut bytes = 0;
    loop {
        match told.recv_timeout(WAIT).unwrap() {
            Told::Read(read) => {
                bytes += read;
                stream.handled();
            }
            Told::Drained => break,
            Told::Closed => panic!("it is held"),
        }
    }
    assert_eq!(bytes, "first, and the last".len());
    // What holds the pipe is read on, and nothing is said twice.
    held.write_all(b"more").unwrap();
    assert_eq!(told.recv_timeout(WAIT), Ok(Told::Read(4)));
    drop(held);
    assert_eq!(told.recv_timeout(WAIT), Ok(Told::Closed));
}

#[test]
fn nothing_is_said_while_the_tool_runs_and_its_end_with_the_pipe_s_says_both() {
    let (from, held) = io::pipe().unwrap();
    let (_stream, ender, told) = read(from, Duration::ZERO);
    let quiet = told.recv_timeout(Duration::from_millis(100));
    assert_eq!(quiet, Err(RecvTimeoutError::Timeout));
    drop(held);
    assert_eq!(told.recv_timeout(WAIT), Ok(Told::Drained));
    assert_eq!(told.recv_timeout(WAIT), Ok(Told::Closed));
    ender.tool_ended();
}

#[test]
fn what_never_stops_writing_does_not_hold_the_word_back() {
    let (from, mut held) = io::pipe().unwrap();
    let (stream, ender, told) = read(from, Duration::ZERO);
    let writes = thread::spawn(move || while held.write_all(&[b'x'; 4096]).is_ok() {});
    ender.tool_ended();
    loop {
        match told.recv_timeout(WAIT).unwrap() {
            Told::Read(_) => stream.handled(),
            Told::Drained => break,
            Told::Closed => panic!("it is held"),
        }
    }
    // With nothing to take the pieces, the thread ends and the pipe with it.
    drop((stream, told));
    writes.join().unwrap();
}
