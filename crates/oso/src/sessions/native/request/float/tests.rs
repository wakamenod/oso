//! The questions float's text (ADR 0310): the sketch at 80 columns, descriptions beside their
//! labels or under them and wrapped at 60, the `Send` row's words, own words on their `Other` row,
//! and Claude's text that would read as oso's on `◌`.
//!
//! Must not depend on: the app; the tests give the picks and the width.

use super::{Float, Row, Says, float};
use crate::sessions::driver::event::ask::{Choices, Of, Part, Shown};
use crate::sessions::native::render::Face;
use crate::sessions::native::request::fuzz_tests::face_at;
use crate::sessions::native::request::picks::{Picks, Spot};
use oso_core::minibuffer::cells_of;

fn asked(header: &str, question: &str, options: &[(&str, &str)], multi: bool) -> Choices {
    Choices {
        question: question.to_owned(),
        header: header.to_owned(),
        options: (options.iter())
            .map(|(label, description)| ((*label).to_owned(), (*description).to_owned()))
            .collect(),
        multi,
        others: Vec::new(),
    }
}

/// The sketch's call: platforms (several), then a toolchain (one).
fn ci() -> Picks {
    Picks::new(vec![
        asked(
            "Platforms",
            "Which platforms should CI run on?",
            &[
                ("Linux", "The cheapest runner; every push."),
                ("macOS", "Needed for the GUI tests."),
                ("Windows", "Slow to start; nightly only."),
            ],
            true,
        ),
        asked(
            "Toolchain",
            "Which Rust toolchain?",
            &[
                ("stable", "What oso builds with."),
                ("beta", "Catches breakage early."),
            ],
            false,
        ),
    ])
}

fn text(float: &Float) -> &str {
    &float.shown.text
}

#[test]
fn the_sketch_at_80_columns() {
    let mut picks = ci();
    picks.pick(1);
    picks.pick(2);
    picks.jump(1);
    picks.pick(2);
    let shown = float(&picks, Says::default(), 80);
    assert_eq!(
        text(&shown),
        concat!(
            " Platforms  Which platforms should CI run on?             (several may be taken)\n",
            "  ☑  1 Linux    The cheapest runner; every push.\n",
            "  ☑  2 macOS    Needed for the GUI tests.\n",
            "  ☐  3 Windows  Slow to start; nightly only.\n",
            "  ✎    Other…\n",
            "\n",
            " Toolchain  Which Rust toolchain?\n",
            "  ○  1 stable  What oso builds with.\n",
            "› ●  2 beta    Catches breakage early.\n",
            "  ✎    Other…\n",
            "  ↵ Send 2 answers",
        )
    );
    assert_eq!(shown.rows.len(), 11);
    assert_eq!(shown.rows[0], Row::Question(0));
    assert_eq!(shown.row_of(Spot::Send), Some(10));
    assert_eq!(shown.rows_of(0), 0..5);
    assert_eq!((shown.rows[5], shown.spot_at(5)), (Row::Blank, None));
    assert_eq!(shown.rows_of(1), 6..10);
    assert_eq!(shown.marked, 8..9);
}

/// A field a request gives beside what it asks, `value` a text.
fn other(of: Of, name: &str, value: &str) -> (Of, Part) {
    let value = Shown::Text(value.to_owned());
    (of, Part::Field(name.to_owned(), value))
}

/// Every other field is under what it is of, after oso's word in oso's face, and is among the rows that
/// are read before the answers are sent.
#[test]
fn other_fields_stand_under_what_they_are_of() {
    let options = [("Tabs", "Wide."), ("Blanks", "")];
    let mut question = asked("", "Which?", &options, false);
    question.others = vec![
        other(Of::Question, "why", "to choose"),
        other(Of::Option(0), "preview", "fn a() {\n\tb()\u{202e}\n}"),
        other(Of::Option(1), "a name", "also x"),
        other(Of::Request, "source", "made up"),
    ];
    let shown = float(&Picks::new(vec![question]), Says::default(), 60);
    assert_eq!(
        text(&shown),
        concat!(
            " Which?\n",
            "   also why to choose\n",
            "› ○  1 Tabs    Wide.\n",
            "       also preview\n",
            "         fn a() {\n",
            "         \\tb()\\u{202e}\n",
            "         }\n",
            "  ○  2 Blanks\n",
            "       also \"a name\" also x\n",
            "  ✎    Other…\n",
            " Its request also gives, beside the questions:\n",
            "   also source made up",
        )
    );
    assert_eq!(shown.rows_of(0), 0..12);
    assert_eq!(
        shown.spot_at(4),
        Some(Spot::Option {
            question: 0,
            option: 0
        })
    );
    assert_eq!(shown.spot_at(11), None);
    // Oso's word alone is in oso's face.
    let osos: Vec<bool> = (text(&shown).match_indices("also "))
        .map(|(at, _)| face_at(&shown.shown, at) == Some(Face::Prompt))
        .collect();
    assert_eq!(osos, [true, true, true, false, true, true]);
}

#[test]
fn no_row_is_wider_than_the_float() {
    let picks = ci();
    for width in [12, 30, 44, 60, 80] {
        let shown = float(&picks, Says::default(), width);
        for line in text(&shown).lines() {
            assert!(cells_of(line) <= width, "{width}: {line:?}");
        }
        assert_eq!(text(&shown).lines().count(), shown.rows.len(), "{width}");
    }
}

/// A label whose word breaks before a cluster that joins what stands before it: a skin tone and
/// joiners, which take other cells at a row's start.
#[test]
fn a_row_that_starts_with_a_joining_cluster_is_no_wider_than_the_float() {
    let label = " y  allow\u{200d}\u{200d}🏻\u{200d}abababababab";
    let picks = Picks::new(vec![asked("", "?", &[(label, "")], false)]);
    let shown = float(&picks, Says::default(), 24);
    for row in text(&shown).split('\n') {
        assert!(cells_of(row) <= 24, "{} wide: {row:?}", cells_of(row));
    }
}

#[test]
fn at_60_columns_long_descriptions_wrap_in_line_with_their_column() {
    let picks = Picks::new(vec![asked(
        "Scope",
        "Which crates should I test before I open the pull request for this change?",
        &[
            (
                "oso-core",
                "The editor's core: buffers, windows and commands, all of which the change touches.",
            ),
            ("oso-render", "Only if the frame's drawing changed."),
        ],
        true,
    )]);
    let shown = float(&picks, Says::default(), 60);
    assert_eq!(
        text(&shown),
        concat!(
            " Scope  Which crates should I test before I open the pull\n",
            " request for this change?             (several may be taken)\n",
            "› ☐  1 oso-core    The editor's core: buffers, windows and\n",
            "                   commands, all of which the change\n",
            "                   touches.\n",
            "  ☐  2 oso-render  Only if the frame's drawing changed.\n",
            "  ✎    Other…\n",
            "  ↵ Send · 0 of 1 answered",
        )
    );
    assert_eq!(
        shown.rows[3],
        Row::Spot(Spot::Option {
            question: 0,
            option: 0
        })
    );
    assert_eq!(
        shown.spot_at(3),
        Some(Spot::Option {
            question: 0,
            option: 0
        })
    );
    assert_eq!(shown.spot_at(1), None);
}

#[test]
fn long_labels_put_their_descriptions_under_them() {
    let picks = Picks::new(vec![asked(
        "",
        "How?",
        &[
            ("Rewrite the whole module from scratch", "Slow."),
            ("Patch", "Fast."),
        ],
        false,
    )]);
    let shown = float(&picks, Says::default(), 40);
    assert_eq!(
        text(&shown),
        concat!(
            " How?\n",
            "› ○  1 Rewrite the whole module from\n",
            "       scratch\n",
            "       Slow.\n",
            "  ○  2 Patch\n",
            "       Fast.\n",
            "  ✎    Other…",
        )
    );
}

#[test]
fn one_single_choice_question_has_no_send_row() {
    let picks = Picks::new(vec![asked("", "Which?", &[("A", ""), ("B", "")], false)]);
    let shown = float(&picks, Says::default(), 40);
    assert_eq!(text(&shown), " Which?\n› ○  1 A\n  ○  2 B\n  ✎    Other…");
    assert_eq!(shown.row_of(Spot::Send), None);
}

/// A question with no options is answered in the person's own words alone, and sent from a row of its
/// own, as no pick sends it (ADR 0310, as amended).
#[test]
fn a_question_with_no_options_has_a_row_to_write_in() {
    let mut picks = Picks::new(vec![asked("", "What name?", &[], false)]);
    let shown = float(&picks, Says::default(), 40);
    assert_eq!(
        text(&shown),
        " What name?\n› ✎    Write your answer…\n  ↵ Send · 0 of 1 answered"
    );
    picks.set_own(0, "tidy");
    let shown = float(&picks, Says::default(), 40);
    assert_eq!(text(&shown), " What name?\n› ✎    tidy\n  ↵ Send 1 answer");
}

/// The first nine options have the digit that picks them, and those after it none, in line with them.
#[test]
fn an_option_past_nine_has_no_number() {
    let labels: Vec<String> = (1..=11).map(|at| format!("option {at}")).collect();
    let options: Vec<(&str, &str)> = labels.iter().map(|label| (&**label, "")).collect();
    let picks = Picks::new(vec![asked("", "Which?", &options, false)]);
    let shown = float(&picks, Says::default(), 40);
    let rows: Vec<&str> = text(&shown).lines().skip(9).collect();
    assert_eq!(
        rows,
        [
            "  ○  9 option 9",
            "  ○    option 10",
            "  ○    option 11",
            "  ✎    Other…",
        ]
    );
}

/// The first row names the question the mark is in, of several, and keeps that where it is cut.
#[test]
fn the_title_says_which_question_the_mark_is_in() {
    use crate::sessions::native::request::Block;
    let block = |picks: &Picks| {
        let mut block = Block::questions(picks.asked()).unwrap();
        block.asked_by("opencode");
        block
    };
    let mut picks = ci();
    let two = block(&picks);
    let says = "⚠ opencode asks 2 questions";
    assert_eq!(two.titled(&picks, 80), format!("{says} · at question 1"));
    picks.jump(1);
    assert_eq!(two.titled(&picks, 80), format!("{says} · at question 2"));
    let cut = two.titled(&picks, 24);
    assert!(
        cut.ends_with(" · at question 2") && cells_of(&cut) <= 24,
        "{cut}"
    );
    picks.mark(Spot::Send);
    assert_eq!(two.titled(&picks, 80), says);
    let one = Picks::new(vec![asked("", "Which?", &[("A", "")], false)]);
    assert_eq!(block(&one).titled(&one, 80), "⚠ opencode asks");
}

#[test]
fn the_send_row_says_what_is_left() {
    let mut picks = ci();
    let last = |picks: &Picks, says| {
        let shown = float(picks, says, 80);
        text(&shown).lines().last().unwrap().to_owned()
    };
    assert_eq!(last(&picks, Says::default()), "  ↵ Send · 0 of 2 answered");
    picks.pick(3);
    assert_eq!(last(&picks, Says::default()), "  ↵ Send · 1 of 2 answered");
    picks.jump(1);
    picks.pick(1);
    assert_eq!(last(&picks, Says::default()), "  ↵ Send 2 answers");
    assert_eq!(
        last(&picks, Says { unread: true }),
        "  ↵ Send · scroll to read all"
    );
    let one = Picks::new(vec![asked("", "Which?", &[("A", "")], true)]);
    let mut one = one;
    one.pick(1);
    assert_eq!(last(&one, Says::default()), "  ↵ Send 1 answer");
}

#[test]
fn own_words_stand_on_their_other_row_and_the_mark_follows_the_spot() {
    let mut picks = ci();
    picks.pick(1);
    picks.set_own(0, "Linux and\nFreeBSD");
    picks.move_spot(3);
    assert_eq!(picks.spot(), Spot::Other(0));
    let shown = float(&picks, Says::default(), 80);
    let lines: Vec<&str> = text(&shown).lines().collect();
    // Several may be taken, so the words stand beside the pick.
    assert_eq!(lines[1], "  ☑  1 Linux    The cheapest runner; every push.");
    assert_eq!(lines[4], "› ✎    Linux and");
    assert_eq!(lines[5], "       FreeBSD");
    assert_eq!(shown.rows[5], Row::Spot(Spot::Other(0)));
    assert_eq!(text(&shown).matches('›').count(), 1);
}

#[test]
fn claudes_text_that_would_read_as_osos_is_on_the_base() {
    let picks = Picks::new(vec![asked(
        "☑ 1",
        "› ↵ Send\n✎ Other",
        &[
            ("● 2 yes", "☐ no\n[x] marked"),
            ("\u{301}tail\tx\u{202e}", ""),
        ],
        true,
    )]);
    let shown = float(&picks, Says::default(), 80);
    let lines: Vec<&str> = text(&shown).lines().collect();
    assert_eq!(lines[0], " ◌☑ 1  ◌› ↵ Send");
    assert_eq!(
        lines[1],
        " ◌✎ Other                                                 (several may be taken)"
    );
    assert!(lines[2].starts_with("› ☐  1 ◌● 2 yes"), "{}", lines[2]);
    assert!(lines[3].ends_with("◌[x] marked"), "{}", lines[3]);
    assert_eq!(lines[4], "  ☐  2 ◌\u{301}tail\\tx\\u{202e}");
    // Only oso's marks stand in the first columns.
    for line in &lines {
        let lead: String = line.chars().take(2).collect();
        assert!(
            matches!(&lead[..], "› " | "  " | " ◌" | " P" | " T"),
            "{line:?}"
        );
    }
}

/// The float names each option's box and the arrow of the mark's row, and nothing of Claude's text
/// that looks like one, for a view to draw them as images (ADR 0310, as amended; ADR 0353).
#[test]
fn the_float_names_each_options_box_and_no_lookalike_in_claudes_text() {
    let picks = Picks::new(vec![
        asked("", "Which?", &[("● 2 yes", "› no"), ("b", "")], true),
        asked("", "One?", &[("x", ""), ("○ y", "")], false),
    ]);
    let shown = float(&picks, Says::default(), 80);
    let text = text(&shown);
    let named: Vec<char> = (shown.boxes.iter())
        .map(|&at| text[at..].chars().next().unwrap())
        .collect();
    assert_eq!(named, ['›', '☐', '☐', '○', '○']);
    assert!(shown.boxes.is_sorted(), "a view looks them up in order");
    for &at in &shown.boxes {
        let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
        assert_eq!(
            cells_of(&text[line..at]),
            if text[at..].starts_with('›') { 0 } else { 2 },
            "the arrow stands in the first column, a box in the third"
        );
    }
    let lookalikes = text.matches(['›', '●', '☐', '○']).count();
    assert!(lookalikes > named.len(), "Claude's text has lookalikes too");
}

/// On every row the mark goes to, the arrow and the blank it is drawn into are in one face, the
/// accent's, and what is after them is in oso's: no column moves with it.
#[test]
fn the_arrow_and_the_blank_after_it_are_in_the_accent_on_every_row_it_goes_to() {
    let mut picks = ci();
    let plain = |shown: &Float| text(shown).replacen('›', " ", 1);
    let first = plain(&float(&picks, Says::default(), 80));
    loop {
        let shown = float(&picks, Says::default(), 80);
        let at = shown
            .boxes
            .iter()
            .find(|&&at| text(&shown)[at..].starts_with('›'));
        let at = *at.expect("one arrow");
        let accent: String = (shown.shown.faces.iter())
            .filter(|(_, face)| *face == Face::RequestKey)
            .map(|(range, _)| &text(&shown)[range.clone()])
            .collect();
        assert_eq!(accent, "› ", "{:?}", picks.spot());
        let next = at + "› ".len();
        let after = (shown.shown.faces.iter()).find(|(range, _)| range.contains(&next));
        assert_eq!(after.map(|(_, face)| *face), Some(Face::Prompt));
        assert_eq!(plain(&shown), first);
        if !picks.move_spot(1) {
            break;
        }
    }
}

#[test]
fn faces_keep_osos_marks_apart_from_claudes_text() {
    let picks = ci();
    let shown = float(&picks, Says::default(), 80);
    let face_of = |needle: &str| {
        let at = text(&shown).find(needle).unwrap();
        (shown.shown.faces.iter())
            .find(|(range, _)| range.contains(&at))
            .map(|(_, face)| *face)
    };
    assert_eq!(face_of("Platforms"), Some(Face::Dim));
    assert_eq!(face_of("Which platforms"), None);
    assert_eq!(face_of("☐  1"), Some(Face::Prompt));
    assert_eq!(face_of("Linux"), None);
    assert_eq!(face_of("The cheapest"), Some(Face::Dim));
    assert_eq!(face_of("(several"), Some(Face::Prompt));
    assert_eq!(face_of("Other…"), Some(Face::Dim));
    assert_eq!(face_of("↵ Send"), Some(Face::Prompt));
}

#[test]
fn a_float_narrower_than_its_marks_still_shows_every_spot() {
    let picks = ci();
    let shown = float(&picks, Says::default(), 4);
    for spot in picks.spots() {
        assert!(shown.row_of(spot).is_some(), "{spot:?}");
    }
    assert_eq!(text(&shown).lines().count(), shown.rows.len());
}

/// The prompt for a question's own words names it by its header, else its text's first line,
/// escaped and cut: Claude's text never breaks or turns oso's line.
#[test]
fn a_question_is_named_by_its_header_escaped_and_cut() {
    use crate::sessions::native::request::questions::tests::asked;
    let mut one = asked("\n  Which platforms?\nAnd more", &["a"], false);
    assert_eq!(super::named(&one), "Which platforms?");
    one.header = "Plat\u{202e}forms\t".to_owned();
    assert_eq!(super::named(&one), "Plat\\u{202e}forms");
    one.header = "x".repeat(80);
    assert!(oso_core::minibuffer::cells_of(&super::named(&one)) <= 32);
}
