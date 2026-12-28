//! The hooks' socket with this process at both ends (ADR 0352, section 5).
//!
//! Must not depend on: `app` or `sessions`; it takes and counts lines itself.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_platform::control::{ControlDir, Socket};

use super::{Caller, LINE_WITHIN, MAX_LINE, Take, listen_in, tell_on};
use crate::channel::Channel;

const WAIT: Duration = Duration::from_secs(10);

/// A directory of a test's own, removed at its end.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir() -> (Scratch, ControlDir) {
    // Each test runs on a thread of its own. Short, as a socket's path has a limit.
    let thread = format!("{:?}", std::thread::current().id());
    let n: String = thread.chars().filter(char::is_ascii_digit).collect();
    let path = std::env::temp_dir().join(format!("osor-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let dir = ControlDir::at(&path).unwrap();
    (Scratch(path), dir)
}

/// A listener that takes every caller's line and hands it on.
fn listens(dir: &ControlDir) -> (Channel, mpsc::Receiver<Option<String>>) {
    let (send, lines) = mpsc::channel();
    let channel = listen_in(dir.clone(), move |_: &Caller| {
        let send = send.clone();
        Some(Box::new(move |line: Option<&str>| {
            let _ = send.send(line.map(str::to_owned));
        }) as Take)
    });
    (channel.unwrap(), lines)
}

#[test]
fn a_told_line_comes_whole_and_is_answered_by_the_end() {
    let (_temp, dir) = dir();
    let (_channel, lines) = listens(&dir);
    let line = "x".repeat(MAX_LINE - 1);
    let (oso, stream) = dir.connect(Socket::Ran, None).unwrap();
    tell_on(oso, stream, &line).unwrap();
    assert_eq!(lines.recv_timeout(WAIT).unwrap(), Some(line));
}

#[test]
fn a_line_too_long_cut_off_or_late_is_none() {
    let (_temp, dir) = dir();
    let (_channel, lines) = listens(&dir);
    let connect = || dir.connect(Socket::Ran, None).unwrap().1;
    let mut long = connect();
    let _ = long.write_all(&vec![b'x'; MAX_LINE + 2]);
    assert_eq!(lines.recv_timeout(WAIT).unwrap(), None, "too long");
    let mut cut = connect();
    cut.write_all(b"half").unwrap();
    drop(cut);
    assert_eq!(lines.recv_timeout(WAIT).unwrap(), None, "cut off");
    let started = Instant::now();
    let mut slow = connect();
    slow.write_all(b"half").unwrap();
    assert_eq!(lines.recv_timeout(WAIT).unwrap(), None, "late");
    assert!(started.elapsed() >= LINE_WITHIN);
}

#[test]
fn one_turned_away_is_closed_with_nothing_read() {
    let (_temp, dir) = dir();
    let (seen, callers) = mpsc::channel();
    let _channel = listen_in(dir.clone(), move |caller: &Caller| {
        let _ = seen.send((caller.peer.clone(), caller.parent_started));
        None
    })
    .unwrap();
    let (oso, stream) = dir.connect(Socket::Ran, None).unwrap();
    // The end comes as one, or as a pipe with no reader.
    let _ = tell_on(oso, stream, "line");
    let (peer, parent_started) = callers.recv_timeout(WAIT).unwrap();
    assert!(peer.runs_this_program);
    assert_eq!(peer.process.unwrap().pid(), std::process::id());
    assert!(parent_started.is_some());
}

#[test]
fn a_socket_of_another_process_is_told_nothing() {
    let (_temp, dir) = dir();
    let (_channel, lines) = listens(&dir);
    let (oso, stream) = dir.connect(Socket::Ran, None).unwrap();
    assert!(tell_on(oso + 1, stream, "line").is_err());
    assert_eq!(lines.recv_timeout(WAIT).unwrap(), None);
}

/// One worker may end as the next starts.
#[test]
fn it_listens_again_right_after_it_stopped() {
    let (_temp, dir) = dir();
    for _ in 0..5 {
        let (channel, lines) = listens(&dir);
        let (oso, stream) = dir.connect(Socket::Ran, None).unwrap();
        tell_on(oso, stream, "line").unwrap();
        assert_eq!(lines.recv_timeout(WAIT).unwrap().as_deref(), Some("line"));
        drop(channel);
    }
}
