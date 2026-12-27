//! A question taller than its float shows from its first row (ADR 0310): as the float opens, as a key goes to
//! it, in a window of another size, and shown again after it was hidden.
//!
//! Must not depend on: the app; the tests drive the float as `Held` does.

use oso_core::frame::FrameSize;

use super::{Floated, Held, first, in_view};
use crate::sessions::driver::event::ask::Choices;
use crate::sessions::native::request::float::{Says, float};
use crate::sessions::native::request::picks::Picks;

/// Questions of these texts, each of one choice of two.
fn asking(texts: &[&str]) -> Picks {
    let asked = |text: &&str| Choices {
        question: (*text).to_owned(),
        header: "Plan".to_owned(),
        options: vec![("Yes".into(), String::new()), ("No".into(), String::new())],
        multi: false,
        others: Vec::new(),
    };
    Picks::new(texts.iter().map(asked).collect())
}

/// The text of a question of some 2000 bytes, as a call may well ask it.
fn long() -> String {
    "A migration that rewrites every row of the table. ".repeat(40)
}

/// The float opens on the first row of a question taller than it, and not on its options: what a
/// scroll down brings then is all of it.
#[test]
fn a_question_taller_than_the_float_opens_on_its_first_row() {
    let long = long();
    for rows in 8..40 {
        let mut held = Held::open(asking(&[&long]), rows);
        assert_eq!(in_view(&held.editor).0, 0, "{rows}");
        assert_eq!(held.picks.spot(), held.picks.spots()[0]);
        while !held.floated.read(0) {
            let before = in_view(&held.editor).0;
            held.editor
                .scroll_buffer_float(in_view(&held.editor).1.cast_signed());
            held.sync();
            let count = held.picks.asked().len();
            held.floated
                .look(in_view(&held.editor), count, |_, _| false);
            assert!(
                in_view(&held.editor).0 > before || held.floated.read(0),
                "{rows}"
            );
        }
    }
}

/// `M-n` and `M-p` to a question taller than the float show it from its first row.
#[test]
fn a_jump_to_a_question_taller_than_the_float_shows_its_first_row() {
    let long = long();
    for rows in 8..40 {
        let mut held = Held::open(asking(&["Short?", &long, &long]), rows);
        for (by, to) in [(1, 1), (1, 2), (-1, 1), (-1, 0)] {
            assert!(held.picks.jump(by));
            held.write(true);
            held.floated.show_first_row(&mut held.editor, &held.picks);
            let ((top, seen), first) = (in_view(&held.editor), first(&held, to));
            assert!((top..top + seen).contains(&first), "{to} in {rows}");
            assert!(top == first || held.mark_in_view(), "{to} in {rows}");
        }
    }
}

/// A window made narrower, wider, lower or higher leaves a question at its first row.
#[test]
fn another_size_leaves_a_question_at_its_first_row() {
    let long = long();
    for (rows, columns) in [(20, 60), (20, 40), (12, 100), (30, 100), (14, 50)] {
        let mut held = Held::open(asking(&[&long, "Short?"]), 20);
        held.resize(rows, columns);
        assert_eq!(in_view(&held.editor).0, 0, "{rows} by {columns}");
    }
}

/// Hidden and shown again by `C-c C-j`, a question not read yet is at its first row, wherever the float
/// was scrolled to. One that was read, or whose mark went on, has the mark's row in view, as before.
#[test]
fn a_float_shown_again_starts_at_a_question_not_read_yet() {
    let long = long();
    let again = |held: &mut Held| {
        held.editor.close_buffer_float();
        held.show();
        in_view(&held.editor).0
    };
    for by in [0, 3, 10] {
        let mut held = Held::open(asking(&[&long, "Short?"]), 20);
        held.editor.scroll_buffer_float(by);
        held.sync();
        assert!(!held.floated.read(0));
        assert_eq!(again(&mut held), 0, "{by}");

        assert!(held.picks.move_spot(1));
        held.write(true);
        assert!(again(&mut held) > 0 && held.mark_in_view(), "{by}");
    }
    let mut held = Held::open(asking(&[&long, "Short?"]), 20);
    held.editor.scroll_buffer_float(10);
    held.sync();
    held.editor.scroll_buffer_float(10);
    held.sync();
    assert!(held.floated.read(0));
    held.picks.go_to(0);
    held.write(true);
    assert!(again(&mut held) > 0 && held.mark_in_view());
}

/// Paged down with nothing else pressed, every question of the float is read, also one that a page ends
/// in: point goes on with the view and the mark with it, and what was seen before stays seen.
#[test]
fn paging_down_reads_a_question_that_a_page_ends_in() {
    for rows in 6..30 {
        let texts = ["Which one?", "Which two?", "Which three?", "Which four?"];
        let mut held = Held::open(asking(&texts), rows);
        let count = held.picks.asked().len();
        // As each frame does, and the one after it, which a question that came to be read asks for.
        let look = |held: &mut Held| {
            while (held.floated).look(in_view(&held.editor), count, |_, _| false) {
                held.floated.write_again();
                held.write(false);
            }
        };
        look(&mut held);
        for _ in 0..held.rows() {
            let page = in_view(&held.editor).1.cast_signed();
            held.editor.scroll_buffer_float(page);
            held.sync();
            look(&mut held);
        }
        assert_eq!(held.floated.unread(count), None, "in {rows}");
    }
}

/// What was seen stays when only the mark moved, and goes as soon as a row says another thing: a pick,
/// own words, or another question's text in as many rows. Nobody has to say so first.
#[test]
fn a_float_that_says_another_thing_forgets_what_was_seen() {
    let says = Says { unread: true };
    let picks = asking(&["Which one?", "Which two?"]);
    let keeps = |now: &Picks| {
        let mut floated = Floated::default();
        floated.wrote(says, 60, float(&picks, says, 60));
        floated.look((0, 2), 2, |_, _| false);
        let seen = floated.seen.clone();
        assert!(seen.contains(&true) && seen.contains(&false));
        let written = float(now, says, 60);
        assert_eq!(written.rows.len(), seen.len(), "as many rows");
        floated.wrote(says, 60, written);
        assert!(floated.seen == seen || !floated.seen.contains(&true));
        floated.seen == seen
    };
    let mut moved = picks.clone();
    while moved.move_spot(1) {
        assert!(keeps(&moved), "{:?}", moved.spot());
    }
    let (mut picked, mut own) = (picks.clone(), picks.clone());
    picked.take();
    own.set_own(1, "Mine");
    assert!(!keeps(&picked), "a pick");
    assert!(!keeps(&own), "own words");
    assert!(!keeps(&asking(&["Which one?", "Which 2?"])), "other text");
}

/// What a key that moves the mark costs in the largest floats: the text made and written whole, and the
/// view after it. Run by hand, in release.
#[test]
#[ignore = "a timing to read, run by hand in release"]
#[expect(clippy::disallowed_macros, reason = "the timing is printed to be read")]
fn what_a_key_costs() {
    use crate::sessions::native::request::measure_tests::times;
    let call = |questions: usize, options: usize, label: &str, says: &str| -> Picks {
        let one = |at: usize| Choices {
            question: format!("Question {at}?"),
            header: format!("Part {at}"),
            options: (0..options)
                .map(|at| (format!("{label} {at}"), says.to_owned()))
                .collect(),
            multi: true,
            others: Vec::new(),
        };
        Picks::new((0..questions).map(one).collect())
    };
    let long = |text: &str| asking(&[&text.repeat((64 << 10) / text.len())]);
    let calls = [
        ("1 of 14", call(1, 14, "Label", "")),
        (
            "4 of 9",
            call(4, 9, "Label", "What it does, in a sentence."),
        ),
        (
            "6 of 12",
            call(6, 12, "Label", "What it does, in a sentence."),
        ),
        (
            "32 of 9",
            call(32, 9, "Label", "What it does, in a sentence."),
        ),
        ("32 of 30, 1984 lines", call(32, 30, "Label", "It does it.")),
        ("20 of 99, 2000 lines", call(20, 99, "Label", "")),
        ("2000 lines of text", asking(&[&"a line\n".repeat(1990)])),
        ("64 KiB in words", long("some words ")),
        ("64 KiB of one word", long("x")),
        ("64 KiB of DEL", long("\u{7f}")),
        ("64 KiB of marks", long("\u{301}")),
        ("64 KiB of joined emoji", long("👩‍👩‍👧‍👦")),
    ];
    for (what, asked) in calls {
        for columns in [46, 100] {
            let mut held = Held::open(asked.clone(), 60);
            held.editor.set_frame_size(FrameSize { rows: 60, columns });
            held.show();
            let mut by = 1;
            let took = times(|| {
                if !held.picks.move_spot(by) {
                    by = -by;
                    held.picks.move_spot(by);
                }
                held.write(true);
            });
            let text = float(&held.picks, Says::default(), columns.min(82) - 4);
            let made = times(|| drop(float(&held.picks, Says::default(), columns.min(82) - 4)));
            eprintln!(
                "{what}, {columns} columns: {} rows, {} KiB: a key {took}; its text {made}",
                text.rows.len(),
                text.shown.text.len() >> 10,
            );
        }
    }
}
