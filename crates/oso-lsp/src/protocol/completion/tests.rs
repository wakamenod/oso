//! Tests of reading a completion answer (ADR 0138, step 9): its two shapes, the order by
//! `sortText`, the bounds, the edit's range of either kind, and snippets as plain text.
//!
//! Must not depend on: `server`, threads or processes.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::limits::{ADDITIONAL_EDITS_BYTES_MAX, ADDITIONAL_EDITS_MAX};

#[test]
fn a_list_or_an_array_is_read_in_the_order_of_its_sort_text() {
    let answer = json!({"isIncomplete": true, "items": [
        {"label": "zeta", "sortText": "1", "kind": 3, "detail": "fn zeta()"},
        {"label": "alpha", "sortText": "2", "filterText": "al"},
        {"label": "beta"},
    ]});
    let completed = completed(&answer, false);
    assert!(completed.incomplete);
    let labels: Vec<_> = completed
        .items
        .iter()
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(labels, ["zeta", "alpha", "beta"]);
    assert_eq!(completed.items[0].kind, Some(3));
    assert_eq!(completed.items[0].detail, "fn zeta()");
    assert_eq!(completed.items[1].filter.as_deref(), Some("al"));
    assert_eq!(
        completed.items[2].text, "beta",
        "the label, with nothing else to insert"
    );
    let array = completed_of(json!([{"label": "x", "insertText": "x()"}]));
    assert!(!array.incomplete);
    assert_eq!(array.items[0].text, "x()");
    assert_eq!(completed_of(json!(null)), CompletionList::default());
}

fn completed_of(value: serde_json::Value) -> CompletionList {
    completed(&value, false)
}

#[test]
fn an_edit_is_read_by_its_range_or_its_insert_range() {
    let range = json!({"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 6}});
    let answer = json!([
        {"label": "a", "textEdit": {"range": range, "newText": "apple"}},
        {"label": "b", "textEdit": {"insert": range, "replace": range, "newText": "banana"}},
        {"label": "c", "textEdit": {"newText": "lost"}},
    ]);
    let completed = completed(&answer, false);
    let at = Some((Position::new(1, 4), Position::new(1, 6)));
    assert_eq!(completed.items.len(), 2, "an edit with no range is dropped");
    assert_eq!(
        (completed.items[0].range, completed.items[0].text.as_str()),
        (at, "apple")
    );
    assert_eq!(
        (completed.items[1].range, completed.items[1].text.as_str()),
        (at, "banana")
    );
    assert_eq!(completed.left, 1);
}

#[test]
fn bounds_cut_what_shows_and_drop_what_would_insert_too_much() {
    let long = "é".repeat(LABEL_BYTES_MAX);
    let big = "x".repeat(INSERT_TEXT_BYTES_MAX + 1);
    let mut items = vec![
        json!({"label": long, "detail": long}),
        json!({"label": "big", "insertText": big}),
    ];
    items.extend((0..COMPLETION_ITEMS_MAX + 5).map(|n| json!({"label": format!("n{n}")})));
    let completed = completed(&json!(items), false);
    assert!(completed.items[0].label.len() <= LABEL_BYTES_MAX);
    assert!(completed.items.iter().all(|item| item.label != "big"));
    assert_eq!(completed.items.len(), COMPLETION_ITEMS_MAX - 1);
    assert_eq!(completed.left, 8, "7 past the bound and the one too big");
}

#[test]
fn a_snippet_is_read_as_plain_text() {
    let answer = json!([{"label": "f", "insertText": "f(${1:x})", "insertTextFormat": 2}]);
    assert_eq!(completed(&answer, false).items[0].text, "f(x)");
}

#[test]
fn the_request_asks_as_the_person_invoked_it() {
    let params = completion_params("file:///a.rs", Position::new(2, 5), Invoked::Invoked);
    assert_eq!(params["context"]["triggerKind"], 1);
    let typed = completion_params("file:///a.rs", Position::new(2, 5), Invoked::Character('.'));
    assert_eq!(
        typed["context"],
        json!({"triggerKind": 2, "triggerCharacter": "."})
    );
    let again = completion_params("file:///a.rs", Position::new(2, 5), Invoked::Incomplete);
    assert_eq!(again["context"]["triggerKind"], 3);
    assert_eq!(params["position"]["character"], 5);
    assert_eq!(kind_name(22), "struct");
    assert_eq!(kind_name(99), "");
}

#[test]
fn a_range_is_kept_only_on_the_asked_line_and_around_the_asked_place() {
    let at = Position::new(4, 6);
    let offered = |start: (u32, u32), end: (u32, u32)| Offered {
        label: "x".into(),
        kind: None,
        detail: String::new(),
        filter: None,
        range: Some((Position::new(start.0, start.1), Position::new(end.0, end.1))),
        text: "x".into(),
        stops: Vec::new(),
        choices: Vec::new(),
        as_is: true,
        extra: Vec::new(),
    };
    assert!(offered((4, 2), (4, 6)).range_around(at).is_some());
    assert!(offered((4, 6), (4, 9)).range_around(at).is_some());
    assert!(
        offered((0, 0), (4, 6)).range_around(at).is_none(),
        "from another line"
    );
    assert!(
        offered((4, 2), (9, 0)).range_around(at).is_none(),
        "to another line"
    );
    assert!(
        offered((4, 7), (4, 9)).range_around(at).is_none(),
        "past the place"
    );
    assert!(
        offered((4, 0), (4, 3)).range_around(at).is_none(),
        "before it"
    );
}

#[test]
fn a_server_told_of_snippets_has_its_stops_kept_and_its_lines_indented() {
    let answer = json!([
        {"label": "add", "kind": 2, "sortText": "1", "insertTextFormat": 2, "insertText": "add(${1:int a})"},
        {"label": "for", "kind": 15, "sortText": "2", "insertTextFormat": 2, "insertText": "for ($1) {\n$0\n}"},
        {"label": "word", "kind": 15, "sortText": "3", "insertText": "$1"},
        {"label": "z", "insertTextMode": 1, "insertText": "a\n  b"},
    ]);
    let told = completed(&answer, true);
    let texts: Vec<_> = told.items.iter().map(|item| item.text.as_str()).collect();
    assert_eq!(texts, ["add(int a)", "for () {\n\n}", "$1", "a\n  b"]);
    assert_eq!(told.items[0].stops.concat(), [4..9, 10..10]);
    assert_eq!(told.items[1].stops.concat(), [5..5, 9..9]);
    assert!(told.items[2].stops.is_empty(), "no snippet");
    let as_is: Vec<_> = told.items.iter().map(|item| item.as_is).collect();
    assert_eq!(as_is, [false, false, false, true], "only one that says so");
    assert_eq!((told.at, told.left), (vec![0, 1, 2, 3], 0));
    // Any other goes in as text, as before.
    let other = completed(&answer, false);
    let texts: Vec<_> = other.items.iter().map(|item| item.text.as_str()).collect();
    assert_eq!(texts, ["add(int a)", "for () {\n\n}", "$1", "a\n  b"]);
    assert!((other.items.iter()).all(|item| item.stops.is_empty() && item.as_is));
}

/// As jdtls gives it. An item matched by an argument's name would be found by a word that is not its own.
#[test]
fn a_snippet_given_to_match_by_is_matched_by_the_name_before_its_opener() {
    let item = |filter: &str, text: &str, format: u8| json!({"label": "x", "filterText": filter, "insertText": text, "insertTextFormat": format});
    let call = "add(${1:price}, ${2:count})";
    for (item, by) in [
        (item(call, call, 2), "add"),
        (item("clear();", "clear();", 2), "clear"),
        (item("total", "total", 2), "total"),
        (item("List<${1:T}>", "List<${1:T}>", 2), "List"),
        // Nothing before the opener, a text of its own, and no snippet: as they are.
        (item("(${1:x})", "(${1:x})", 2), "(${1:x})"),
        (item("add(int)", call, 2), "add(int)"),
        (item("f(x)", "f(x)", 1), "f(x)"),
    ] {
        let read = completed(&json!([item]), true);
        assert_eq!(read.items[0].filter.as_deref(), Some(by), "{item}");
    }
}

#[test]
fn past_the_answer_s_bound_a_snippet_goes_in_with_no_stops() {
    // 100 places each, with its end.
    let one = "$1".repeat(99);
    let count = SNIPPET_PLACES_KEPT_MAX / 100;
    let items: Vec<Value> = (0..=count)
        .map(|at| json!({"label": format!("{at:04}"), "insertTextFormat": 2, "insertText": one}))
        .collect();
    let completed = completed(&json!(items), true);
    let kept = |item: &Offered| !item.stops.is_empty();
    assert!(completed.items[..count].iter().all(kept), "at the bound");
    assert!(!kept(&completed.items[count]), "past it");
}

#[test]
fn an_item_that_would_insert_a_control_character_is_dropped() {
    let answer = json!([
        {"label": "a", "insertText": "a\u{1b}[2J"},
        {"label": "b", "insertText": "b\rc"},
        {"label": "c", "insertText": "c\n\td"},
    ]);
    let completed = completed(&answer, false);
    let labels: Vec<_> = completed
        .items
        .iter()
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(labels, ["c"]);
}

#[test]
fn each_field_is_kept_to_its_bound() {
    let sort = "s".repeat(SORT_TEXT_BYTES_MAX + 10);
    let detail = "d".repeat(DETAIL_BYTES_MAX + 10);
    let filter = "f".repeat(LABEL_BYTES_MAX + 10);
    let text = "t".repeat(INSERT_TEXT_BYTES_MAX);
    let answer = json!([{"label": "x", "sortText": sort, "detail": detail, "filterText": filter, "insertText": text}]);
    let item = &completed(&answer, false).items[0];
    assert_eq!(item.detail.len(), DETAIL_BYTES_MAX);
    assert_eq!(item.filter.as_ref().map(String::len), Some(LABEL_BYTES_MAX));
    assert_eq!(item.text.len(), INSERT_TEXT_BYTES_MAX, "kept at its bound");
}

fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        ".{0,12}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 64, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::hash_map(
                prop_oneof![
                    Just("items".to_owned()),
                    Just("isIncomplete".to_owned()),
                    Just("label".to_owned()),
                    Just("kind".to_owned()),
                    Just("detail".to_owned()),
                    Just("filterText".to_owned()),
                    Just("sortText".to_owned()),
                    Just("textEdit".to_owned()),
                    Just("insertText".to_owned()),
                    Just("insertTextFormat".to_owned()),
                    Just("range".to_owned()),
                    Just("insert".to_owned()),
                    Just("newText".to_owned()),
                    Just("start".to_owned()),
                    Just("line".to_owned()),
                    Just("character".to_owned()),
                    Just("additionalTextEdits".to_owned()),
                    Just("capabilities".to_owned()),
                    Just("completionProvider".to_owned()),
                    Just("triggerCharacters".to_owned()),
                    Just("resolveProvider".to_owned()),
                ],
                inner,
                0..6,
            )
            .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

proptest! {
    /// Any JSON reads within the bounds and without a panic.
    #[test]
    fn fuzz(result in any_json(), snippets in any::<bool>()) {
        let completed = completed(&result, snippets);
        prop_assert!(completed.items.len() <= COMPLETION_ITEMS_MAX);
        for item in &completed.items {
            prop_assert!(item.label.len() <= LABEL_BYTES_MAX);
            prop_assert!(item.detail.len() <= DETAIL_BYTES_MAX);
            prop_assert!(item.text.len() <= INSERT_TEXT_BYTES_MAX);
            prop_assert!(item.extra.len() <= ADDITIONAL_EDITS_MAX);
        }
        prop_assert!(completed.at.len() == completed.items.len());
        let extra = resolved(&result);
        prop_assert!(extra.len() <= ADDITIONAL_EDITS_MAX);
        prop_assert!(extra.iter().map(|(_, _, text)| text.len()).sum::<usize>() <= ADDITIONAL_EDITS_BYTES_MAX);
        let read = completing(&result);
        prop_assert!(read.triggers.len() <= TRIGGERS_MAX);
        prop_assert!(read.triggers.iter().all(|c| !c.is_control() && !c.is_whitespace()));
    }
}

#[test]
fn the_server_s_trigger_characters_and_resolve_are_read() {
    let result = json!({"capabilities": {"completionProvider": {
        "triggerCharacters": [".", ":", "::", " ", "\u{7}"],
        "resolveProvider": true,
    }}});
    let read = completing(&result);
    assert_eq!(read.triggers, ['.', ':'], "one printable character each");
    assert!(read.resolves);
    assert_eq!(
        completing(&json!({"capabilities": {}})),
        Completing::default()
    );
}

#[test]
fn extra_edits_are_read_within_their_bounds_or_not_at_all() {
    let edit = |line: u32, text: &str| json!({"range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 0}}, "newText": text});
    let answer = json!([{"label": "x", "additionalTextEdits": [edit(0, "use a::x;\n")]}]);
    let item = &completed(&answer, false).items[0];
    assert_eq!(
        item.extra,
        [(
            Position::new(0, 0),
            Position::new(0, 0),
            "use a::x;\n".to_owned()
        )]
    );
    let many: Vec<_> = (0..=ADDITIONAL_EDITS_MAX as u32)
        .map(|line| edit(line, "a"))
        .collect();
    assert!(
        extra_edits(Some(&json!(many))).is_empty(),
        "past the most edits"
    );
    let big = "a".repeat(ADDITIONAL_EDITS_BYTES_MAX + 1);
    assert!(
        extra_edits(Some(&json!([edit(0, &big)]))).is_empty(),
        "past the most bytes"
    );
    assert!(
        extra_edits(Some(&json!([edit(0, "a\u{1b}")]))).is_empty(),
        "a control character"
    );
    let resolved_item = json!({"label": "x", "additionalTextEdits": [edit(2, "b")]});
    assert_eq!(resolved(&resolved_item).len(), 1);
}

#[test]
fn the_items_are_taken_out_of_the_answer_as_the_server_gave_them() {
    let answer = json!({"items": [{"label": "b", "data": 2}, {"label": "a", "data": 1}]});
    let list = completed(&answer, false);
    assert_eq!(list.at, [1, 0], "sorted by label");
    let taken = take_items(answer, &list.at);
    assert_eq!(taken[0]["data"], 1);
    assert_eq!(taken[1]["data"], 2);
}
