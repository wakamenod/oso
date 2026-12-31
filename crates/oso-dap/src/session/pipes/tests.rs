//! What is kept of an error stream, and that a reader waits for the session.
//!
//! Must not depend on: processes; the streams are made up.

use std::time::Instant;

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
    assert_eq!(errors.0.kept.lock().unwrap().bytes.len(), ERRORS_BYTES_MAX);
    assert_eq!(errors.lines().len(), 1);
}

#[test]
fn the_last_lines_wait_for_a_stream_that_is_read_late() {
    let errors = Errors::default();
    let late = errors.clone();
    let reader = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        late.add(b"why it ended");
        late.end();
    });
    assert_eq!(errors.last_lines(), ["why it ended"]);
    reader.join().unwrap();
}

#[test]
fn a_stream_that_ended_before_is_not_waited_for() {
    let errors = Errors::default();
    errors.add(b"why it ended");
    errors.end();
    let start = Instant::now();
    assert_eq!(errors.last_lines(), ["why it ended"]);
    assert!(start.elapsed() < ERRORS_WAIT);
}

#[test]
fn a_stream_that_stays_open_holds_the_end_up_for_a_bounded_time() {
    let errors = Errors::default();
    errors.add(b"so far");
    assert_eq!(errors.last_lines(), ["so far"]);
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

#[test]
fn a_character_cut_by_the_end_of_a_piece_goes_with_the_next() {
    let bytes = "aé日🙂z".as_bytes();
    for cut in 0..=bytes.len() {
        let mut text = Text::default();
        let (first, second) = (text.take(&bytes[..cut]), text.take(&bytes[cut..]));
        assert!(
            !(first.clone() + &second).contains('\u{fffd}'),
            "{cut}: {first} {second}"
        );
        assert_eq!(first + &second + &text.rest(), "aé日🙂z", "{cut}");
    }
}

#[test]
fn what_is_no_text_is_shown_as_such_and_holds_nothing_up() {
    let mut text = Text::default();
    assert_eq!(text.take(b"a\xffb"), "a\u{fffd}b");
    assert_eq!(text.take(b"\xff"), "\u{fffd}");
    // The start of a character, whose rest never comes.
    assert_eq!(text.take(b"\xe6\x97"), "");
    assert_eq!(text.take(b"x"), "\u{fffd}x");
    assert_eq!(text.take(b"\xe6"), "");
    assert_eq!(text.rest(), "\u{fffd}");
    assert_eq!(text.rest(), "");
}
