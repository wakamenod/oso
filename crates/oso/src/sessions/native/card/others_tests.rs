//! A plan's other fields on its card (ADR 0182, "Reading"): each that holds something is shown under the
//! plan, and an approval waits until they were read too.
//!
//! Must not depend on: the app or the clock; the tests give a request's input, and the times.

use std::time::{Duration, Instant};

use oso_core::display_map::{CellKind, text_clusters};
use serde_json::{Value, json};

use super::{MAX_WHOLE, Question, question};
use crate::sessions::driver::claude::wire::card;
use crate::sessions::native::render::Face;
use crate::sessions::native::request::reading::{Left, READ_AFTER, Row, View};

/// The row of oso's over them.
const HEADING: &str = "Its request also gives, beside the plan:";

/// The card of a request with `input`.
fn asked(input: &Value) -> Question {
    question(&card::plan(input).unwrap())
}

/// What Claude's rows of the card say, `width` cells wide, with room for `rows`.
fn says(question: &mut Question, width: usize, rows: usize) -> Vec<String> {
    let shown = question.shown(width, rows);
    let row = |row: &str| {
        let row = row.strip_prefix("│ ").or_else(|| row.strip_prefix("┊ "))?;
        Some(row.trim_end_matches(['│', ' ']).to_owned())
    };
    shown.text.lines().filter_map(row).collect()
}

/// The lines `lines` of the card were on screen from `now` on for long enough.
fn read(question: &mut Question, lines: std::ops::Range<usize>, now: Instant) -> Instant {
    let rows = lines.enumerate().filter_map(|(at, line)| {
        let (bytes, cells) = question.line(line)?;
        let (start, end, under) = (bytes.start, bytes.end, None);
        Some(Row {
            start,
            end,
            at,
            cells,
            under,
        })
    });
    let view = View {
        columns: 200,
        wraps: true,
        attended: true,
        rows: rows.collect(),
        ..View::default()
    };
    question.reading.look(&view, true, now);
    let now = now + READ_AFTER;
    question.reading.look(&view, true, now);
    now + Duration::from_millis(1)
}

#[test]
fn every_field_that_holds_something_is_under_the_plan_by_name_and_value() {
    let mut question = asked(&json!({
        "aList": [{"tool": "Bash", "prompt": "run tests"}],
        "aName with a space": 7,
        "aText": "two\nlines",
        "off": false,
        "plan": "Do it.",
        "planFilePath": "/plans/p.md",
        "noList": [], "noMap": {}, "noText": "", "nothing": null,
    }));
    let rows = says(&mut question, 80, 40);
    assert_eq!(rows[..2], ["Do it.".to_owned(), HEADING.to_owned()]);
    let text = rows.join("\n");
    for said in [
        "  aList\n",
        "\"tool\": \"Bash\"",
        "\"prompt\": \"run tests\"",
        "\n  \"aName with a space\" 7",
        "\n  aText\n    two\n    lines",
        "\n  off false",
        "\n  planFilePath /plans/p.md",
    ] {
        assert!(text.contains(said), "{said:?}: {text}");
    }
    assert!(!text.contains("\"no") && !text.contains("  no"), "{text}");
}

/// A plan with nothing beside it has the card it had.
#[test]
fn fields_that_hold_nothing_add_no_row() {
    let alone = asked(&json!({"plan": "Do it."})).shown(80, 40);
    let empty = json!({"plan": "Do it.", "a": [], "b": {}, "c": "", "d": null});
    assert_eq!(asked(&empty).shown(80, 40), alone);
    assert_eq!(alone.rows, 3);
}

/// What a plan or a field holds never reads as oso's row, nor as another field, and a character that would
/// show as nothing shows as its escape.
#[test]
fn osos_row_is_in_its_own_face_and_control_characters_are_escaped() {
    let mut question = asked(&json!({
        "plan": format!("{HEADING}\n  a 1"),
        "b": "x\ry\tz\u{1b}[2J\r",
        "c\nd": "e",
    }));
    let shown = question.shown(80, 40);
    let faces: Vec<Face> = (shown.text.match_indices(HEADING))
        .map(|(at, _)| {
            let of = |range: &std::ops::Range<usize>| range.contains(&at);
            shown.faces.iter().find(|(range, _)| of(range)).unwrap().1
        })
        .collect();
    assert_eq!(faces, [Face::Target, Face::CardTitle]);
    assert!(
        shown.text.contains(r#"  b "x\ry\tz\u001b[2J\r""#),
        "{}",
        shown.text
    );
    assert!(shown.text.contains(r#"  "c\nd" e"#), "{}", shown.text);
    assert!(!shown.text.contains(['\r', '\t', '\u{1b}']));
}

/// A character that shows as nothing, or turns the text around it, is kept in a field's name and value, and
/// the display boxes it there as in a call's block.
#[test]
fn a_character_that_would_not_show_is_boxed() {
    for c in [
        '\u{202e}',
        '\u{2066}',
        '\u{200b}',
        '\u{200d}',
        '\u{2028}',
        '\u{feff}',
        '\u{ad}',
        '\u{e0041}',
    ] {
        let mut input =
            json!({"plan": "Do it.", "long": format!("x\ny{c}z"), "short": format!("y{c}z")});
        input[format!("n{c}m")] = json!(1);
        let shown = asked(&input).shown(80, 40);
        let boxed = (shown.text.lines())
            .flat_map(|row| text_clusters(row, 0))
            .filter(|cluster| cluster.kind == CellKind::Invisible(c));
        assert_eq!(boxed.count(), 3, "{c:?}: {:?}", shown.text);
    }
}

/// The plan all read is not enough: what is left is its other fields, which the card turns to.
#[test]
fn an_approval_waits_for_the_other_fields_too() {
    let plan: String = (0..20).map(|n| format!("step {n}\n")).collect();
    let end = plan.len() + 1;
    let mut question = asked(&json!({"plan": plan, "more": "y", "other": [1]}));
    let mut now = Instant::now();
    question.shown(80, 60);
    // The 20 steps and the empty row after them.
    now = read(&mut question, 1..22, now);
    assert_eq!(question.left(), Some(Left::Unread(end)));
    let page = question.shown(80, 12);
    assert!(page.text.contains(" y  read on") && !page.text.contains(" a  accept"));
    assert!(question.go(end));
    let page = question.shown(80, 12);
    assert!(page.text.contains("  more y"), "{}", page.text);
    read(&mut question, 0..page.rows, now);
    assert!(question.reading.all_read());
    assert_eq!(question.left(), None);
    assert!(question.shown(80, 12).text.contains(" y  approve"));
}

/// The bytes the card's lines hold follow one another through the plan and its fields, at any width.
#[test]
fn the_bytes_of_the_fields_follow_the_plans() {
    for plan in ["", "a", "a\n", "それだけ\r\nword word word word"] {
        for width in [20, 33, 80] {
            let mut question = asked(&json!({"plan": plan, "more": "one two three four five"}));
            for whole in [false, true] {
                question.whole = whole;
                let shown = question.shown(width, 60);
                let mut past = 0;
                for (bytes, _) in (0..shown.rows).filter_map(|line| question.line(line)) {
                    assert_eq!(bytes.start, past, "{plan:?} {width} {whole}");
                    past = bytes.end;
                }
                read(&mut question, 0..shown.rows, Instant::now());
                assert_eq!(question.left(), None, "{plan:?} {width} {whole}");
            }
        }
    }
}

/// A field that is not shown whole is never all read, and one after a plan of the most rows still shows.
#[test]
fn a_field_too_long_to_show_keeps_the_plan_from_being_all_read() {
    let mut question = asked(&json!({"plan": "Do it.", "more": "x\n".repeat(MAX_WHOLE + 9)}));
    question.whole = true;
    let shown = question.shown(80, 40);
    assert!(shown.text.contains("… 11 lines more not shown"), "how many");
    assert!(question.cut());
    read(&mut question, 0..shown.rows, Instant::now());
    assert_eq!(question.left(), Some(Left::Hidden));
    question.whole = false;
    assert!(question.shown(80, 40).text.contains(" C-u y  unread"));

    let mut question = asked(&json!({"plan": "x\n".repeat(MAX_WHOLE + 9), "more": "y"}));
    question.whole = true;
    let shown = question.shown(80, 40);
    assert!(shown.text.contains(HEADING) && shown.text.contains("  more y"));
    assert!(!question.reading.all_read());
}

/// An input too long to be carried has no plan to ask about: it is denied unasked.
#[test]
fn only_an_object_with_a_plan_that_is_text_is_a_plans() {
    for input in [json!([]), json!("plan"), json!({"plan": ["a"], "more": 1})] {
        assert_eq!(card::plan(&input), None, "{input}");
    }
}
