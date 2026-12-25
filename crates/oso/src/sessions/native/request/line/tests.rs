//! The line's text (ADR 0182): its keys and what it says at the right, at every width, and which
//! keys are lit.
//!
//! Must not depend on: the app; the tests give a block and what of it was read.

mod ungiven;

use std::time::Instant;

use serde_json::json;

use super::*;
use crate::sessions::native::request::questions::tests::asked;
use crate::sessions::native::request::reading::{READ_AFTER, Row, View};

const HERE: Says = Says {
    point: Point::Line,
    answers: true,
    titled: false,
    refused: None,
};

const COMPOSER: Says = Says {
    point: Point::Composer,
    answers: true,
    titled: false,
    refused: None,
};

const POINTS: [Point; 3] = [Point::Line, Point::Composer, Point::Elsewhere];

/// A block of `tool` whose body has `lines` lines, and what of it was read: its first `read` lines,
/// while its first `shown` are in view.
fn set_up(tool: &str, lines: usize, read: usize, shown: usize) -> (Block, Reading) {
    let input = json!({"command": vec!["a"; lines].join("\n")});
    let later = Instant::now() + READ_AFTER * 100;
    let block = Block::call(tool, Some(&input), later);
    let mut reading = Reading::new(&block);
    let text = &block.body().text;
    let mut ends: Vec<usize> = (text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    if !text.ends_with('\n') {
        ends.push(text.len());
    }
    let view = |lines: usize| View {
        window: None,
        columns: 80,
        wraps: true,
        across: false,
        attended: true,
        rows: (0..lines.min(ends.len()))
            .map(|at| Row {
                start: at.checked_sub(1).map_or(0, |before| ends[before]),
                end: ends[at],
                at,
                cells: 3,
                under: None,
            })
            .collect(),
    };
    let now = Instant::now();
    if read > 0 {
        reading.look(&view(read), true, now);
        reading.look(&view(read), true, now + READ_AFTER);
    }
    reading.look(&view(shown), true, now + READ_AFTER);
    (block, reading)
}

fn text(set_up: &(Block, Reading), says: Says, width: usize) -> String {
    line(&set_up.0, &set_up.1, says, width).shown.text
}

/// The keys that are lit, the one on the chip in brackets: the only words in the title's face that
/// are a key's.
fn lit(line: &Line) -> String {
    let its = [
        Key::Allow,
        Key::Unread,
        Key::ReadOn,
        Key::Deny,
        Key::Why,
        Key::Go,
        Key::AllowChord,
        Key::DenyChord,
        Key::WhyChord,
    ];
    let keys = its.map(|key| key.words().0);
    let faces = line.shown.faces.iter();
    let said = faces.filter_map(|(range, face)| {
        let text = &line.shown.text[range.clone()];
        match face {
            Face::CardKey => Some(format!("[{}]", text.trim())),
            Face::RequestKey if keys.contains(&text) => Some(text.to_owned()),
            _ => None,
        }
    });
    said.collect::<Vec<_>>().join(" ")
}

#[test]
fn a_line_says_what_asks_the_keys_and_what_was_read() {
    let elsewhere = Says {
        point: Point::Elsewhere,
        ..HERE
    };
    let all = set_up("Bash", 3, 3, 3);
    assert_eq!(
        text(&all, HERE, 80),
        "  ⚠ Bash asks to run   y  allow  n deny  N deny, saying why            all read"
    );
    assert_eq!(
        text(&all, elsewhere, 80),
        "  ⚠ Bash asks to run   C-c C-j  then  y allow  n deny  N why           all read"
    );
    assert_eq!(
        text(&all, HERE, 60),
        concat!(
            "  ⚠ Bash asks to run                               all read\n",
            "   y  allow  n deny  N why"
        )
    );
    assert_eq!(
        text(&all, elsewhere, 28),
        concat!(
            "  ⚠ Bash           all read\n",
            "   C-c C-j  then\n",
            "  y allow  n deny  N why"
        )
    );
    let some = set_up("Edit", 201, 34, 34);
    assert_eq!(
        text(&some, HERE, 40),
        concat!(
            "  ⚠ Edit            34 of 202 rows read\n",
            "   SPC  read on\n",
            "  n deny  N why  C-u y unread"
        )
    );
    // What was read before the tool: in fewer words, then the tool's name cut to what is left.
    let first = |set_up: &(Block, Reading), width| {
        let text = text(set_up, HERE, width);
        text.lines().next().unwrap().to_owned()
    };
    assert_eq!(first(&some, 33), "  ⚠ Edit     34 of 202 rows read");
    assert_eq!(first(&some, 28), "  ⚠ Edit        34/202 read");
    assert_eq!(
        first(&some, 20),
        "  ⚠ E…  34/202 read",
        "its room is 202/202's"
    );
    let long = set_up("mcp__notes__search_pages", 201, 0, 34);
    assert_eq!(first(&long, 40), "  ⚠ mcp__notes__search_pa…   0/203 read");
    assert_eq!(text(&all, HERE, 19), "Bash asks to run");
}

#[test]
fn what_a_line_shows_is_what_a_key_does_now() {
    let shown = |set_up: &(Block, Reading), says| {
        let line = line(&set_up.0, &set_up.1, says, 120);
        let keys = line.keys;
        (keys, lit(&line), line.shown.text.clone())
    };
    let all = set_up("Bash", 3, 3, 3);
    assert_eq!(shown(&all, HERE).0, Keys::Allow);
    assert_eq!(shown(&all, HERE).1, "[y] n N");
    // While an answer would be refused, none is lit.
    let waits = Says {
        answers: false,
        ..HERE
    };
    assert_eq!(shown(&all, waits).1, "");
    assert!(shown(&all, waits).2.contains("   y  allow  n deny"));
    // All of it in view, and not read yet: `y` would not allow.
    let soon = set_up("Bash", 3, 0, 3);
    assert_eq!(shown(&soon, HERE).0, Keys::Allow);
    assert_eq!(shown(&soon, HERE).1, "n N");
    assert!(shown(&soon, HERE).2.ends_with("saying why"));
    // Where the view is not attended, the same keys, dim.
    let mut away = set_up("Bash", 3, 3, 3);
    let mut unattended = View {
        attended: false,
        ..View::default()
    };
    unattended.columns = 80;
    unattended.wraps = true;
    unattended.rows = vec![Row {
        start: 8,
        end: 12,
        at: 2,
        cells: 3,
        under: None,
    }];
    away.1.look(&unattended, false, Instant::now());
    assert_eq!(shown(&away, waits).0, Keys::Allow);
    assert_eq!(shown(&away, waits).1, "");
    // Read, and its end out of view: `y` is not shown.
    let away = set_up("Bash", 3, 3, 2);
    assert_eq!(shown(&away, HERE).0, Keys::ToEnd);
    assert_eq!(shown(&away, HERE).1, "[SPC] n N");
    assert!(shown(&away, HERE).2.ends_with("all read"));
    let some = set_up("Bash", 30, 10, 10);
    assert_eq!(shown(&some, HERE).0, Keys::ReadOn);
    assert_eq!(shown(&some, HERE).1, "[SPC] n N C-u y");
    // Nothing of it was in view for long enough to ask about.
    let unseen = set_up("Bash", 30, 0, 10);
    assert_eq!(shown(&unseen, HERE).1, "[SPC] n N");
    // What is not shown is allowed only unread.
    let long = set_up("Bash", 2002, 2001, 2001);
    assert_eq!(shown(&long, HERE).0, Keys::Unread);
    assert_eq!(shown(&long, HERE).1, "[C-u y] n N");
    assert!(shown(&long, HERE).2.ends_with("2 lines not shown"));
    let long = set_up("Bash", 2002, 20, 20);
    assert_eq!(shown(&long, HERE).0, Keys::ReadOn);
    assert!(shown(&long, HERE).2.ends_with("20 of 2002 rows read"));
    let none = set_up("Bash", 40 << 10, 1, 1);
    assert_eq!(shown(&none, HERE).0, Keys::Unread);
    assert!(shown(&none, HERE).2.ends_with("not shown at all"));
    // Elsewhere, only the way there, whatever waits.
    let elsewhere = Says {
        point: Point::Elsewhere,
        answers: false,
        ..HERE
    };
    assert_eq!(shown(&all, elsewhere).1, "[C-c C-j]");
}

#[test]
fn a_line_fits_any_width_and_leaves_no_key_out() {
    let odd = "mcp__\u{202e}server__".repeat(8);
    for (tool, lines, read, shown) in [
        ("Bash", 3, 3, 3),
        ("Bash", 3, 0, 3),
        (&odd, 3, 3, 1),
        (&odd, 202, 34, 34),
        ("Edit", 2002, 2001, 2001),
        ("Bash", 40 << 10, 1, 1),
    ] {
        let (block, reading) = set_up(tool, lines, read, shown);
        for width in 0..=160 {
            for says in [
                HERE,
                Says {
                    answers: false,
                    ..HERE
                },
                Says {
                    point: Point::Elsewhere,
                    ..HERE
                },
                COMPOSER,
            ] {
                let line = line(&block, &reading, says, width);
                let text = &line.shown.text;
                let rows: Vec<&str> = text.split('\n').collect();
                assert_eq!(rows.len(), line.rows, "{width}");
                for row in &rows {
                    assert!(cells_of(row) <= width.max(1), "{width}: {row:?}");
                    assert!(!row.ends_with(' '), "{width}: {row:?}");
                }
                if width < NARROWEST {
                    assert_eq!((line.keys, lit(&line).len()), (Keys::Narrow, 0));
                    continue;
                }
                for key in line.keys.keys(&block) {
                    let (key, ..) = key.words();
                    assert!(
                        rows.iter().any(|row| row.contains(&format!(" {key} "))),
                        "{width}: {key} in {text:?}"
                    );
                }
                // The tool's name is there, as far as what was read leaves it room.
                let name: String = block.tool.chars().take(4).collect();
                let cut = width < 32 && rows[0].contains('…');
                assert!(cut || rows[0].contains(&name), "{width}: {text:?}");
                // Every byte is oso's, and in one of its faces.
                let mut at = 0;
                for (range, face) in &line.shown.faces {
                    assert_eq!(range.start, at);
                    assert!(matches!(
                        face,
                        Face::RequestTitle
                            | Face::RequestBody
                            | Face::CardKey
                            | Face::RequestKey
                            | Face::Dim
                    ));
                    at = range.end;
                }
                assert_eq!(at, text.len());
                assert!(
                    text.chars().all(|c| c.is_ascii() || "⚠·…\n".contains(c)),
                    "{text:?}"
                );
            }
        }
    }
}

/// As the keys allow nothing before all of it was read, how much was is said at every width that
/// shows the keys, in full or in fewer words, whatever the tool's name.
#[test]
fn what_was_read_is_said_whole_at_every_width() {
    for tool in ["Bash", "mcp__notes__search_pages_by_their_title"] {
        for lines in [1, 12, 201, 2001] {
            for read in [0, 1, lines / 2] {
                let set_up = set_up(tool, lines, read, read);
                let (read, of) = set_up.1.lines();
                if set_up.1.all_read() {
                    continue;
                }
                for width in NARROWEST..130 {
                    let text = text(&set_up, HERE, width);
                    let first = text.lines().next().unwrap();
                    let says = [
                        format!(" {read} of {of} rows read"),
                        format!(" {read}/{of} read"),
                    ];
                    let said = says.iter().any(|says| first.ends_with(says.as_str()));
                    assert!(said, "{width}: {text}");
                    assert!(cells_of(first) < width, "{width}: {text}");
                }
            }
        }
    }
}

/// At a width, a line has as many rows whatever it says, so that nothing it says as its call is read,
/// answered or left moves the transcript's rows.
#[test]
fn a_calls_line_keeps_its_rows_as_it_is_read() {
    let states = [
        set_up("Edit", 201, 0, 34),
        set_up("Edit", 201, 34, 34),
        set_up("Edit", 201, 202, 34),
        set_up("Edit", 201, 202, 202),
    ];
    let mut most = 0;
    for width in NARROWEST..=160 {
        let mut rows = states.iter().flat_map(|its| {
            POINTS.map(|point| line(&its.0, &its.1, Says { point, ..HERE }, width).rows)
        });
        let first = rows.next().unwrap();
        assert!(rows.all(|rows| rows == first), "{width}");
        most = most.max(first);
        if width >= 100 {
            assert_eq!(first, 1, "{width}");
        }
        if width >= 24 {
            assert!(first <= 3, "{width}: {first}");
        }
    }
    assert!(most <= 5);
}

/// From the composer the line says its chords, the one that allows lit once all of the call was read;
/// and how to go to it, of a call not all shown, which its line alone allows (ADR 0308).
#[test]
fn from_the_composer_a_line_says_its_chords() {
    let all = set_up("Bash", 3, 3, 3);
    assert_eq!(
        text(&all, COMPOSER, 100),
        concat!(
            "  ⚠ Bash asks to run   C-c y  allow  C-c d deny  C-c D deny, saying why",
            "                    all read"
        )
    );
    assert_eq!(
        text(&all, COMPOSER, 36),
        concat!(
            "  ⚠ Bash                   all read\n",
            "   C-c y  allow\n",
            "  C-c d deny  C-c D why"
        )
    );
    let lit = |its: &(Block, Reading), says| lit(&line(&its.0, &its.1, says, 100));
    assert_eq!(lit(&all, COMPOSER), "[C-c y] C-c d C-c D");
    let waits = Says {
        answers: false,
        ..COMPOSER
    };
    assert_eq!(lit(&all, waits), "");
    // Some of it not read: it denies, and allows nothing.
    let some = set_up("Edit", 201, 34, 34);
    assert_eq!(lit(&some, COMPOSER), "C-c d C-c D");
    // Not all of it is shown.
    let cut = set_up("Bash", 40 << 10, 1, 1);
    assert!(text(&cut, COMPOSER, 100).contains("   C-c C-j  answers it  C-c d deny"));
}

/// Questions' line says how to go to their float, wherever point is (ADR 0310).
#[test]
fn a_questions_line_says_how_to_go_to_their_float() {
    use crate::sessions::native::request::questions::tests::asked;
    let two = [asked("Which?", &["a"], false), asked("And?", &["b"], false)];
    let block = Block::questions(&two).unwrap();
    let reading = Reading::new(&block);
    for point in POINTS {
        let says = Says {
            point,
            answers: point != Point::Elsewhere,
            ..HERE
        };
        let line = line(&block, &reading, says, 62);
        assert_eq!((line.keys, line.rows), (Keys::Go, 1));
        assert_eq!(lit(&line), "[C-c C-j]");
        assert_eq!(
            line.shown.text,
            "  ⚠ Claude asks 2 questions   C-c C-j  answers them"
        );
    }
    let narrow = line(&block, &reading, HERE, 40);
    assert_eq!(narrow.shown.text, "  ⚠ 2 questions   C-c C-j  answers");
    let one = Block::questions(&two[..1]).unwrap();
    let at = |width| line(&one, &Reading::new(&one), HERE, width).shown.text;
    assert_eq!(at(20), "  ⚠ Claude asks\n   C-c C-j  answers");
    assert_eq!(at(19), "Claude asks");
}

/// With the block's title in view, a row does not say again what waits: its keys start in that place
/// (ADR 0353). In as many rows as with it, one of its own keeps it, as it would be blank.
#[test]
fn a_line_names_what_waits_where_the_title_is_out_of_view() {
    let titled = Says {
        titled: true,
        ..HERE
    };
    let all = set_up("Bash", 3, 3, 3);
    assert_eq!(
        text(&all, titled, 80),
        "   y  allow  n deny  N deny, saying why                                all read"
    );
    assert_eq!(text(&all, titled, 60), text(&all, HERE, 60));
    for its in [&all, &set_up("mcp__notes__search_pages", 201, 34, 34)] {
        for width in 0..=160 {
            for point in POINTS {
                let [named, not] = [false, true].map(|titled| {
                    let says = Says {
                        point,
                        titled,
                        ..HERE
                    };
                    line(&its.0, &its.1, says, width)
                });
                assert_eq!((named.rows, named.keys), (not.rows, not.keys), "{width}");
                let one = not.rows == 1 && width >= NARROWEST;
                assert_eq!(not.shown.text.contains('⚠'), !one && width >= NARROWEST);
                if !one && width >= NARROWEST {
                    assert_eq!(not.shown, named.shown, "{width}");
                }
            }
        }
    }
}

/// Too narrow to take an answer, the line does not say again what the title right above it says: it
/// shows the key that goes to the request, or nothing without the room, or on a call's line itself. With
/// the title out of view it says what asks.
#[test]
fn too_narrow_the_line_says_the_title_once() {
    let call = set_up("Bash", 3, 3, 3);
    let one = |_| asked("Which part?", &["All", "One"], false);
    let questions = [1, 2].map(|of| {
        let block = Block::questions(&(0..of).map(one).collect::<Vec<_>>()).unwrap();
        let reading = Reading::new(&block);
        (block, reading)
    });
    for (its, call) in [
        (&call, true),
        (&questions[0], false),
        (&questions[1], false),
    ] {
        for point in POINTS {
            for width in 0..NARROWEST {
                let says = |titled| {
                    let says = Says {
                        point,
                        titled,
                        ..HERE
                    };
                    line(&its.0, &its.1, says, width)
                };
                let key = width >= 10 && !(call && point == Point::Line);
                let shown = says(true);
                assert_eq!(
                    shown.shown.text,
                    if key { "  C-c C-j" } else { "" },
                    "{width}"
                );
                assert_eq!((shown.rows, shown.keys), (1, Keys::Narrow), "{width}");
                assert_eq!(says(false).shown.text, said(&its.0, "", width), "{width}");
            }
        }
    }
}

/// Why a key did not answer shows in the place of what was read, whole, in no more rows, with every
/// key; and where it has no room the line is as without it, and says so.
#[test]
fn a_refusal_shows_where_it_has_the_room() {
    let why = "Here is its end: press it again";
    let all = set_up("Bash", 3, 3, 3);
    let refused = Says {
        titled: true,
        refused: Some(why),
        ..HERE
    };
    assert_eq!(
        text(&all, refused, 80),
        "   y  allow  n deny  N deny, saying why         Here is its end: press it again"
    );
    let (mut said, mut not) = (0, 0);
    for its in [
        &all,
        &set_up("Edit", 201, 34, 34),
        &set_up("Bash", 2002, 9, 9),
    ] {
        for width in 0..=160 {
            for point in [Point::Line, Point::Composer] {
                for titled in [false, true] {
                    let without = Says {
                        point,
                        titled,
                        ..HERE
                    };
                    let with = Says {
                        refused: Some(why),
                        ..without
                    };
                    let (without, with) = (
                        line(&its.0, &its.1, without, width),
                        line(&its.0, &its.1, with, width),
                    );
                    assert!(!without.refused);
                    assert_eq!((with.rows, with.keys), (without.rows, without.keys));
                    if !with.refused {
                        assert_eq!(with, without, "{width}");
                        not += 1;
                        continue;
                    }
                    said += 1;
                    let rows: Vec<&str> = with.shown.text.split('\n').collect();
                    assert!(rows[0].ends_with(&format!("  {why}")), "{width}: {rows:?}");
                    assert!(rows.iter().all(|row| cells_of(row) <= width), "{width}");
                    for key in with.keys.keys(&its.0) {
                        let key = format!(" {} ", key.words().0);
                        assert!(
                            rows.iter().any(|row| row.contains(&key)),
                            "{width}: {rows:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(said > 0 && not > 0);
}

/// A plan's line has its own keys, those of a mode and its edit among them once it was read, and never a
/// call's words (ADR 0353).
#[test]
fn a_plans_line_says_what_its_keys_do() {
    let plan = |read: usize, shown: usize| {
        let (_, reading) = set_up("Bash", 9, read, shown);
        (Block::plan(9, Some(Other::Written)), reading)
    };
    let all = plan(9, 9);
    let line = text(&all, HERE, 140);
    for says in [
        "a plan",
        " y ",
        "approve",
        "a ",
        "A ",
        "e edit",
        "n keep planning",
        "all read",
    ] {
        assert!(line.contains(says), "{says}: {line}");
    }
    let some = plan(3, 3);
    for says in [HERE, COMPOSER] {
        for width in 20..160 {
            for set in [&all, &some] {
                let line = text(set, says, width);
                assert!(!line.contains("allow") && !line.contains("deny"), "{line}");
            }
        }
    }
    assert!(text(&some, HERE, 140).contains("read on"));
    assert!(text(&all, COMPOSER, 140).contains("C-c y"));
}
