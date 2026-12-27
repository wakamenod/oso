//! Tests of the requests an agent makes of oso: a permission, a form, and those that are
//! refused or withdrawn (ADR 0341).
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use serde_json::{Value, json};

use super::{PUBLISHED, RECORDED, lines, read, text, wrote};
use crate::sessions::driver::acp::ask::{AnswerKind, Ask};
use crate::sessions::driver::acp::fields::MAX_FIELD;
use crate::sessions::driver::acp::form::{Form, Given, Takes};
use crate::sessions::driver::acp::{Id, Line, MAX_ID, Why, parse, refuse};

fn ask(options: Value) -> Ask {
    let line = read(&json!({
        "id": 9,
        "method": "session/request_permission",
        "params": { "sessionId": "s", "toolCall": { "toolCallId": "c" }, "options": options },
    }));
    match line {
        Line::Ask(ask) => *ask,
        other => panic!("no request: {other:?}"),
    }
}

fn form(properties: Value) -> Line {
    read(&json!({
        "id": 9,
        "method": "elicitation/create",
        "params": {
            "mode": "form",
            "message": "m",
            "requestedSchema": { "type": "object", "properties": properties },
        },
    }))
}

fn forms(fixture: &str) -> Vec<Form> {
    let forms = lines(fixture).into_iter().filter_map(|line| match line {
        Line::Form(form) => Some(*form),
        _ => None,
    });
    forms.collect()
}

#[test]
fn a_request_that_is_not_served_is_refused_by_its_id() {
    let unserved: Vec<_> = (lines(PUBLISHED).into_iter())
        .filter_map(|line| match line {
            Line::Unserved { id, method, why } => Some((id, method, why)),
            _ => None,
        })
        .collect();
    let [(id, method, why)] = &unserved[..] else {
        panic!("{unserved:?}");
    };
    assert_eq!(method, "fs/read_text_file");
    let refused = wrote(&refuse(id, method, *why));
    assert_eq!(
        (&refused["id"], &refused["error"]["code"]),
        (&json!("a-1"), &json!(-32601))
    );

    let bad = read(&json!({ "id": 0, "method": "session/request_permission" }));
    let Line::Unserved { id, method, why } = bad else {
        panic!("served");
    };
    assert_eq!(wrote(&refuse(&id, &method, why))["error"]["code"], -32602);
    for id in [
        json!(null),
        json!(1.5),
        json!(""),
        json!("é"),
        json!("x".repeat(MAX_ID + 1)),
    ] {
        // One that would be served is not either: whose an allow would be could not be told.
        for method in ["m", "session/request_permission", "elicitation/create"] {
            let line = read(&json!({ "id": id, "method": method, "params": {
                "sessionId": "s",
                "toolCall": { "toolCallId": "c" },
                "options": [{ "optionId": "once", "kind": "allow_once", "name": "Once" }],
                "mode": "form",
                "requestedSchema": {},
            }}));
            let Line::Unserved { id, method, why } = line else {
                panic!("served: {line:?}");
            };
            assert_eq!((&id, why), (&Id::Null, Why::Id));
            let refused = wrote(&refuse(&id, &method, why));
            assert_eq!(refused.get("id"), Some(&Value::Null));
            assert_eq!(refused["error"]["code"], -32600);
        }
    }
}

#[test]
fn a_permission_is_answered_once_and_never_always() {
    let asks: Vec<_> = (lines(RECORDED).into_iter())
        .filter_map(|line| match line {
            Line::Ask(ask) => Some(*ask),
            _ => None,
        })
        .collect();
    let first = &asks[0];
    assert_eq!(first.call.title, Some(text("echo hi > made.txt")));
    let kinds: Vec<_> = first
        .answers
        .read
        .iter()
        .map(|answer| &answer.kind)
        .collect();
    let all = [
        &AnswerKind::AllowOnce,
        &AnswerKind::AllowAlways,
        &AnswerKind::RejectOnce,
    ];
    assert_eq!(kinds, all);
    let allowed = wrote(&first.allow().unwrap());
    let selected = |id: &str| json!({ "outcome": { "outcome": "selected", "optionId": id } });
    assert_eq!(
        (&allowed["id"], &allowed["result"]),
        (&json!(2), &selected("once"))
    );
    assert_eq!(wrote(&first.reject())["result"], selected("reject"));
    let cancelled = json!({ "outcome": { "outcome": "cancelled" } });
    assert_eq!(wrote(&first.cancelled())["result"], cancelled);

    let once = json!({ "optionId": "o", "kind": "allow_once" });
    let always = |id: &str| json!({ "optionId": id, "kind": "allow_always" });
    assert_eq!(ask(json!([always("a")])).allow(), None);
    assert!(ask(json!([once, always("a")])).allow().is_some());
    // The id could mean either, or that of one that could not be read.
    assert_eq!(ask(json!([once, always("o")])).allow(), None);
    assert_eq!(ask(json!([once, {}])).allow(), None);
    assert_eq!(wrote(&ask(json!([])).reject())["result"], cancelled);
}

#[test]
fn a_form_is_read_whole_and_answered_by_its_keys() {
    let form = &forms(RECORDED)[0];
    assert_eq!(form.call.as_deref(), Some("call_4"));
    let fields = form.fields.as_ref().unwrap();
    let keys: Vec<_> = fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["q0", "q0_custom"]);
    assert!(matches!(&fields[0].takes, Takes::One(choices) if choices.len() == 2));
    assert_eq!(fields[1].takes, Takes::Text { format: None });
    let given = [("q0", "A"), ("other", "B")]
        .map(|(key, value)| (key.to_owned(), Given::Text(value.to_owned())));
    let accepted = json!({ "action": "accept", "content": { "q0": "A" } });
    assert_eq!(wrote(&form.accept(&given))["result"], accepted);
    assert_eq!(
        wrote(&form.decline())["result"],
        json!({ "action": "decline" })
    );
    assert_eq!(
        wrote(&form.cancel())["result"],
        json!({ "action": "cancel" })
    );

    let form = &forms(PUBLISHED)[0];
    let fields = form.fields.as_ref().unwrap();
    let required: Vec<_> = fields.iter().map(|field| field.required).collect();
    assert_eq!(required, [true, false, false, true, false, false]);
    assert!(matches!(
        &fields[0].takes,
        Takes::Many {
            least: Some(1),
            most: None,
            ..
        }
    ));
    let format = Some("email".to_owned());
    assert_eq!(fields[4].takes, Takes::Text { format });
    assert!(matches!(&fields[5].takes, Takes::One(choices) if choices[0].value == "é"));
    let given = [
        ("many", Given::Many(vec!["x y".to_owned()])),
        ("count", Given::Integer(-1)),
        ("share", Given::Number(f64::NAN)),
        ("sure", Given::Flag(true)),
    ]
    .map(|(key, given)| (key.to_owned(), given));
    let content = json!({ "many": ["x y"], "count": -1, "sure": true });
    assert_eq!(wrote(&form.accept(&given))["result"]["content"], content);
    let half = [("share".to_owned(), Given::Number(0.5))];
    assert_eq!(
        wrote(&form.accept(&half))["result"]["content"],
        json!({ "share": 0.5 })
    );
}

#[test]
fn a_form_with_a_field_that_cannot_be_read_has_none_and_can_be_declined() {
    let fields = |line| match line {
        Line::Form(form) => form.fields,
        line => panic!("{line:?}"),
    };
    assert_eq!(fields(form(json!({}))), Some(Vec::new()));
    let long = "x".repeat(MAX_FIELD + 1);
    for field in [
        json!(1),
        json!({ "type": "later" }),
        json!({ "type": "array", "items": { "type": "string" } }),
        json!({ "type": "string", "oneOf": [{ "title": "no value" }] }),
        json!({ "type": "string", "enum": [1] }),
        json!({ "type": "string", "enum": [long] }),
    ] {
        let line = form(json!({ "a": { "type": "boolean" }, "b": field }));
        assert_eq!(fields(line), None, "{field}");
    }
    let address = json!({ "mode": "url", "url": "https://example.com", "message": "m" });
    let line = read(&json!({ "id": 1, "method": "elicitation/create", "params": address }));
    assert!(matches!(line, Line::Unserved { .. }));
}

#[test]
fn a_withdrawn_request_is_named() {
    let withdrawn = Line::Withdrawn(Id::Number(5));
    assert!(lines(RECORDED).contains(&withdrawn));
    let line = read(&json!({ "method": "$/cancel_request", "params": {} }));
    assert!(matches!(line, Line::Other { .. }));
}

#[test]
fn a_forms_fields_keep_their_order() {
    let keys = ["q2", "q10", "a \"}: b", "q1"];
    let fields: Vec<_> = (keys.iter())
        .map(|key| {
            format!(
                r#"{} : {{"type":"string","enum":["q1","\":"]}}"#,
                json!(key)
            )
        })
        .collect();
    let line = format!(
        r#"{{"id":1,"method":"elicitation/create","params":{{"mode":"form","x":[{{"properties":{{"q1":1}}}}],"requestedSchema":{{"properties":{{{}}}}}}}}}"#,
        fields.join(",")
    );
    let Line::Form(form) = parse(line.as_bytes()) else {
        panic!("no form");
    };
    let read: Vec<_> = form
        .fields
        .iter()
        .flatten()
        .map(|field| &field.key)
        .collect();
    assert_eq!(read, keys);
}
