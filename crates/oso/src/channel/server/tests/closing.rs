//! A connection oso closes: the client reads the end at once, and oso's every handle to it
//! closes, its reading thread's too, while the client still holds its end and writes
//! (ADR 0312, "A reader on its own end").
//!
//! Must not depend on: `app` or a window.

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use super::super::REFUSED_BY_THE_PERSON;
use super::Running;

#[test]
fn a_closed_connection_ends_on_osos_side_while_its_client_writes() {
    let running = Running::new();
    let mut client = running.connect();
    client.send("version", None);
    running.answer(false);
    assert_eq!(client.reply(), Err(REFUSED_BY_THE_PERSON.to_owned()));
    let mut rest = String::new();
    assert_eq!(client.reader.read_line(&mut rest).unwrap(), 0, "{rest}");
    // Bytes of a line never ended, so the reading thread hands on nothing: only its cut ends
    // it. Once it has, nothing holds oso's end, and a write fails.
    let started = Instant::now();
    let failed = loop {
        if client.stream.write_all(b"x").is_err() {
            break true;
        }
        if started.elapsed() > Duration::from_secs(5) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(failed, "oso's end stayed open");
}
