//! Messages told apart, refused, and read from any JSON.
//!
//! Must not depend on: a process or a real adapter; messages are written here by hand, some as
//! `lldb-dap` sent them in the trial of 2026-12-28.

use proptest::prelude::*;

use super::*;
use crate::limits::tests::any_json;

fn told(message: Value) -> Incoming {
    classify(message).unwrap_or_else(|why| panic!("{why}"))
}

fn failed(message: Value) -> String {
    match told(message) {
        Incoming::Answer {
            outcome: Outcome::Failed(why),
            ..
        } => why,
        _ => panic!("no failure"),
    }
}

#[test]
fn answers_events_and_requests_are_told_apart() {
    let body = json!({"threads": []});
    let answer = json!({"type": "response", "seq": 0, "request_seq": 7, "success": true, "command": "threads", "body": body});
    assert!(
        told(answer)
            == Incoming::Answer {
                seq: 7,
                outcome: Outcome::Done(body)
            }
    );
    let bare = json!({"type": "response", "seq": 0, "request_seq": 2, "success": true, "command": "launch"});
    assert!(
        told(bare)
            == Incoming::Answer {
                seq: 2,
                outcome: Outcome::Done(Value::Null)
            }
    );
    let event = json!({"type": "event", "seq": 0, "event": "initialized"});
    assert!(
        told(event)
            == Incoming::Event {
                name: "initialized".into(),
                body: Value::Null
            }
    );
    let request = json!({"type": "request", "seq": 4, "command": "runInTerminal", "arguments": {"args": ["rm"]}});
    assert!(
        told(request)
            == Incoming::Request {
                seq: 4,
                command: "runInTerminal".into()
            }
    );
}

#[test]
fn a_message_without_what_it_must_have_is_not_the_protocols() {
    let long = "x".repeat(WORD_BYTES_MAX + 1);
    for wrong in [
        json!([]),
        json!("event"),
        json!({}),
        json!({"type": "notification", "event": "stopped"}),
        json!({"type": "event"}),
        json!({"type": "event", "event": 3}),
        json!({"type": "event", "event": long}),
        json!({"type": "request", "command": "runInTerminal"}),
        json!({"type": "request", "seq": 1}),
        json!({"type": "request", "seq": 1, "command": long}),
        json!({"type": "response", "success": true}),
        json!({"type": "response", "request_seq": 1}),
        json!({"type": "response", "request_seq": 1.5, "success": true}),
        json!({"type": "response", "request_seq": 1, "success": "yes"}),
    ] {
        assert!(classify(wrong.clone()).is_err(), "{wrong}");
    }
    let name = "x".repeat(WORD_BYTES_MAX);
    assert!(classify(json!({"type": "event", "event": name})).is_ok());
}

#[test]
fn a_failure_says_why_in_one_line() {
    let answer = |message: Value, body: Value| json!({"type": "response", "request_seq": 1, "success": false, "message": message, "body": body});
    assert_eq!(
        failed(answer(json!("notStopped"), Value::Null)),
        "notStopped"
    );
    assert_eq!(failed(answer(Value::Null, Value::Null)), "no reason given");
    let error = json!({"error": {"id": 1, "format": "no {what} at\n{where} {else}", "variables": {"what": "file", "where": "/a"}}});
    assert_eq!(
        failed(answer(json!("short"), error)),
        "no file at\\n/a {else}"
    );
    let open = json!({"error": {"format": "a { b"}});
    assert_eq!(failed(answer(Value::Null, open)), "a { b");
    let long = "x".repeat(WORDS_BYTES_MAX + 1);
    assert_eq!(
        failed(answer(json!(long), Value::Null)).len(),
        WORDS_BYTES_MAX
    );
    // What fills it is bounded too, however often it is named.
    let many = json!({"error": {"format": "{a}".repeat(1000), "variables": {"a": long}}});
    assert_eq!(failed(answer(Value::Null, many)).len(), WORDS_BYTES_MAX);
}

#[test]
fn a_refusal_names_the_request_and_says_no() {
    let said: Value = serde_json::from_slice(&refusal(9, 4, "runInTerminal")).unwrap();
    assert_eq!(said["type"], "response");
    assert_eq!((&said["seq"], &said["request_seq"]), (&json!(9), &json!(4)));
    assert_eq!(
        (&said["success"], &said["command"]),
        (&json!(false), &json!("runInTerminal"))
    );
}

proptest! {
    #[test]
    fn fuzz(message in any_json(), kind in prop::sample::select(vec!["response", "event", "request"])) {
        let _ = classify(message.clone());
        let mut message = message;
        if let Value::Object(fields) = &mut message {
            fields.insert("type".into(), kind.into());
            if let Ok(Incoming::Answer { outcome: Outcome::Failed(why), .. }) = classify(message) {
                prop_assert!(why.len() <= WORDS_BYTES_MAX && !why.contains('\n'));
            }
        }
    }
}
