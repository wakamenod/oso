//! Questions' fuzz target (ADR 0182, "Order"), beside the calls' in `request/fuzz_tests.rs`: an
//! `AskUserQuestion`'s input made at random of the same pieces, its fields of the wrong types too.
//! Whatever it is, the questions are denied or their block is oso's one row (ADR 0310, as amended).
//! The float they are picked in is `request/float/fuzz_tests.rs`'.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=100000 cargo test -p oso --release request::questions::fuzz_tests`.

use oso_core::minibuffer::cells_of;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

use super::read;
use crate::sessions::driver::event::ask::MAX_QUESTIONS;
use crate::sessions::native::render::Rendered;
use crate::sessions::native::request::fuzz_tests::{text_of, value};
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
    ];
    let option = (option, others())
        .prop_map(|(option, others)| with(option, others))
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
    let question = parts.prop_map(|(question, apart, header, mut options, multi)| {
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
    });
    let question = (question, others())
        .prop_map(|(question, others)| with(question, others))
        .boxed();
    let asks = prop_oneof![
        10 => prop::collection::vec(question.clone(), 1..5)
            .prop_map(|questions| json!({"questions": questions})),
        2 => prop::collection::vec(question, 0..7).prop_map(|questions| json!({"questions": questions})),
        1 => value().prop_map(|questions| json!({"questions": questions})),
    ];
    (asks, others()).prop_map(|(asks, others)| with(asks, others))
}

/// Other fields, mostly none.
fn others() -> impl Strategy<Value = Vec<(String, Value)>> {
    prop_oneof![
        4 => Just(Vec::new()),
        1 => prop::collection::vec((text_of(20), prop_oneof![value(), text_of(60).prop_map(Value::from)]), 1..3),
    ]
}

/// `value` with `others` beside its own fields.
fn with(mut value: Value, others: Vec<(String, Value)>) -> Value {
    if let Some(fields) = value.as_object_mut() {
        for (name, other) in others {
            fields.entry(name).or_insert(other);
        }
    }
    value
}

proptest! {
    /// A call's questions are denied, or their block is oso's one row with nothing of Claude's in it.
    #[test]
    fn a_calls_questions_block_is_osos_row_alone(input in asks(), place in (1usize..4, 1usize..4), width in 0usize..140) {
        let Ok((picks, block)) = read(Some(&input)) else { return Ok(()) };
        prop_assert!(picks.asked().len() <= MAX_QUESTIONS);
        prop_assert_eq!(block.questions_asked(), Some(picks.asked().len()));
        prop_assert_eq!(block.body(), &Rendered::default());
        let title = block.title(place, width);
        // With nothing under it, it is the last row.
        prop_assert!(!title.text.contains('\n'));
        prop_assert!(cells_of(&title.text) <= width.max(1));
        prop_assert!(title.text.chars().all(|c| c.is_ascii() || "⚠·…".contains(c)));
        let says = line::Says { point: [line::Point::Elsewhere, line::Point::Line, line::Point::Composer][place.0 % 3], answers: true, titled: false, refused: None };
        let line = line(&block, &Reading::new(&block), says, width);
        prop_assert!(matches!(line.keys, Keys::Go | Keys::Narrow));
        prop_assert!(line.shown.text.chars().all(|c| c.is_ascii() || "⚠·…".contains(c)));
        prop_assert!(line.shown.text.split('\n').all(|row| cells_of(row) <= width.max(1)));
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
