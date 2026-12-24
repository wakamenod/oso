//! A plan's other fields under it (ADR 0182, "Reading"; ADR 0353): each that holds something is shown by
//! name and value, and an approval waits until they were read too.
//!
//! Must not depend on: the app or the clock; the tests give a request's input, and the times.

use std::ops::Range;
use std::time::Instant;

use oso_core::display_map::{CellKind, text_clusters};
use serde_json::{Value, json};

use super::Approving;
use crate::sessions::driver::claude::wire::card;
use crate::sessions::native::request::body::Hidden;
use crate::sessions::native::request::reading::{Left, READ_AFTER, Row, View};

/// The row of oso's over them.
const HEADING: &str = "Its request also gives, beside the plan:";

/// The plan of a request with `input`.
fn asked(input: &Value) -> Approving {
    Approving::new(&card::plan(input).unwrap(), 80)
}

fn text(plan: &Approving) -> &str {
    &plan.plan().text().text
}

/// The rows `rows` of its text were on screen for long enough.
fn read(plan: &mut Approving, rows: Range<usize>) {
    let mut start = 0;
    let all: Vec<Row> = (text(plan).split_inclusive('\n').enumerate())
        .map(|(at, line)| {
            let (from, cells, under) = (start, line.len(), None);
            start += line.len();
            let (start, end) = (from, start);
            Row {
                start,
                end,
                at,
                cells,
                under,
            }
        })
        .collect();
    let view = View {
        columns: 10_000,
        wraps: true,
        attended: true,
        rows: all[rows].to_vec(),
        ..View::default()
    };
    let now = Instant::now();
    plan.plan_mut().look(&View::default(), true, now);
    plan.plan_mut().look(&view, true, now);
    plan.plan_mut().look(&view, true, now + READ_AFTER);
}

#[test]
fn every_field_that_holds_something_is_under_the_plan_by_name_and_value() {
    let plan = asked(&json!({
        "aList": [{"tool": "Bash", "prompt": "run tests"}],
        "aName with a space": 7,
        "aText": "two\nlines",
        "off": false,
        "plan": "Do it.",
        "planFilePath": "/plans/p.md",
        "noList": [], "noMap": {}, "noText": "", "nothing": null,
    }));
    let text = text(&plan);
    assert!(
        text.starts_with(&format!("  Do it.\n{HEADING}\n")),
        "{text}"
    );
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

#[test]
fn fields_that_hold_nothing_add_no_row() {
    let empty = json!({"plan": "Do it.", "a": [], "b": {}, "c": "", "d": null});
    assert_eq!(text(&asked(&empty)), "  Do it.");
}

/// What a plan or a field holds never reads as oso's row, nor as another field: only oso's own starts at
/// the first column, as drawn and as written. A character that would show as nothing is its escape.
#[test]
fn osos_rows_alone_start_at_the_first_column_and_control_characters_are_escaped() {
    let mut plan = asked(&json!({
        "plan": format!("{HEADING}\n\n  a 1\n\n\u{301}b\n\n{HEADING}"),
        "b": "x\ry\tz\u{1b}[2J\r",
        "c\nd": "e",
        "f": format!("one\n{HEADING}"),
    }));
    for colours in [true, false] {
        plan.draw(80, colours);
        let text = text(&plan);
        let osos: Vec<&str> = (text.lines())
            .filter(|line| !line.is_empty() && !line.starts_with("  "))
            .collect();
        assert_eq!(osos, [HEADING], "{text}");
        assert!(text.contains(r#"  b "x\ry\tz\u001b[2J\r""#), "{text}");
        assert!(text.contains(r#"  "c\nd" e"#), "{text}");
        assert!(!text.contains(['\r', '\t', '\u{1b}']));
    }
}

/// A character that shows as nothing, or turns the text around it, is kept in the plan, and in a field's
/// name and value, and the display boxes it there as in a call's block.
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
        let mut input = json!({
            "plan": format!("a{c}b"), "long": format!("x\ny{c}z"), "short": format!("y{c}z"),
        });
        input[format!("n{c}m")] = json!(1);
        let plan = asked(&input);
        let boxed = (text(&plan).lines())
            .flat_map(|row| text_clusters(row, 0))
            .filter(|cluster| cluster.kind == CellKind::Invisible(c));
        assert_eq!(boxed.count(), 4, "{c:?}: {:?}", text(&plan));
    }
}

/// The plan all read is not enough: what is left is its other fields.
#[test]
fn an_approval_waits_for_the_other_fields_too() {
    let steps: String = (0..20).map(|n| format!("- step {n}\n")).collect();
    let mut plan = asked(&json!({"plan": steps, "more": "y", "other": [1]}));
    let fields = text(&plan).find("  more y").unwrap();
    let rows = text(&plan).lines().count();
    // The steps and oso's row under them.
    read(&mut plan, 0..21);
    assert_eq!(plan.plan().left(), Some(Left::Unread(fields)));
    assert!(!plan.plan().reading().allows());
    read(&mut plan, 21..rows);
    assert_eq!(plan.plan().left(), None);
    // Their end not in view, they wait for it.
    read(&mut plan, 0..21);
    assert_eq!(plan.plan().left(), Some(Left::End));
}

/// Oso's row over the fields holds nothing to read, so it counts as read from the start; no row of Claude's
/// does.
#[test]
fn only_osos_row_counts_as_read_before_it_was_shown() {
    let plan = asked(&json!({"plan": "One.\nTwo.", "planFilePath": "/plans/p.md"}));
    let reading = plan.plan().reading();
    assert_eq!(reading.lines(), (1, 4));
    // Of Claude's rows, oso's two cells before each alone.
    let read: String = (reading.ranges().iter())
        .map(|rows| &text(&plan)[rows.clone()])
        .collect();
    assert_eq!(read.trim(), HEADING);
    let alone = asked(&json!({"plan": "One.\nTwo."}));
    assert_eq!(alone.plan().reading().lines(), (0, 2));
}

/// A field that is not shown whole is never all read, whatever was on screen.
#[test]
fn a_field_too_long_to_show_keeps_the_plan_from_being_all_read() {
    let mut plan = asked(&json!({"plan": "Do it.", "more": "x\n".repeat(2100)}));
    assert_ne!(plan.plan().reading().hidden(), Hidden::Nothing);
    let rows = text(&plan).lines().count();
    read(&mut plan, 0..rows);
    assert_eq!(plan.plan().left(), Some(Left::Hidden));
    // One after a plan of any length shows.
    let plan = asked(&json!({"plan": "x\n".repeat(3000), "more": "y"}));
    assert!(text(&plan).ends_with(&format!("{HEADING}\n  more y")));
    assert!(!plan.plan().reading().all_read());
}

/// A plan its request cut is never all read, and says it was cut.
#[test]
fn a_cut_plan_says_so_and_is_never_all_read() {
    let long = "x\n".repeat(80 << 10);
    let mut plan = asked(&json!({"plan": long}));
    assert!(plan.plan().cut());
    assert!(text(&plan).ends_with("\n(the request cut it)"));
    let rows = text(&plan).lines().count();
    read(&mut plan, 0..rows);
    assert_eq!(plan.plan().left(), Some(Left::Hidden));
}

/// Nothing but an object with a plan that is text is a plan's: it is denied unasked.
#[test]
fn only_an_object_with_a_plan_that_is_text_is_a_plans() {
    for input in [json!([]), json!("plan"), json!({"plan": ["a"], "more": 1})] {
        assert_eq!(card::plan(&input), None, "{input}");
    }
}
