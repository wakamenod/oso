//! The reader and its cut over a socket pair: timeouts reach no caller, a cut ends a read
//! already waiting, and the other end's close ends it uncut.
//!
//! Must not depend on: a running oso; the test plays the other end itself.

use std::io::{ErrorKind, Read, Write};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::control::ControlStream;

/// Long enough for a test thread's turn under load; a read that waits on would pass it.
const PATIENCE: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_millis(20);

/// Timeouts before a write, between two and after the last reach no caller: what was written
/// reads whole, then the end.
#[test]
fn timeouts_reach_no_reader() {
    let (ours, mut theirs) = ControlStream::pair().unwrap();
    let (mut reading, _cut) = ours.rereading(EVERY).unwrap();
    drop(ours);
    let writer = thread::spawn(move || {
        thread::sleep(EVERY * 3);
        theirs.write_all(b"ab").unwrap();
        thread::sleep(EVERY * 3);
        theirs.write_all(b"c\n").unwrap();
    });
    let mut read = Vec::new();
    reading.read_to_end(&mut read).unwrap();
    assert_eq!(read, b"abc\n");
    writer.join().unwrap();
}

/// A cut ends a read already waiting, and every later one, with no help from the other end,
/// which reads the end of this one's writing.
#[test]
fn a_cut_ends_a_waiting_read_and_the_other_end_reads_the_end() {
    let (ours, mut theirs) = ControlStream::pair().unwrap();
    theirs.set_read_timeout(Some(PATIENCE)).unwrap();
    let (mut reading, cut) = ours.rereading(EVERY).unwrap();
    let (done, ended) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut buf = [0; 8];
        let first = reading.read(&mut buf).map_err(|e| e.kind());
        let later = reading.read(&mut buf).map_err(|e| e.kind());
        let _ = done.send((first, later));
    });
    thread::sleep(EVERY * 3);
    cut.cut();
    let (first, later) = ended.recv_timeout(PATIENCE).expect("the cut ended no read");
    assert_eq!(first, Err(ErrorKind::ConnectionAborted));
    assert_eq!(later, Err(ErrorKind::ConnectionAborted));
    assert_eq!(theirs.read(&mut [0; 8]).unwrap(), 0);
    reader.join().unwrap();
}

/// The other end's close ends the read at once, uncut.
#[test]
fn the_other_end_closing_ends_the_read() {
    let (ours, theirs) = ControlStream::pair().unwrap();
    let (mut reading, _cut) = ours.rereading(PATIENCE).unwrap();
    let (done, ended) = mpsc::channel();
    let reader = thread::spawn(move || {
        let _ = done.send(reading.read(&mut [0; 8]).map_err(|e| e.kind()));
    });
    thread::sleep(EVERY * 3);
    drop(theirs);
    let read = ended
        .recv_timeout(PATIENCE)
        .expect("the close ended no read");
    assert_eq!(read, Ok(0));
    reader.join().unwrap();
}
