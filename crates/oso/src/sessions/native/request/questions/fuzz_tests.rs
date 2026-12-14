//! Questions' fuzz target (ADR 0182, "Order"), beside the calls' in `request/fuzz_tests.rs`: an
//! `AskUserQuestion`'s input made at random of the same pieces, its fields of the wrong types too.
//! Whatever it is, the questions are denied or one block holds them all whole, only oso in its
//! columns 0 and 1 and in its faces, wrapped too (ADR 0310). The float they are picked in is
//! `request/float/fuzz_tests.rs`'.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=100000 cargo test -p oso --release request::questions::fuzz_tests`.

use oso_core::minibuffer::cells_of;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

use super::read;
use crate::sessions::native::render::{Face, Rendered};
use crate::sessions::native::request::body::{BASE, MAX_LINES, SPACE};
use crate::sessions::native::request::fuzz_tests::{
    face_at, joins, only_oso_stands_in, text_of, unspaced, value, wraps_apart,
};
use crate::sessions::native::request::line::{self, Keys, line};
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

proptest! {
    /// A call's block holds each question and each option whole, in their order, oso's marks
    /// alone in its columns; or the questions are denied.
    #[test]
    fn a_calls_questions_block_is_whole_and_apart(input in asks(), place in (1usize..4, 1usize..4), width in 0usize..140) {
        let Ok((picks, block)) = read(Some(&input)) else { return Ok(()) };
        prop_assert!(picks.asked().len() <= 4);
        prop_assert_eq!(block.questions_asked(), Some(picks.asked().len()));
        let body = block.body();
        prop_assert_eq!(only_oso_stands_in(&block), Ok(()), "{:?}", body.text);
        prop_assert!(body.text.lines().count() <= MAX_LINES);
        prop_assert_eq!(body.runs().iter().map(|run| run.0).sum::<usize>(), body.text.len());
        let mut wanted: Vec<String> = Vec::new();
        for asked in picks.asked() {
            if !asked.header.is_empty() {
                wanted.extend(asked.header.split('\n').map(str::to_owned));
            }
            wanted.extend(asked.question.split('\n').map(str::to_owned));
            for (label, description) in &asked.options {
                wanted.extend(label.split('\n').map(str::to_owned));
                if !description.is_empty() {
                    wanted.extend(description.split('\n').map(str::to_owned));
                }
            }
        }
        prop_assert_eq!(claudes_lines(body, 0..body.text.len()), wanted);
        let title = block.title(place, width);
        prop_assert_eq!(title.text.matches('\n').count(), 1);
        prop_assert!(cells_of(title.text.trim_end_matches('\n')) <= width.max(1));
        prop_assert!(title.text.chars().all(|c| c.is_ascii() || "⚠·…".contains(c)));
        let says = line::Says { here: place.0 == 1, answers: true };
        let line = line(&block, &Reading::new(&block), says, width);
        prop_assert!(matches!(line.keys, Keys::Go | Keys::Narrow));
        prop_assert!(line.shown.text.chars().all(|c| c.is_ascii() || "·…".contains(c)));
        prop_assert!(line.shown.text.split('\n').all(|row| cells_of(row) <= width.max(1)));
    }

    /// Wrapped, no row of a question's block starts in oso's two columns but a line's first.
    #[test]
    fn a_questions_wrapped_row_never_starts_in_osos_columns(input in asks(), columns in 15usize..100) {
        let Ok((_, block)) = read(Some(&input)) else { return Ok(()) };
        prop_assert_eq!(wraps_apart(&block, columns), Ok(()));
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
