//! Tests of inlay hints as plain values (ADR 0369): what `initialize` says of them, what a
//! `textDocument/inlayHint` sends, and which hints of an answer are kept, at each bound and past
//! it, with their labels cut and cleaned.
//!
//! Must not depend on: `server`, threads or processes.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// A type's hint at `line` and `character`.
fn hint(line: u32, character: u32, label: impl Into<Value>) -> Value {
    json!({
        "position": {"line": line, "character": character},
        "label": label.into(),
        "kind": 1,
    })
}

/// The hints of `answer` in lines `from` up to but not `to`.
fn in_lines(answer: &Value, from: u32, to: u32) -> Vec<Given> {
    given(answer, (Position::new(from, 0), Position::new(to, 0))).unwrap()
}

fn texts(given: &[Given]) -> Vec<&str> {
    given.iter().map(|hint| hint.text.as_str()).collect()
}

/// What the one label `label` is shown as.
fn one(label: impl Into<Value>) -> Option<String> {
    let mut given = in_lines(&json!([hint(0, 0, label)]), 0, 1);
    assert!(given.len() <= 1);
    given.pop().map(|hint| hint.text)
}

#[test]
fn a_server_gives_hints_if_it_says_so_by_true_or_by_options() {
    let of =
        |provider: Value| hinting(&json!({"capabilities": {"inlayHintProvider": provider}})).offers;
    assert!(of(json!(true)));
    assert!(of(json!({})), "gopls's");
    assert!(of(json!({"resolveProvider": true})));
    assert!(!of(json!(false)));
    assert!(!of(json!("yes")));
    assert!(!of(json!(null)));
    assert!(!hinting(&json!({"capabilities": {}})).offers);
    assert!(!hinting(&json!(null)).offers);
}

#[test]
fn an_ask_names_the_document_and_the_range() {
    assert_eq!(
        hint_params("file:///a.rs", Position::new(3, 0), Position::new(9, 2)),
        json!({
            "textDocument": {"uri": "file:///a.rs"},
            "range": {
                "start": {"line": 3, "character": 0},
                "end": {"line": 9, "character": 2},
            },
        })
    );
}

#[test]
fn no_hints_and_a_wrong_answer_are_told_apart() {
    assert!(in_lines(&json!(null), 0, 9).is_empty());
    assert!(in_lines(&json!([]), 0, 9).is_empty());
    let range = (Position::new(0, 0), Position::new(9, 0));
    for wrong in [json!({}), json!("a"), json!(1), json!(false)] {
        assert!(given(&wrong, range).is_err(), "{wrong}");
    }
}

/// The shapes the servers tried gave: a string or parts, padded or not, with a kind or none.
#[test]
fn types_and_parameters_are_kept_and_no_other_kind() {
    let place = |character: u32| json!({"line": 0, "character": character});
    let answer = json!([
        // rust-analyzer's, in parts, with its own blank.
        {
            "position": place(5),
            "kind": 1,
            "paddingLeft": false,
            "paddingRight": false,
            "label": [
                {"value": ": "},
                {"value": "Vec", "location": {"uri": "file:///v.rs"}},
                {"value": "<i32>"},
            ],
        },
        // gopls's and TypeScript's, padded.
        {"position": place(7), "kind": 1, "paddingLeft": true, "label": "[]int"},
        {
            "position": place(9),
            "kind": 2,
            "paddingRight": true,
            "label": [{"value": "path:"}],
            "tooltip": "t",
            "textEdits": [{"newText": "x"}],
            "data": 1,
        },
        // clangd's label of an array's place has no kind.
        {"position": place(11), "label": "[0]="},
        {"position": place(13), "kind": 3, "label": "later"},
        {"position": place(15), "kind": "1", "label": "wrong"},
    ]);
    let given = in_lines(&answer, 0, 1);
    assert_eq!(texts(&given), [": Vec<i32>", " []int", "path: "]);
    assert_eq!(given[1].at, Position::new(0, 7));
}

/// A server may answer about the whole file, as gopls does.
#[test]
fn the_lines_asked_about_are_kept_before_the_count() {
    let whole: Vec<Value> = (0..5000)
        .map(|line| hint(line, 1, line.to_string()))
        .collect();
    let end = in_lines(&whole.into(), 4990, 4993);
    assert_eq!(texts(&end), ["4990", "4991", "4992"]);
}

#[test]
fn an_end_inside_a_line_takes_the_line_in() {
    let answer = json!([hint(1, 9, "a"), hint(2, 9, "b"), hint(3, 9, "c")]);
    let of = |end| texts(&given(&answer, (Position::new(2, 0), end)).unwrap()).join(" ");
    assert_eq!(of(Position::new(2, 0)), "b", "an empty range is its line");
    assert_eq!(of(Position::new(2, 4)), "b", "past the end's column too");
    assert_eq!(of(Position::new(3, 0)), "b");
    assert_eq!(of(Position::new(3, 1)), "b c");
    assert_eq!(of(Position::new(u32::MAX, u32::MAX)), "b c");
}

#[test]
fn the_first_of_too_many_are_kept_in_the_servers_order() {
    let mut many: Vec<Value> = vec![hint(0, 0, "{unknown}"); 10];
    many.extend((0..=2000u32).rev().map(|at| hint(0, at, at.to_string())));
    let given = in_lines(&many.into(), 0, 1);
    assert_eq!(given.len(), HINTS_MAX);
    assert_eq!(given[0].text, "2000", "not sorted here");
    assert_eq!(
        given[HINTS_MAX - 1].text,
        "1",
        "one left out does not count"
    );
}

#[test]
fn a_hint_with_no_place_or_no_label_is_left_out() {
    let answer = json!([
        {"kind": 1, "label": "a"},
        {"kind": 1, "label": "a", "position": {"line": 0}},
        {"kind": 1, "label": "a", "position": {"line": 0, "character": -1}},
        {"kind": 1, "label": "a", "position": {"line": 0, "character": 1.5}},
        {"kind": 1, "position": {"line": 0, "character": 1}},
        {"kind": 1, "label": 4, "position": {"line": 0, "character": 1}},
        {"kind": 1, "label": [], "position": {"line": 0, "character": 1}},
        {"kind": 1, "label": [{"text": "a"}], "position": {"line": 0, "character": 1}},
        null,
        hint(0, 1, "kept"),
    ]);
    assert_eq!(texts(&in_lines(&answer, 0, 1)), ["kept"]);
}

#[test]
fn a_label_that_says_nothing_is_left_out() {
    assert_eq!(one(": {unknown}"), None);
    assert_eq!(one(json!([{"value": ": {unk"}, {"value": "nown}"}])), None);
    assert_eq!(one(""), None);
    assert_eq!(one(" \t\n"), None);
    assert_eq!(one("\u{200b}\u{202e}"), None);
}

#[test]
fn a_label_is_one_line_of_visible_text() {
    assert_eq!(one("a\nb\tc\r\u{7f}\u{85}d").unwrap(), "a b c   d");
    assert_eq!(one("a\u{2028}b\u{2029}c").unwrap(), "a b c");
    // Bidirectional controls, a zero-width space and a soft hyphen.
    assert_eq!(one("a\u{202e}b\u{2066}c\u{200b}d\u{ad}e").unwrap(), "abcde");
}

#[test]
fn a_long_label_is_cut_in_cells() {
    let cells = |text: &str| -> usize { Clusters::new(text).map(|(_, _, _, cells)| cells).sum() };
    let most = "a".repeat(HINT_CELLS_MAX);
    assert_eq!(one(most.clone()).unwrap(), most);
    let cut = one("a".repeat(HINT_CELLS_MAX + 1)).unwrap();
    assert_eq!(cut, format!("{}…", "a".repeat(HINT_CELLS_MAX - 1)));
    // Two cells each: fifteen fit, and a cut one leaves a cell over.
    assert_eq!(one("型".repeat(15)).unwrap(), "型".repeat(15));
    let wide = one("型".repeat(16)).unwrap();
    assert_eq!(wide, format!("{}…", "型".repeat(14)));
    assert_eq!(cells(&wide), HINT_CELLS_MAX - 1);
    // The blanks are beside the cut label.
    let answer = json!([{
        "position": {"line": 0, "character": 0}, "kind": 1, "label": "a".repeat(99),
        "paddingLeft": true, "paddingRight": true,
    }]);
    let padded = in_lines(&answer, 0, 1).remove(0).text;
    assert_eq!(padded, format!(" {cut} "));
}

/// Many combining marks are many bytes in few cells.
#[test]
fn a_label_of_many_bytes_is_cut_to_what_the_display_takes() {
    let marks = format!("e{}", "\u{301}".repeat(12));
    let answer = json!([{
        "position": {"line": 0, "character": 0}, "kind": 1, "label": marks.repeat(20),
        "paddingLeft": true, "paddingRight": true,
    }]);
    let text = in_lines(&answer, 0, 1).remove(0).text;
    assert!(text.len() <= MAX_HINT_BYTES, "{}", text.len());
    assert!(text.ends_with("… "));
}

#[test]
fn only_the_first_parts_and_bytes_of_a_label_are_read() {
    let parts = |count: usize| Value::from(vec![json!({"value": "a"}); count]);
    assert_eq!(one(parts(16)).unwrap().len(), 16);
    assert_eq!(one(parts(17)).unwrap().len(), 16);
    // Past the bytes read, `{unknown}` is not seen, and is cut from what shows.
    let far = json!([{"value": "é".repeat(LABEL_BYTES_MAX)}, {"value": "{unknown}"}]);
    assert!(one(far).unwrap().ends_with('…'));
}

#[test]
fn no_label_is_printed() {
    let given = in_lines(&json!([hint(0, 3, "Secret")]), 0, 1);
    let printed = format!("{given:?}");
    assert!(!printed.contains("Secret"), "{printed}");
}

/// JSON with the names an answer has.
fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        (0..4i64).prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        ".{0,40}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 64, 6, |inner| {
        let names = [
            "position",
            "line",
            "character",
            "label",
            "value",
            "kind",
            "paddingLeft",
            "paddingRight",
            "capabilities",
            "inlayHintProvider",
        ];
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::hash_map(
                prop::sample::select(names.to_vec()).prop_map(str::to_owned),
                inner,
                0..6,
            )
            .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

/// A hint that reads, but for what `label` is.
fn any_hint() -> impl Strategy<Value = Value> {
    let label = prop_oneof![
        any::<String>().prop_map(Value::from),
        "[a型\u{301}\u{200d}\u{202e}\n ]{0,90}".prop_map(Value::from),
        prop::collection::vec(any::<String>(), 0..20).prop_map(|parts| {
            Value::from_iter(parts.into_iter().map(|part| json!({"value": part})))
        }),
        any_json(),
    ];
    (0..9u32, 0..9u32, 0..4, label, any::<bool>(), any::<bool>()).prop_map(
        |(line, character, kind, label, left, right)| {
            json!({
                "position": {"line": line, "character": character}, "kind": kind,
                "label": label, "paddingLeft": left, "paddingRight": right,
            })
        },
    )
}

proptest! {
    #[test]
    fn any_answer_reads_or_is_refused(value in any_json()) {
        let range = (Position::new(0, 0), Position::new(3, 0));
        let _ = hinting(&value);
        let _ = given(&value, range);
        let _ = given(&json!([value]), range);
    }

    #[test]
    fn what_is_kept_is_in_the_lines_and_the_bounds(
        hints in prop::collection::vec(any_hint(), 0..12), from in 0..9u32, lines in 1..5u32,
    ) {
        for hint in in_lines(&hints.into(), from, from + lines) {
            prop_assert!((from..from + lines).contains(&hint.at.line));
            prop_assert!(!hint.text.trim().is_empty());
            prop_assert!(hint.text.len() <= MAX_HINT_BYTES);
            prop_assert!(!hint.text.chars().any(|c| c.is_control() || is_invisible(c)));
            let cells: usize = Clusters::new(&hint.text).map(|(_, _, _, cells)| cells).sum();
            prop_assert!(cells <= HINT_CELLS_MAX + 2, "{cells}");
        }
    }
}
