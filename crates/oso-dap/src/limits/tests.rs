//! What is shown of an adapter's text: at its bound, past it, and for any text. Also any JSON,
//! for the other modules' fuzz tests.
//!
//! Must not depend on: a process or a real adapter.

use proptest::prelude::*;
use serde_json::Value;

use super::*;

#[test]
fn text_is_one_line_with_what_no_eye_sees_written_out() {
    assert_eq!(shown("a\tb\r\nc", 99), "a\\tb\\r\\nc");
    assert_eq!(
        shown("\u{1b}[31m\u{202e}x\0", 99),
        "\\u{1b}[31m\\u{202e}x\\u{0}"
    );
    assert_eq!(shown("héllo \"wörld\" \\", 99), "héllo \"wörld\" \\");
}

#[test]
fn text_past_its_bound_says_that_it_was_cut() {
    assert_eq!(shown("abcdef", 6), "abcdef");
    assert_eq!(shown("abcdefg", 6), "abc…");
    assert_eq!(shown("ééé", 6), "ééé");
    assert_eq!(shown("éééa", 6), "é…");
    // What is written out is not cut in two.
    assert_eq!(shown("a\u{202e}bcd", 9), "a…");
    assert_eq!(shown("abc", 2), "", "no room for the mark");
}

/// Any JSON, often with the names the protocol uses.
pub(crate) fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        "\\PC{0,12}".prop_map(Value::from),
        prop::sample::select(vec![
            "response", "event", "request", "stopped", "output", "/a/b", "{x}"
        ])
        .prop_map(Value::from),
    ];
    let name = prop::sample::select(vec![
        "type",
        "seq",
        "request_seq",
        "success",
        "message",
        "command",
        "event",
        "body",
        "error",
        "format",
        "variables",
        "breakpoints",
        "threads",
        "stackFrames",
        "scopes",
        "id",
        "name",
        "line",
        "source",
        "path",
        "sourceReference",
        "variablesReference",
        "value",
        "reason",
        "threadId",
        "verified",
        "breakpoint",
        "capabilities",
        "totalFrames",
        "systemProcessId",
    ]);
    leaf.prop_recursive(5, 60, 8, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::hash_map(name.clone().prop_map(str::to_owned), inner, 0..8)
                .prop_map(|fields| Value::Object(fields.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn fuzz(text in any::<String>(), max in 0usize..40) {
        let line = shown(&text, max);
        prop_assert!(line.len() <= max);
        prop_assert!(!line.chars().any(|c| c.is_control() || is_invisible(c)));
        let plain = text.chars().all(|c| !c.is_control() && !is_invisible(c));
        if plain && text.len() <= max {
            prop_assert_eq!(line, text);
        }
    }
}
