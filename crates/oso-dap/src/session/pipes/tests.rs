//! What is kept of an error stream, and that a reader waits for the session.
//!
//! Must not depend on: processes; the streams are made up.

use std::time::Duration;

use super::*;

#[test]
fn the_last_lines_of_the_error_stream_are_kept() {
    let errors = Errors::default();
    assert_eq!(errors.lines(), [""; 0]);
    for line in 0..100 {
        errors.add(format!("line {line}\n\n").as_bytes());
    }
    errors.add(b"\x1b[31mlast\xff");
    let lines = errors.lines();
    assert_eq!(lines.len(), ERROR_LINES_MAX);
    assert_eq!(lines[0], "line 81");
    assert_eq!(lines[ERROR_LINES_MAX - 1], "\\u{1b}[31mlast\u{fffd}");
    errors.add(&vec![b'x'; ERRORS_BYTES_MAX + 5]);
    assert_eq!(errors.0.lock().unwrap().len(), ERRORS_BYTES_MAX);
    assert_eq!(errors.lines().len(), 1);
}

#[test]
fn the_reader_hands_over_no_more_than_it_may() {
    let messages: Vec<u8> = (0..READS_MAX + 3)
        .flat_map(|_| framing::encode(b"{}"))
        .collect();
    let (handed, reads) = mpsc::sync_channel(READS_MAX);
    let (events, received) = mpsc::channel();
    let reader = thread::spawn(move || read(&messages[..], &handed, &events));
    let next = |wait| received.recv_timeout(Duration::from_millis(wait));
    for _ in 0..READS_MAX {
        assert!(matches!(next(5000), Ok(Event::Frame(_))));
    }
    assert!(next(50).is_err(), "it waits");
    for _ in 0..3 {
        reads.recv().unwrap();
        assert!(matches!(next(5000), Ok(Event::Frame(_))));
    }
    assert!(matches!(next(5000), Ok(Event::ReadEnd(None))));
    reader.join().unwrap();
}
