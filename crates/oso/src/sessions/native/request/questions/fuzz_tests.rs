//! Questions' fuzz target (ADR 0182, "Order"), beside the calls' in `request/fuzz_tests.rs`: an
//! `AskUserQuestion`'s input made at random of the same pieces, its fields of the wrong types too.
//! Whatever it is, the questions are denied or each has a block that holds them whole, where it
//! says, only oso in its columns 0 and 1 and in its faces, wrapped too; and the choices keep to
//! their rows and widths, oso's words apart from Claude's, whatever the keys did.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=100000 cargo test -p oso --release request::questions::fuzz_tests`.

use oso_core::display_map::text_clusters;
use oso_core::minibuffer::cells_of;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

use super::{Mark, Questions, read};
use crate::sessions::native::render::{Face, Rendered};
use crate::sessions::native::request::body::{BASE, MAX_LINES, SPACE};
use crate::sessions::native::request::choices::{Says, choices, escaped, osos};
use crate::sessions::native::request::fuzz_tests::{
    face_at, joins, only_oso_stands_in, text_of, unspaced, value, wraps_apart,
};
use crate::sessions::native::request::line::{self, Keys, NARROWEST, line};
use crate::sessions::native::request::reading::Reading;

/// An `AskUserQuestion`'s input, as the tool has it or nearly: its texts of the calls' texts' pieces.
pub(crate) fn asks() -> impl Strategy<Value = Value> {
    // A label that reads as none and labels alike are denied: most are made apart.
    let label = (text_of(60), 0usize..10)
        .prop_map(|(label, apart)| match apart {
            0 => label,
            _ => format!("{label}{}", "ab".repeat(apart)),
        })
        .boxed();
    let option = prop_oneof![
        30 => (label.clone(), text_of(60))
            .prop_map(|(label, description)| json!({"label": label, "description": description})),
        6 => label.prop_map(|label| json!({"label": label})),
        1 => (text_of(60), value())
            .prop_map(|(label, description)| json!({"label": label, "description": description})),
        1 => value().prop_map(|label| json!({"label": label})),
    ]
    .boxed();
    let parts = (
        text_of(60),
        0usize..10,
        prop::option::of(text_of(60)),
        prop_oneof![
            8 => prop::collection::vec(option.clone(), 1..10),
            1 => prop::collection::vec(option, 0..12),
        ],
        prop::option::of(prop_oneof![40 => any::<bool>().prop_map(Value::Bool), 1 => value()]),
    );
    let question = parts
        .prop_map(|(question, apart, header, mut options, multi)| {
            let mut asked = Map::new();
            // Most labels are apart from the others too, as most questions are.
            for (at, option) in options.iter_mut().enumerate() {
                if let Some(Value::String(label)) = option.get_mut("label")
                    && apart > 0
                {
                    label.push_str(&"x".repeat(at));
                }
            }
            let question = match apart {
                0 => question,
                _ => format!("{question}{}", "?".repeat(apart)),
            };
            asked.insert("question".into(), json!(question));
            asked.insert("options".into(), json!(options));
            if let Some(header) = header {
                asked.insert("header".into(), json!(header));
            }
            if let Some(multi) = multi {
                asked.insert("multiSelect".into(), multi);
            }
            Value::Object(asked)
        })
        .boxed();
    prop_oneof![
        10 => prop::collection::vec(question.clone(), 1..5)
            .prop_map(|questions| json!({"questions": questions})),
        2 => prop::collection::vec(question, 0..7).prop_map(|questions| json!({"questions": questions})),
        1 => value().prop_map(|questions| json!({"questions": questions})),
    ]
}

/// The lines of Claude's in `range` of `body`, as they were before oso put its marks before them:
/// its lines of oso's words left out.
fn claudes_lines(body: &Rendered, range: std::ops::Range<usize>) -> Vec<String> {
    let mut at = range.start;
    let mut lines = Vec::new();
    for line in body.text[range].split_inclusive('\n') {
        let start = at;
        at += line.len();
        let line = line.trim_end_matches('\n');
        let osos = face_at(body, start + 2) == Some(Face::RequestBody);
        if osos && line == SPACE {
            continue;
        }
        let line = line.get(2..).unwrap_or("");
        let line = (line.strip_prefix(BASE))
            .filter(|rest| joins(rest.trim_start_matches(BASE)))
            .unwrap_or(line);
        lines.push(unspaced(line).to_owned());
    }
    lines
}

/// Says what of the choices' `shown` is not as it must be, of `questions`, `width` cells wide:
/// oso's rows first, in its faces and words alone, then a row an option that starts with oso's
/// lead in its face and has Claude's text after it only, on one row, cut to the width.
fn choices_apart(shown: &Rendered, questions: &Questions, width: usize) -> Result<(), String> {
    let options = questions.current().map_or(0, |asked| asked.options.len());
    let rows: Vec<&str> = shown.text.split('\n').collect();
    let first = rows
        .iter()
        .position(|row| face_at(shown, offset(shown, row)) != Some(Face::CardTitle));
    let first = first.unwrap_or(rows.len());
    let mut at = 0;
    for (index, row) in rows.iter().enumerate() {
        let start = at;
        at += row.len() + 1;
        let wrong = |what: &str| Err(format!("{what}: {row:?} in {:?}", shown.text));
        if cells_of(row) > width.max(1) {
            return wrong("wider than its window");
        }
        if row.chars().any(escaped) {
            return wrong("what would break or turn a row, unescaped");
        }
        if index < first {
            let osos = (row.char_indices()).all(|(offset, _)| {
                matches!(
                    face_at(shown, start + offset),
                    Some(Face::CardTitle | Face::CardKey | Face::Dim)
                )
            });
            if !osos || !row.chars().all(|c| c.is_ascii() || "·…↑↓".contains(c)) {
                return wrong("a title row of more than oso's");
            }
            continue;
        }
        let margin = usize::from(row.starts_with(' ') && face_at(shown, start).is_none());
        let rest = &row[margin..];
        let lead_end = (rest.char_indices())
            .find(|(offset, _)| face_at(shown, start + margin + offset) != Some(Face::Prompt))
            .map_or(rest.len(), |(offset, _)| offset);
        let lead = &rest[..lead_end];
        let well = |lead: &str| {
            let mut chars = lead.chars();
            matches!(chars.next(), Some(' ' | '›'))
                && chars.next().is_some_and(|c| c.is_ascii_digit())
                && matches!(chars.as_str(), " " | " [ ] " | " [x] ")
        };
        // Cut, it may end before its text does.
        if !well(lead) && rest.len() > lead_end {
            return wrong("an option's lead not oso's");
        }
        if well(lead) && osos(&rest[lead_end..]) {
            return wrong("Claude's text that starts as oso's mark or box");
        }
        for (offset, _) in rest[lead_end..].char_indices() {
            if matches!(face_at(shown, start + margin + lead_end + offset), Some(face) if face != Face::Dim)
            {
                return wrong("Claude's text in oso's face");
            }
        }
        // No cluster of it joins oso's lead.
        let clusters = text_clusters(row, 0).take(margin + lead.chars().count());
        for (cluster, own) in clusters.zip(row.chars()) {
            if !cluster.text.chars().eq([own]) {
                return wrong("a cluster that joins oso's lead");
            }
        }
    }
    if rows.len() - first > options.max(1) {
        return Err(format!("more option rows than options: {:?}", shown.text));
    }
    Ok(())
}

/// Where `row`, a slice of `shown`'s text, starts in it.
fn offset(shown: &Rendered, row: &str) -> usize {
    row.as_ptr() as usize - shown.text.as_ptr() as usize
}

proptest! {
    /// A question's block holds its question and each option whole, each where it says, oso's
    /// marks alone in its columns; or the questions are denied.
    #[test]
    fn a_questions_block_is_whole_and_apart(input in asks(), place in (1usize..4, 1usize..4), width in 0usize..140) {
        let Ok((questions, blocks)) = read(Some(&input)) else { return Ok(()) };
        prop_assert_eq!(blocks.len(), questions.place().1);
        prop_assert!(blocks.len() <= 4);
        let asked = questions.current().unwrap();
        let first = &blocks[0];
        let body = first.body();
        prop_assert_eq!(only_oso_stands_in(first), Ok(()), "{:?}", body.text);
        prop_assert!(body.text.lines().count() <= MAX_LINES);
        prop_assert_eq!(body.runs().iter().map(|run| run.0).sum::<usize>(), body.text.len());
        let places = first.asked().unwrap();
        prop_assert_eq!(places.question.start, 0);
        prop_assert_eq!(places.options.len(), asked.options.len());
        let mut wanted: Vec<String> = Vec::new();
        if !asked.header.is_empty() {
            wanted.extend(asked.header.split('\n').map(str::to_owned));
        }
        wanted.extend(asked.question.split('\n').map(str::to_owned));
        prop_assert_eq!(claudes_lines(body, places.question.clone()), wanted);
        let mut end = places.question.end;
        for (at, (range, (label, description))) in places.options.iter().zip(&asked.options).enumerate() {
            prop_assert_eq!(range.start, end);
            end = range.end;
            let number = (at + 1).to_string();
            let rest = body.text[range.clone()].strip_prefix(&number);
            prop_assert!(rest.is_some_and(|rest| rest.starts_with([' ', '\n'])));
            let mut wanted: Vec<String> = label.split('\n').map(str::to_owned).collect();
            if !description.is_empty() {
                wanted.extend(description.split('\n').map(str::to_owned));
            }
            prop_assert_eq!(claudes_lines(body, range.clone()), wanted);
        }
        prop_assert_eq!(end, body.text.len());
        let title = first.title(place, width);
        prop_assert_eq!(title.text.matches('\n').count(), 1);
        prop_assert!(cells_of(title.text.trim_end_matches('\n')) <= width.max(1));
        prop_assert!(title.text.chars().all(|c| c.is_ascii() || "⚠·…".contains(c)));
        let says = line::Says { here: place.0 == 1, answers: true };
        let line = line(first, &Reading::new(first), says, width);
        prop_assert!(matches!(line.keys, Keys::Go | Keys::Narrow));
        prop_assert!(line.shown.text.chars().all(|c| c.is_ascii() || "·…".contains(c)));
        prop_assert!(line.shown.text.split('\n').all(|row| cells_of(row) <= width.max(1)));
    }

    /// Wrapped, no row of a question's block starts in oso's two columns but a line's first.
    #[test]
    fn a_questions_wrapped_row_never_starts_in_osos_columns(input in asks(), columns in 15usize..100) {
        let Ok((_, blocks)) = read(Some(&input)) else { return Ok(()) };
        prop_assert_eq!(wraps_apart(&blocks[0], columns), Ok(()));
    }

    /// Whatever the keys do, the choices keep to their width and their rows, oso's apart from
    /// Claude's.
    #[test]
    fn the_choices_keep_osos_apart(
        input in asks(),
        keys in prop::collection::vec(0u8..6, 0..12),
        writes in (any::<bool>(), any::<bool>()),
        top in 0usize..12,
        width in 0usize..140,
        room in 0usize..14,
    ) {
        let Ok((mut questions, _)) = read(Some(&input)) else { return Ok(()) };
        for key in keys {
            match key {
                0 => drop(questions.move_mark(1)),
                1 => drop(questions.move_mark(-1)),
                2 => drop(questions.toggle()),
                3 => drop(questions.mark_input()),
                4 => drop(questions.take()),
                _ => drop(questions.give("mine")),
            }
        }
        let writes = Says { answers: writes.0, text: writes.1 };
        let shown = choices(&questions, writes, top, width, room);
        prop_assert_eq!(shown.shown.text.split('\n').count(), shown.rows);
        prop_assert_eq!(choices_apart(&shown.shown, &questions, width), Ok(()));
        prop_assert_eq!(shown.takes, width >= NARROWEST);
        let options = questions.current().map_or(0, |asked| asked.options.len());
        prop_assert!(shown.top < options.max(1));
        match (questions.mark(), shown.marked) {
            (Mark::Option(at), Some(row)) => {
                let marked = shown.shown.text.split('\n').nth(row).unwrap();
                let wanted = format!("›{}", at + 1);
                prop_assert!(!shown.takes || marked.trim_start().starts_with(&wanted), "{:?}", marked);
            }
            (Mark::Input, None) => {}
            (Mark::Option(_), None) => prop_assert_eq!(options, 0),
            (Mark::Input, Some(_)) => prop_assert!(false, "a mark on the input marks no row"),
        }
    }
}

/// How many inputs of [`asks`] are read: enough for the targets above to mean something.
#[test]
fn most_questions_made_are_read() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strategy = asks();
    let read = (0..400)
        .filter(|_| {
            let input = strategy.new_tree(&mut runner).unwrap().current();
            read(Some(&input)).is_ok()
        })
        .count();
    assert!(read > 200, "{read} of 400");
}
