//! Tests of formatting as plain values (ADR 0192, step 5): what `initialize` says of it, what a
//! `textDocument/formatting` sends, and its answer read whole or not at all, at each bound and
//! past it.
//!
//! Must not depend on: `server`, threads or processes.

use serde_json::{Value, json};

use super::*;
use crate::limits::{FORMAT_BYTES_MAX, FORMAT_EDITS_MAX};
use crate::position::Position;

fn edit(line: u32, text: &str) -> Value {
    json!({
        "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 4}},
        "newText": text,
    })
}

#[test]
fn a_server_formats_if_it_says_so_by_true_or_by_options() {
    let of = |provider: Value| {
        formatting(&json!({"capabilities": {"documentFormattingProvider": provider}}))
    };
    assert_eq!(of(json!(true)), Formatting { offers: true });
    assert_eq!(
        of(json!({"workDoneProgress": true})),
        Formatting { offers: true }
    );
    assert_eq!(of(json!(false)), Formatting::default());
    assert_eq!(of(json!("yes")), Formatting::default());
    assert_eq!(
        formatting(&json!({"capabilities": {}})),
        Formatting::default()
    );
    assert_eq!(formatting(&json!(null)), Formatting::default());
    // Range formatting alone is not formatting a document.
    assert_eq!(
        formatting(&json!({"capabilities": {"documentRangeFormattingProvider": true}})),
        Formatting::default()
    );
}

#[test]
fn the_ask_names_the_document_and_the_buffers_indentation() {
    assert_eq!(
        formatting_params("file:///w/a.sh", 2, true),
        json!({
            "textDocument": {"uri": "file:///w/a.sh"},
            "options": {"tabSize": 2, "insertSpaces": true},
        })
    );
    assert_eq!(
        formatting_params("file:///w/a.c", 8, false)["options"],
        json!({"tabSize": 8, "insertSpaces": false})
    );
}

#[test]
fn an_answer_is_its_edits_in_the_servers_order_and_null_is_none() {
    let answer = json!([edit(2, "let"), edit(0, "fn")]);
    assert_eq!(
        formatted(&answer).unwrap().unwrap(),
        [
            (Position::new(2, 0), Position::new(2, 4), "let".to_owned()),
            (Position::new(0, 0), Position::new(0, 4), "fn".to_owned()),
        ]
    );
    assert_eq!(formatted(&json!(null)).unwrap(), None);
    assert_eq!(formatted(&json!([])).unwrap(), Some(Vec::new()));
}

#[test]
fn an_answer_that_does_not_read_or_holds_a_control_is_refused_whole() {
    for answer in [
        json!({"changes": {}}),
        json!("x"),
        json!([edit(0, "a"), {"range": {}, "newText": "b"}]),
        json!([edit(0, "a"), {"range": edit(1, "")["range"]}]),
    ] {
        assert!(formatted(&answer).is_err(), "{answer}");
    }
    let control = json!([edit(0, "a"), edit(1, "b\u{1b}[2J")]);
    assert!(formatted(&control).unwrap_err().contains("control"));
    // Tabs and line feeds are text.
    assert!(formatted(&json!([edit(0, "\tx\n")])).is_ok());
}

#[test]
fn an_answer_is_at_most_65536_edits_and_16_mib_of_new_text() {
    assert_eq!(FORMAT_EDITS_MAX, 65_536);
    assert_eq!(FORMAT_BYTES_MAX, 16 << 20);
    let edits = |count: usize| Value::Array(vec![edit(0, ""); count]);
    assert_eq!(
        formatted(&edits(FORMAT_EDITS_MAX)).unwrap().unwrap().len(),
        FORMAT_EDITS_MAX
    );
    assert!(
        formatted(&edits(FORMAT_EDITS_MAX + 1))
            .unwrap_err()
            .contains("too many")
    );
    let half = "x".repeat(FORMAT_BYTES_MAX / 2);
    assert!(formatted(&json!([edit(0, &half), edit(1, &half)])).is_ok());
    let over = json!([edit(0, &half), edit(1, &half), edit(2, "x")]);
    assert!(formatted(&over).unwrap_err().contains("too much"));
}

/// Any JSON of the shapes a formatting answer has, and broken ones.
fn answer() -> impl proptest::strategy::Strategy<Value = Value> {
    use proptest::prelude::*;
    let text = "[a-z \t\n\u{7}\u{1b}\r]{0,12}".prop_map(Value::from);
    let position = (0u32..4, 0u32..8)
        .prop_map(|(line, character)| json!({"line": line, "character": character}));
    let range = prop_oneof![
        (position.clone(), position).prop_map(|(start, end)| json!({"start": start, "end": end})),
        Just(json!({})),
        Just(Value::Null),
    ];
    let edit = prop_oneof![
        (range.clone(), text.clone())
            .prop_map(|(range, text)| json!({"range": range, "newText": text})),
        range.prop_map(|range| json!({"range": range})),
        text.clone(),
    ];
    prop_oneof![
        proptest::collection::vec(edit, 0..12).prop_map(Value::Array),
        Just(Value::Null),
        any::<i64>().prop_map(Value::from),
        text,
    ]
}

proptest::proptest! {
    /// Any answer reads whole within the bounds, or not at all, and never panics.
    #[test]
    fn fuzz(result in answer()) {
        if let Ok(Some(edits)) = formatted(&result) {
            proptest::prop_assert!(edits.len() <= FORMAT_EDITS_MAX);
            let bytes: usize = edits.iter().map(|(_, _, text)| text.len()).sum();
            proptest::prop_assert!(bytes <= FORMAT_BYTES_MAX);
            for (_, _, text) in &edits {
                proptest::prop_assert!(
                    !text.chars().any(|c| c.is_control() && c != '\t' && c != '\n')
                );
            }
        }
    }
}
