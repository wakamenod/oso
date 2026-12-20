//! Tests of the pictures decoded ahead beside the one the viewer shows (ADR 0325).
//!
//! Must not depend on: the view helper; the answers are given by hand.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_view::client::{Answer, Ask};
use oso_view::message::{Format, Refusal};

use super::{Beside, Pixels, box_of};

const AREA: (u32, u32) = (400, 300);

fn info(width: u32, height: u32) -> Answer {
    Answer::Info {
        format: Format::Png,
        width,
        height,
        frames: 1,
        orientation: 1,
    }
}

fn pixels(width: u32, height: u32) -> Answer {
    Answer::Pixels {
        width,
        height,
        frame: 0,
        delay_ms: 0,
        rgba: Arc::from(vec![0; 4]),
    }
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

/// Answers the one request out, and says whose it was and whether it was its header's.
fn step(beside: &mut Beside, answer: Answer) -> Option<(PathBuf, bool)> {
    let (slot, path, ask) = beside.next_ask(AREA, 2.0)?;
    assert!(beside.owns(slot));
    assert!(beside.next_ask(AREA, 2.0).is_none(), "one at a time");
    beside.answered(slot, answer);
    Some((path, ask == Ask::Probe))
}

#[test]
fn the_next_and_the_previous_are_read_and_decoded_and_no_more() {
    let (mut beside, mut slot) = (Beside::default(), 5);
    beside.want(paths(&["2", "3", "1"]), &mut slot);
    assert_eq!(slot, 8);
    let read = [
        step(&mut beside, info(800, 600)),
        step(&mut beside, pixels(400, 300)),
        step(&mut beside, info(100, 50)),
        step(&mut beside, pixels(100, 50)),
    ];
    let read: Vec<_> = read.into_iter().flatten().collect();
    let of = |name: &str, header| (PathBuf::from(name), header);
    assert_eq!(
        read,
        [of("3", true), of("3", false), of("1", true), of("1", false)]
    );
    assert!(
        beside.next_ask(AREA, 2.0).is_none(),
        "the one shown asks for its own"
    );
    // Each is there for the box its view asks for, and for no other.
    let info = beside.info(Path::new("3")).unwrap();
    let asked = box_of(info, AREA, 2.0).unwrap();
    assert_eq!(asked, (400, 300));
    assert!(beside.pixels(Path::new("3"), asked).is_some());
    assert!(beside.pixels(Path::new("3"), (200, 150)).is_none());
}

#[test]
fn turning_keeps_what_was_read_and_reads_only_the_new_one() {
    let (mut beside, mut slot) = (Beside::default(), 0);
    beside.want(paths(&["1", "2"]), &mut slot);
    step(&mut beside, info(800, 600));
    step(&mut beside, pixels(400, 300));
    // The view of the one shown gives what it read itself.
    let two = beside.info(Path::new("2")).unwrap();
    let shown = Pixels {
        width: 400,
        height: 300,
        rgba: Arc::from(vec![1; 4]),
        delay_ms: 0,
    };
    beside.keep(Path::new("1"), two, (400, 300), shown.clone());
    beside.want(paths(&["2", "3", "1"]), &mut slot);
    assert_eq!(slot, 3);
    assert_eq!(beside.pixels(Path::new("1"), (400, 300)), Some(shown));
    assert!(beside.pixels(Path::new("2"), (400, 300)).is_some());
    assert_eq!(step(&mut beside, info(10, 10)).unwrap().0, Path::new("3"));
    // One no longer beside it is let go of.
    beside.want(paths(&["3", "2"]), &mut slot);
    assert!(beside.info(Path::new("1")).is_none());
}

#[test]
fn one_that_cannot_be_read_is_asked_for_once_and_a_new_size_asks_again() {
    let (mut beside, mut slot) = (Beside::default(), 0);
    beside.want(paths(&["1", "2", "3"]), &mut slot);
    step(&mut beside, Answer::Refused(Refusal::Unknown));
    let (gone, path, _) = beside.next_ask(AREA, 2.0).unwrap();
    assert_eq!(path, Path::new("3"));
    beside.stop(gone);
    assert!(beside.next_ask(AREA, 2.0).is_none());

    beside.want(paths(&["1", "4"]), &mut slot);
    step(&mut beside, info(800, 600));
    step(&mut beside, pixels(400, 300));
    let (_, _, ask) = beside.next_ask((200, 150), 2.0).unwrap();
    let smaller = Ask::Decode {
        max_width: 200,
        max_height: 150,
        frame: 0,
    };
    assert_eq!(ask, smaller);
}
