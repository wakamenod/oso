//! What of a block is read (ADR 0182, "Reading"): which frame reads a view, what cannot be
//! read, and what was read against a model of its bytes.
//!
//! Must not depend on: the app or the clock; the tests give what the window shows.

use std::time::{Duration, Instant};

use serde_json::json;

use super::*;

/// A block of `lines` lines of 4 bytes, and what of it was read: nothing.
fn reading(lines: usize) -> Reading {
    let command = vec!["a"; lines].join("\n");
    let later = Instant::now() + Duration::from_secs(60);
    let block = Block::call("Bash", Some(&json!({"command": command})), later);
    // The last has no break.
    assert_eq!(block.body.text.len(), 4 * lines - 1);
    Reading::new(&block)
}

/// However a call's text ends, each of its lines is one to read, a blank last one too: none is left
/// out of the count, and nothing is allowed before the last was shown.
#[test]
fn every_line_is_read_however_the_text_ends() {
    let endings = ["ls", "ls\npwd", "ls\n", "ls\npwd\n\n\n", "", "\n", "  "];
    for command in endings {
        let later = Instant::now() + Duration::from_secs(60);
        let block = Block::call("Bash", Some(&json!({"command": command})), later);
        let text = block.body.text.clone();
        let mut reading = Reading::new(&block);
        let mut start = 0;
        let rows: Vec<Row> = (text.split_inclusive('\n').enumerate())
            .map(|(at, line)| {
                let row = start..start + line.len();
                start = row.end;
                Row {
                    start: row.start,
                    end: row.end,
                    at,
                    cells: line.len(),
                    under: None,
                }
            })
            .collect();
        // Oso says of one that it ends in white space.
        let lines = command.split('\n').count() + usize::from(command == "  ");
        let of = |rows: &[Row]| View {
            rows: rows.to_vec(),
            ..view(0..0)
        };
        assert_eq!(reading.lines(), (0, lines), "{command:?}: {text:?}");
        assert_eq!(rows.len(), lines, "{command:?}");
        reading.look(&of(&rows[..lines - 1]), true);
        assert_eq!(reading.lines(), (lines - 1, lines), "{command:?}");
        assert!(!reading.allows() && !reading.last_in_view(), "{command:?}");
        reading.look(&of(&rows[lines - 1..]), true);
        assert_eq!(reading.lines(), (lines, lines), "{command:?}");
        assert!(reading.allows(), "{command:?}");
    }
}

/// A request that does not say what would run is never allowed, nor asked about unread, by the first frame
/// that shows all of it or by any after it (ADR 0341, step 6.7).
#[test]
fn what_may_only_be_denied_is_not_allowed_once_drawn() {
    let block = Block::ungiven("shell", crate::sessions::driver::event::call::Kind::Run);
    let len = block.body.text.len();
    let mut reading = Reading::new(&block);
    let shown = View {
        rows: vec![Row {
            start: 0,
            end: len,
            at: 0,
            cells: 60,
            under: None,
        }],
        ..view(0..0)
    };
    for frame in 1..=3 {
        reading.look(&shown, true);
        assert!(reading.shown_read() && reading.last_in_view(), "{frame}");
        assert!(!reading.allows() && !reading.may_ask(), "{frame}");
        assert_eq!(reading.left(), Some(Left::Hidden), "{frame}");
    }
}

/// A view 80 cells wide of the lines `lines`.
fn view(lines: Range<usize>) -> View {
    View {
        window: None,
        columns: 80,
        wraps: true,
        across: false,
        attended: true,
        rows: (lines.enumerate())
            .map(|(at, line)| Row {
                start: 4 * line,
                end: 4 * line + 4,
                at,
                cells: 3,
                under: None,
            })
            .collect(),
    }
}

/// A view is read by the first frame that shows it, with no wait (the author, 2026-12-25), and by no
/// look before that.
#[test]
fn a_row_is_read_by_the_first_frame_that_shows_it() {
    let mut reading = reading(4);
    assert_eq!((reading.lines(), reading.unread()), ((0, 4), Some(0)));
    // Not presented, however often it is looked at.
    assert!(reading.look(&view(0..2), false));
    assert!(!reading.look(&view(0..2), false));
    assert_eq!(reading.lines(), (0, 4));
    assert!(!reading.may_ask() && !reading.unread_in_view());
    assert!(reading.look(&view(0..2), true));
    assert_eq!((reading.lines(), reading.unread()), ((2, 4), Some(8)));
    assert!(reading.may_ask());
    assert!(!reading.look(&view(0..2), true), "nothing new");
    // The rest, in another view.
    assert!(reading.look(&view(1..4), false));
    assert!(reading.unread_in_view() && reading.last_in_view());
    assert!(!reading.all_read());
    assert_eq!(reading.left(), Some(Left::Moment));
    assert!(reading.look(&view(1..4), true));
    assert_eq!((reading.lines(), reading.unread()), ((4, 4), None));
    assert!(reading.allows());
    // It stays read, its last row out of view.
    assert!(reading.look(&view(0..2), true));
    assert!(reading.all_read() && !reading.last_in_view());
    // Its end in view again allows once a frame of it was presented.
    reading.look(&view(1..4), false);
    assert!(reading.last_in_view() && !reading.allows());
    reading.look(&view(1..4), true);
    assert!(reading.allows());
}

#[test]
fn a_call_all_read_is_allowed_only_with_its_last_row_in_view() {
    let mut reading = reading(4);
    reading.look(&view(0..4), true);
    assert!(reading.allows());
    // Scrolled back, a frame of it presented.
    reading.look(&view(0..3), true);
    assert!(reading.all_read() && !reading.last_in_view());
    assert!(!reading.allows());
    reading.look(&view(1..4), false);
    assert!(!reading.allows(), "no frame of it yet");
    reading.look(&view(1..4), true);
    assert!(reading.allows());
}

/// A page no frame showed is not read, though the pages before and after it are: keys faster than the
/// frames pass over nothing.
#[test]
fn a_page_passed_before_a_frame_showed_it_is_not_read() {
    let mut reading = reading(6);
    reading.look(&view(0..2), true);
    reading.look(&view(2..4), false);
    reading.look(&view(4..6), true);
    assert_eq!((reading.lines(), reading.unread()), ((4, 6), Some(8)));
    assert!(reading.last_in_view() && !reading.allows());
}

#[test]
fn what_cannot_be_read_is_not() {
    for spoil in [
        (|view: &mut View| view.wraps = false) as fn(&mut View),
        |view| view.attended = false,
        // Laid out wider than the window, as a wrap not made yet is.
        |view| view.rows[1].cells = 81,
        |view| view.rows[1].end = 4,
        |view| {
            view.rows.remove(1);
        },
    ] {
        let mut reading = reading(2);
        let mut view = view(0..2);
        spoil(&mut view);
        reading.look(&view, true);
        reading.look(&view, true);
        assert!(!reading.all_read());
        assert!(view.attended || !reading.may_ask());
        // What is in view may be so where no one attends to it.
        assert!(!view.attended || !reading.unread_in_view());
        assert!(!view.attended || !reading.allows());
        assert!(reading.unread().is_some());
    }
    // Nothing of it in view is none of it seen.
    let mut reading = reading(2);
    reading.look(&view(0..0), true);
    assert!(!reading.may_ask());
}

#[test]
fn a_block_that_does_not_show_all_is_never_all_read() {
    let mut lines = reading(3);
    // The last line says that two are not shown.
    lines.hidden = Hidden::Lines(2);
    lines.look(&view(1..3), true);
    assert_eq!(lines.lines(), (1, 4));
    lines.look(&view(0..3), true);
    assert_eq!(lines.lines(), (2, 4));
    assert!(lines.shown_read() && !lines.all_read());
    let mut none = reading(1);
    none.hidden = Hidden::All;
    none.look(&view(0..1), true);
    assert!(none.shown_read() && !none.all_read());
    assert_eq!(none.lines(), (0, 0));
}

mod any {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// What was read is the bytes of the views that were presented, as a set of bytes has them, at any
        /// width: never less after, and in as few ranges as they make.
        #[test]
        fn what_was_read_is_what_was_presented(
            lines in 1usize..20,
            steps in prop::collection::vec((0usize..90, 1usize..12, 1usize..6, any::<bool>()), 0..40),
        ) {
            let mut reading = reading(lines);
            let len = reading.len();
            let mut model = vec![false; len];
            for (from, rows, bytes, presented) in steps {
                let from = from % len;
                let mut shown = view(0..0);
                for at in 0..rows {
                    let start = (from + at * bytes).min(len);
                    let end = (start + bytes).min(len);
                    if start < end {
                        shown.rows.push(Row { start, end, at, cells: 3, under: None });
                    }
                }
                let before = reading.clone();
                reading.look(&shown, presented);
                if presented {
                    for row in &shown.rows {
                        model[row.start..row.end].fill(true);
                    }
                }
                prop_assert!(before.read.iter().all(|bytes| reading.covers(bytes)));
                // Apart, in order, and the same bytes.
                let mut bytes = vec![false; len];
                for pair in reading.read.windows(2) {
                    prop_assert!(pair[0].end < pair[1].start);
                }
                for read in &reading.read {
                    prop_assert!(read.start < read.end);
                    bytes[read.clone()].fill(true);
                }
                prop_assert_eq!(&bytes, &model);
                prop_assert_eq!(reading.unread(), model.iter().position(|read| !read));
                prop_assert_eq!(reading.all_read(), model.iter().all(|read| *read));
                let whole = model.chunks(4).filter(|line| line.iter().all(|read| *read)).count();
                prop_assert_eq!(reading.lines(), (whole, lines));
            }
        }
    }
}
