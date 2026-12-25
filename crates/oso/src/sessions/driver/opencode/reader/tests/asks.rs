//! What waits for the person: a permission request with its own input is an event, any other is
//! told apart and never allowed, and a refusal is no interrupt (ADR 0341).
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use super::*;
use crate::sessions::driver::acp::MAX_NAME;
use crate::sessions::driver::acp::fields::MAX_RAW;
use crate::sessions::driver::event::ask::{About, Part, Shown};

fn asks(id: &Value, call: &Value) -> Value {
    json!({ "id": id, "method": "session/request_permission", "params": {
        "sessionId": ROOT, "toolCall": call, "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Once" },
            { "optionId": "always", "kind": "allow_always", "name": "Always" },
            { "optionId": "no", "kind": "reject_once", "name": "No" },
        ],
    }})
}

/// A request to run a shell's command.
fn shell(id: u64) -> Value {
    let call = json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "ls" } });
    asks(&json!(id), &call)
}

fn asked(gave: &Gave) -> ask::Asked {
    match events(gave).pop() {
        Some(Event::Request(request)) => match *request {
            ask::Request::Asked(asked) => asked,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_request_shows_its_call_first_and_all_it_would_run_with() {
    let mut reader = reader();
    let pending = json!({ "rawInput": { "command": "a" } });
    give(&mut reader, &own(&call("c", "pending", &pending)));
    let call = json!({ "toolCallId": "c", "name": "shell", "rawInput": {
        "command": "b", "cwd": "/work", "background": true, "timeout": "5",
    }});
    let gave = give(&mut reader, &asks(&json!("x"), &call));
    assert_eq!(short(&events(&gave)), ["does b", "asks \"x\""]);
    assert_eq!(rest(&gave), None);
    let asked = asked(&gave);
    let field = |name: &str, value| Part::Field(name.to_owned(), value);
    let parts = vec![
        Part::Command("b".to_owned()),
        field("background", Shown::Json("true".to_owned())),
        field("cwd", Shown::Text("/work".to_owned())),
        // A text that reads as a number is told from one.
        field("timeout", Shown::Json("\"5\"".to_owned())),
    ];
    let about = About::Call {
        kind: CallKind::Run,
        parts: Some(parts),
    };
    assert_eq!((&asked.about, &asked.input), (&about, &call["rawInput"]));
    let line = reader.allow(&asked.request_id).expect("it may be allowed");
    let line: Value = serde_json::from_str(&line).expect("JSON");
    assert_eq!(line["id"], "x");
    assert_eq!(line["result"]["outcome"]["optionId"], "once");
    assert_eq!(reader.allow(&asked.request_id), None, "answered once");
}

/// A call's row keeps what it was given first, so a request is about it only with the same input.
#[test]
fn a_request_is_the_calls_only_with_the_input_its_row_shows() {
    let row = |before: Option<Value>| {
        let mut reader = reader();
        if let Some(before) = before {
            give(&mut reader, &own(&call("c", "in_progress", &before)));
        }
        asked(&give(&mut reader, &shell(1))).row
    };
    let same = |same| ask::Row::Compared { same };
    assert_eq!(row(None), same(true), "its first row is the request's");
    let input = |input: Value| Some(json!({ "rawInput": input }));
    assert_eq!(row(input(json!({ "command": "ls" }))), same(true));
    assert_eq!(row(input(json!({ "command": "rm" }))), same(false));
    let more = json!({ "command": "ls", "background": true });
    assert_eq!(
        row(input(more)),
        same(false),
        "a field its row may not show"
    );
    assert_eq!(row(Some(json!({}))), same(false), "its row shows no input");
}

#[test]
fn a_subagents_request_says_the_task_it_has() {
    let of = |child: Value| {
        let mut line = shell(1);
        line["params"]["toolCall"]["_meta"] = json!({ "opencode/child-session": child });
        let mut reader = reader();
        asked(&give(&mut reader, &line)).task
    };
    let child = json!({ "id": "ses_c", "parentID": ROOT, "title": "Read the docs" });
    assert_eq!(of(child), Some("Read the docs".to_owned()));
    assert_eq!(of(json!({ "id": "ses_c", "parentID": ROOT })), None);
}

#[test]
fn a_command_is_told_only_of_opencodes_own_shell() {
    let mut reader = reader();
    let call = json!({ "toolCallId": "c", "name": "else", "kind": "execute",
        "rawInput": { "command": "ls" } });
    let asked = asked(&give(&mut reader, &asks(&json!(1), &call)));
    assert_eq!(asked.acts, None, "only the person allows it");
    let About::Call { kind, parts } = asked.about else {
        panic!("{asked:?}");
    };
    let command = Part::Field("command".to_owned(), Shown::Text("ls".to_owned()));
    assert_eq!((kind, parts), (CallKind::Run, Some(vec![command])));
}

#[test]
fn a_request_that_does_not_say_what_would_run_is_never_allowed() {
    let whole = json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "ls" } });
    let with = |key: &str, value: Value| {
        let mut call = whole.clone();
        call[key] = value;
        asks(&json!(1), &call)
    };
    let mut others = shell(1);
    others["params"]["sessionId"] = json!("ses_other");
    // These have a name to ask about, so the person may deny them.
    let named = [
        with("rawInput", Value::Null),
        with("rawInput", json!("ls")),
        with("rawInput", json!({ "command": "x".repeat(MAX_RAW) })),
    ];
    let lines = [
        with("name", Value::Null),
        with("name", json!("shell\u{202e}")),
        // Cut to its limit, it could be another tool's.
        with("name", json!("x".repeat(MAX_NAME + 1))),
        with("_meta", json!({ "opencode/child-session": 1 })),
        others,
    ];
    let lines = lines.map(|line| (line, false));
    for (line, asks) in named.map(|line| (line, true)).into_iter().chain(lines) {
        let mut reader = reader();
        // An input that an earlier update gave is not the request's.
        let earlier = json!({ "name": "shell", "rawInput": { "command": "ls" } });
        give(&mut reader, &own(&call("c", "pending", &earlier)));
        let gave = give(&mut reader, &line);
        if asks {
            let asked = asked(&gave);
            assert_eq!(asked.about, About::Ungiven(CallKind::Run));
            assert_eq!((asked.call.input, asked.input), (None, Value::Null));
            assert_eq!(asked.row, ask::Row::Compared { same: true });
        } else {
            assert_eq!(gave.told, [Told::Own(Own::Ask("1".to_owned()))], "{line}");
        }
        assert_eq!(gave.reply, [""; 0], "it stays open");
        assert_eq!(reader.allow("1"), None);
        assert!(reader.request("1").is_some());
        assert!(
            reader
                .reject("1")
                .is_some_and(|line| line.contains("\"no\""))
        );
    }
    let mut reader = reader();
    give(&mut reader, &shell(1));
    assert!(reader.allow("1").is_some(), "one that says it may be");
}

#[test]
fn a_form_is_told_as_opencodes_own_until_it_is_mapped() {
    let mut reader = reader();
    let form = json!({ "id": 4, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": ROOT, "message": "Which?",
        "requestedSchema": { "type": "object", "properties": { "q": { "type": "string" } } },
    }});
    let gave = give(&mut reader, &form);
    assert_eq!(gave.told, [Told::Own(Own::Form("4".to_owned()))]);
    assert_eq!(reader.allow("4"), None);
    let line = reader.reject("4").expect("it is open");
    assert!(line.contains("decline"), "{line}");
    give(&mut reader, &form);
    let given = [("q".to_owned(), Given::Text("A".to_owned()))];
    let line = reader.accept("4", &given).expect("it is open");
    assert!(line.contains(r#""content":{"q":"A"}"#), "{line}");
}

#[test]
fn a_request_withdrawn_is_named_as_it_was_told() {
    let mut reader = reader();
    let bare = asks(&json!("1"), &json!({ "toolCallId": "d" }));
    for (line, name) in [(shell(1), "1"), (bare, "\"1\"")] {
        let id = line["id"].clone();
        give(&mut reader, &line);
        assert!(reader.request(name).is_some());
        let withdrawn = json!({ "method": "$/cancel_request", "params": { "requestId": id } });
        let gave = give(&mut reader, &withdrawn);
        let cancel = Event::Cancel(Some(name.to_owned()));
        assert_eq!(gave.told, [Told::Event(cancel)]);
        assert_eq!(reader.request(name), None);
    }
}

/// After a denial opencode 2.6.7 may still send the message's next request, and withdraws it within
/// 20 ms (probe p35, r1). An answer given at that moment is on its way or finds nothing: never two.
#[test]
fn a_request_withdrawn_as_it_is_answered_gets_one_answer() {
    let withdrawn = json!({ "method": "$/cancel_request", "params": { "requestId": 2 } });
    for answered_first in [true, false] {
        let mut reader = reader();
        give(&mut reader, &shell(1));
        assert!(reader.reject("1").is_some());
        let mut next = shell(2);
        next["params"]["toolCall"]["toolCallId"] = json!("d");
        assert_eq!(asked(&give(&mut reader, &next)).request_id, "2");
        if answered_first {
            assert!(reader.allow("2").is_some());
            let gave = give(&mut reader, &withdrawn);
            assert_eq!((events(&gave).len(), gave.reply.len()), (0, 0));
        } else {
            let gave = give(&mut reader, &withdrawn);
            let cancel = Event::Cancel(Some("2".to_owned()));
            assert_eq!(gave.told, [Told::Event(cancel)]);
            assert_eq!(gave.reply.len(), 1, "it is answered as cancelled");
            assert_eq!((reader.allow("2"), reader.reject("2")), (None, None));
        }
    }
}

/// What the end of a turn says, which `then` acts in, and which `answer` ends.
fn ends(then: impl FnOnce(&mut Reader), answer: &Value) -> (How, usize) {
    let mut reader = reader();
    // A turn before it whose request was refused, too.
    for before in [true, false] {
        let (number, _) = (reader.send(Sent::Prompt, |_| String::new())).expect("no other waits");
        if before {
            give(&mut reader, &shell(9));
            reader.reject("9");
            give(&mut reader, &json!({ "id": number, "result": {} }));
        }
    }
    then(&mut reader);
    let mut line = answer.clone();
    line["id"] = json!(2);
    let gave = give(&mut reader, &line);
    match events(&gave).pop() {
        Some(Event::TurnEnded { turn, .. }) => (turn.how, turn.denials),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_turn_is_interrupted_only_where_oso_sent_a_cancel() {
    let refuse = |reader: &mut Reader| {
        for id in [7, 8] {
            give(reader, &shell(id));
            assert!(reader.reject(&id.to_string()).is_some());
        }
    };
    let cancelled = json!({ "result": { "stopReason": "cancelled" } });
    let error = json!({ "error": { "code": -32800, "message": "no" } });
    let failed = How::Failed {
        kind: Fault::Other("-32800".to_owned()),
        why: Some("no".to_owned()),
    };
    let nothing = |_: &mut Reader| {};
    let cancel = |reader: &mut Reader| {
        give(reader, &shell(7));
        assert_eq!(reader.cancel().len(), 2, "the request is answered with it");
    };
    let both = |reader: &mut Reader| {
        refuse(reader);
        cancel(reader);
    };
    assert_eq!(ends(refuse, &cancelled), (How::Done, 2));
    assert_eq!(ends(nothing, &cancelled), (How::Done, 0));
    assert_eq!(ends(cancel, &cancelled), (How::Interrupted, 0));
    assert_eq!(ends(both, &cancelled), (How::Interrupted, 2));
    assert_eq!(ends(cancel, &error), (How::Interrupted, 0));
    assert_eq!(ends(nothing, &error), (failed, 0));
    // One that ended by itself before the cancel came to it.
    let done = json!({ "result": { "stopReason": "end_turn" } });
    assert_eq!(ends(cancel, &done), (How::Done, 0));
}
