//! Tests of pull diagnostics as plain values: what `initialize` says of them, a pull's
//! parameters, a full and an unchanged answer read within the bounds, a cancel that asks for a
//! retry, and a fuzz target over any JSON.
//!
//! Must not depend on: `server`, threads or processes.

use oso_core::diagnostic::Severity;
use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::limits::{DIAGNOSTICS_MAX, RESULT_ID_BYTES_MAX};

/// An answer read with nothing left out.
fn read(result: &Value) -> Option<Pulled> {
    pulled(result, &[])
}

fn item(severity: i64) -> Value {
    json!({
        "range": {"start": {"line": 0, "character": 1}, "end": {"line": 0, "character": 2}},
        "severity": severity,
        "message": "m",
    })
}

#[test]
fn initialize_says_whether_and_how_a_server_answers_pulls() {
    let of = |provider: Value| pulling(&json!({"capabilities": {"diagnosticProvider": provider}}));
    assert_eq!(pulling(&json!({"capabilities": {}})), Pulling::default());
    assert_eq!(pulling(&json!({})), Pulling::default());
    assert_eq!(
        of(json!({"interFileDependencies": false, "workspaceDiagnostics": false})),
        Pulling {
            offers: true,
            inter_file: false,
            identifier: None,
        }
    );
    assert_eq!(
        of(json!({"interFileDependencies": true, "identifier": "rubocop", "id": "x"})),
        Pulling {
            offers: true,
            inter_file: true,
            identifier: Some("rubocop".into()),
        }
    );
    assert_eq!(of(json!(true)), Pulling::default(), "no bare boolean");
    assert_eq!(
        of(json!({"identifier": "i".repeat(RESULT_ID_BYTES_MAX + 1)})).identifier,
        None,
        "a long identifier is no identifier oso can give back"
    );
}

#[test]
fn a_pull_names_the_document_its_identifier_and_the_last_result() {
    assert_eq!(
        diagnostic_params("file:///w/a.rb", None, None),
        json!({"textDocument": {"uri": "file:///w/a.rb"}})
    );
    assert_eq!(
        diagnostic_params("file:///w/a.rb", Some("rubocop"), Some("7")),
        json!({
            "textDocument": {"uri": "file:///w/a.rb"},
            "identifier": "rubocop",
            "previousResultId": "7",
        })
    );
}

#[test]
fn a_full_answer_reads_its_result_id_and_items_and_an_unchanged_one_its_result_id() {
    let full = read(&json!({"kind": "full", "resultId": "3", "items": [item(2), item(1)]}));
    let Some(Pulled::Full {
        result_id,
        diagnostics,
    }) = full
    else {
        panic!("a full answer, not {full:?}");
    };
    assert_eq!(result_id.as_deref(), Some("3"));
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].severity, Severity::Warning);
    assert_eq!(
        read(&json!({"kind": "full", "items": []})),
        Some(Pulled::Full {
            result_id: None,
            diagnostics: Vec::new(),
        })
    );
    assert_eq!(
        read(&json!({"kind": "unchanged", "resultId": "3"})),
        Some(Pulled::Unchanged {
            result_id: "3".into()
        })
    );
    assert_eq!(read(&json!({"kind": "unchanged"})), None, "it names none");
    assert_eq!(read(&json!({"kind": "full"})), None, "no items");
    assert_eq!(read(&json!({"kind": "partial", "items": []})), None);
    assert_eq!(read(&Value::Null), None);
}

#[test]
fn a_full_answer_keeps_the_most_severe_within_the_bound() {
    let mut items: Vec<Value> = (0..DIAGNOSTICS_MAX).map(|_| item(3)).collect();
    items.push(item(1));
    let Some(Pulled::Full { diagnostics, .. }) = read(&json!({"kind": "full", "items": items}))
    else {
        panic!("a full answer");
    };
    assert_eq!(diagnostics.len(), DIAGNOSTICS_MAX);
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count(),
        1,
        "the error is kept, an information goes"
    );
}

#[test]
fn a_result_id_past_its_bound_is_none() {
    let at = "r".repeat(RESULT_ID_BYTES_MAX);
    let past = "r".repeat(RESULT_ID_BYTES_MAX + 1);
    let id_of = |id: &str| match read(&json!({"kind": "full", "resultId": id, "items": []})) {
        Some(Pulled::Full { result_id, .. }) => result_id,
        other => panic!("{other:?}"),
    };
    assert_eq!(id_of(&at).as_deref(), Some(at.as_str()));
    assert_eq!(
        id_of(&past),
        None,
        "never cut: a cut one names another result"
    );
    assert_eq!(
        read(&json!({"kind": "unchanged", "resultId": past})),
        None,
        "an unchanged answer with no id oso keeps does not read"
    );
}

#[test]
fn a_cancel_that_asks_for_a_retry_is_told() {
    let error = |error: Value| json!({"jsonrpc": "2.0", "id": 4, "error": error});
    assert!(retriggered(&error(
        json!({"code": -32802, "message": "", "data": {"retriggerRequest": true}})
    )));
    assert!(!retriggered(&error(
        json!({"code": -32802, "message": "", "data": {"retriggerRequest": false}})
    )));
    assert!(!retriggered(&error(json!({"code": -32802, "message": ""}))));
    assert!(!retriggered(&error(
        json!({"code": -32800, "message": "", "data": {"retriggerRequest": true}})
    )));
    assert!(!retriggered(
        &json!({"jsonrpc": "2.0", "id": 4, "result": null})
    ));
}

fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        prop_oneof![Just("full"), Just("unchanged"), Just("x")].prop_map(Value::from),
        ".{0,12}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 64, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::hash_map(
                prop::sample::select(vec![
                    "kind",
                    "resultId",
                    "items",
                    "range",
                    "start",
                    "end",
                    "line",
                    "character",
                    "severity",
                    "capabilities",
                    "diagnosticProvider",
                    "identifier",
                    "interFileDependencies",
                    "error",
                    "code",
                    "data",
                    "retriggerRequest",
                ])
                .prop_map(str::to_owned),
                inner,
                0..6,
            )
            .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn fuzz(value in any_json()) {
        let _ = read(&value);
        let _ = pulling(&value);
        let _ = retriggered(&value);
        let _ = read(&json!({"kind": "full", "items": [value.clone()]}));
        let _ = read(&json!({"kind": "unchanged", "resultId": value}));
    }
}
