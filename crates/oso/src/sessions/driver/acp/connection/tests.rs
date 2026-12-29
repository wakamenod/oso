//! Tests of what a connection remembers (ADR 0341): answers told by what was asked, each request
//! of the agent's answered once, and whatever comes in whatever order, no allow but one the
//! person gave to a call whose input the request itself showed.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use std::collections::{HashMap, VecDeque};

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::sessions::driver::acp::fields::MAX_RAW;
use crate::sessions::driver::acp::fuzz_tests;
use crate::sessions::driver::acp::handshake::Open;
use crate::sessions::driver::acp::prompt::Stop;

fn read(connection: &mut Connection, line: &Value) -> Read {
    connection.read(line.to_string().as_bytes())
}

/// What `line` says, when nothing is to be written back.
fn said(connection: &mut Connection, line: &Value) -> Said {
    let read = read(connection, line);
    assert_eq!(read.reply, Vec::<String>::new());
    read.said
}

fn permission(id: &Value, session: &str, call: &Value) -> Value {
    json!({ "id": id, "method": "session/request_permission", "params": {
        "sessionId": session,
        "toolCall": call,
        "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Once" },
            { "optionId": "always", "kind": "allow_always", "name": "Always" },
            { "optionId": "no", "kind": "reject_once", "name": "No" },
        ],
    }})
}

/// A request about a call whose input it gives.
fn whole(id: u64, session: &str) -> Value {
    let call = json!({ "toolCallId": "c", "rawInput": { "command": "ls" } });
    permission(&json!(id), session, &call)
}

fn form(id: u64) -> Value {
    json!({ "id": id, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": "s", "message": "m",
        "requestedSchema": { "properties": { "q": { "type": "string" } } },
    }})
}

fn changed(session: &str, call: &Value) -> Value {
    let mut update = call.clone();
    update["sessionUpdate"] = json!("tool_call_update");
    json!({ "method": "session/update", "params": { "sessionId": session, "update": update } })
}

/// The id of an answer, and what it says: an option's id, an outcome, an action or a code.
fn reply(line: &str) -> (Value, String) {
    let line: Value = serde_json::from_str(line).expect("oso writes JSON");
    let outcome = &line["result"]["outcome"];
    let says = [
        &outcome["optionId"],
        &outcome["outcome"],
        &line["result"]["action"],
        &line["error"]["code"],
    ];
    let says = says.into_iter().find(|says| !says.is_null());
    let says = says.expect("an answer").to_string();
    (line["id"].clone(), says.trim_matches('"').to_owned())
}

/// The kinds, in `options` of a permission request, of the one that the answer `line` chose, if it chose
/// one; no kind for one it did not offer. An option's id is the agent's to give, so a refusal may well be
/// called "once".
fn chosen(line: &str, options: &Value) -> Vec<Value> {
    let line: Value = serde_json::from_str(line).expect("oso writes JSON");
    let id = &line["result"]["outcome"]["optionId"];
    if id.is_null() {
        return Vec::new();
    }
    let options = options.as_array().into_iter().flatten();
    let kinds: Vec<Value> = (options.filter(|option| option["optionId"] == *id))
        .map(|option| option["kind"].clone())
        .collect();
    match kinds.is_empty() {
        true => vec![Value::Null],
        false => kinds,
    }
}

fn replies(lines: &[String]) -> Vec<(Value, String)> {
    lines.iter().map(|line| reply(line)).collect()
}

fn prompt_of(connection: &mut Connection) -> Option<(u64, String)> {
    connection.send(Sent::Prompt, |id| prompt::prompt(id, "s", "hi"))
}

#[test]
fn an_answer_is_told_by_what_was_asked() {
    let mut connection = Connection::default();
    let asks: [(Sent, &str); 5] = [
        (Sent::Initialize, "initialize"),
        (Sent::Open, "session/new"),
        (Sent::Prompt, "session/prompt"),
        (Sent::Set, "session/set_config_option"),
        (Sent::Other, "_session/steering"),
    ];
    for (number, (what, method)) in (1..).zip(asks) {
        let sent = connection.send(what, |id| match what {
            Sent::Initialize => handshake::initialize(id, "1", None),
            Sent::Open => handshake::open(id, Open::New, "/w"),
            Sent::Prompt => prompt::prompt(id, "s", "hi"),
            Sent::Set => options::set(id, "s", "model", "m"),
            Sent::Other => crate::sessions::driver::opencode::lines::steer(id, "s", "hi"),
        });
        let (id, line) = sent.expect("sent");
        let line: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            (id, &line["id"], &line["method"]),
            (number, &json!(number), &json!(method))
        );
    }

    // In another order than they were sent, as an agent may answer them.
    let mut answer =
        |id: u64, result: Value| said(&mut connection, &json!({ "id": id, "result": result }));
    let steered = json!({ "outcome": "injected" });
    assert_eq!(answer(5, steered.clone()), Said::Answered(5, Ok(steered)));
    let ended = answer(3, json!({ "stopReason": "end_turn" }));
    assert!(matches!(ended, Said::TurnEnded(Ok(ended)) if ended.why == Stop::Done));
    let set = answer(4, json!({ "configOptions": [] }));
    assert_eq!(set, Said::Set(Ok(List::default())));
    let opened = answer(2, json!({ "sessionId": "s" }));
    assert!(matches!(opened, Said::Opened(Ok(o)) if o.session.as_deref() == Some("s")));
    // A result that is none of what was asked.
    assert_eq!(answer(1, json!(3)), Said::Initialized(Err(Refusal::Unread)));
    // One answered already, one never asked, and ids that oso never gives.
    for id in [json!(1), json!(9), json!(-1), json!("1"), json!(null)] {
        let stray = json!({ "id": id, "result": {} });
        assert_eq!(said(&mut connection, &stray), Said::Stray);
    }
}

#[test]
fn a_failure_is_its_requests_own() {
    let mut connection = Connection::default();
    prompt_of(&mut connection).unwrap();
    let failed = json!({ "id": 1, "error": { "code": -32000, "message": "m" } });
    let Said::TurnEnded(Err(Refusal::Failed(failure))) = said(&mut connection, &failed) else {
        panic!("no failure");
    };
    assert!(failure.signed_out());
    assert!(!connection.prompted());
}

#[test]
fn one_prompt_waits_at_a_time_and_so_many_requests() {
    let mut connection = Connection::default();
    assert_eq!(prompt_of(&mut connection).unwrap().0, 1);
    assert_eq!(prompt_of(&mut connection), None);
    let other = |connection: &mut Connection| connection.send(Sent::Other, |id| id.to_string());
    for _ in 1..MAX_SENT {
        assert!(other(&mut connection).is_some());
    }
    assert_eq!(other(&mut connection), None);
    said(&mut connection, &json!({ "id": 1, "result": {} }));
    // No number is used twice.
    assert_eq!(prompt_of(&mut connection).unwrap().0, 65);
}

#[test]
fn a_request_is_answered_once() {
    let mut connection = Connection::default();
    let id = Id::Number(7);
    for (answer, says) in [(0, "once"), (1, "no")] {
        assert_eq!(
            said(&mut connection, &whole(7, "s")),
            Said::Asked(id.clone())
        );
        let answered = |connection: &mut Connection| match answer {
            0 => connection.allow(&id),
            _ => connection.reject(&id),
        };
        let line = answered(&mut connection).expect("an answer");
        assert_eq!(reply(&line), (json!(7), says.to_owned()));
        assert_eq!(answered(&mut connection), None);
    }

    let given = [("q".to_owned(), Given::Text("a".to_owned()))];
    said(&mut connection, &form(8));
    let id = Id::Number(8);
    assert_eq!(connection.allow(&id), None, "a form is no call");
    let line = connection.accept(&id, &given).expect("an answer");
    assert_eq!(reply(&line), (json!(8), "accept".to_owned()));
    assert_eq!(connection.accept(&id, &given), None);
    said(&mut connection, &form(9));
    let line = connection.reject(&Id::Number(9)).expect("an answer");
    assert_eq!(reply(&line).1, "decline");
}

#[test]
fn a_withdrawn_request_is_still_answered() {
    let mut connection = Connection::default();
    said(&mut connection, &whole(7, "s"));
    let withdraw = json!({ "method": "$/cancel_request", "params": { "requestId": 7 } });
    let read = read(&mut connection, &withdraw);
    assert_eq!(read.said, Said::Withdrawn(Id::Number(7)));
    assert_eq!(replies(&read.reply), [(json!(7), "cancelled".to_owned())]);
    assert_eq!(connection.allow(&Id::Number(7)), None);
    assert_eq!(said(&mut connection, &withdraw), Said::Stray);
}

#[test]
fn a_cancel_answers_what_is_open_and_what_still_comes() {
    let mut connection = Connection::default();
    prompt_of(&mut connection).unwrap();
    said(&mut connection, &whole(1, "s"));
    said(&mut connection, &form(2));
    said(&mut connection, &whole(3, "other"));
    let lines = connection.cancel("s");
    let first: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(first["method"], "session/cancel");
    let cancelled = [
        (json!(1), "cancelled".to_owned()),
        (json!(2), "cancel".to_owned()),
    ];
    assert_eq!(replies(&lines[1..]), cancelled);
    assert!(connection.request(&Id::Number(3)).is_some());

    // The agent asked before it read the cancel.
    let late = read(&mut connection, &whole(4, "s"));
    assert_eq!(late.said, Said::Cancelled);
    assert_eq!(replies(&late.reply), [(json!(4), "cancelled".to_owned())]);
    let update = changed("s", &json!({ "toolCallId": "c", "status": "failed" }));
    assert!(matches!(said(&mut connection, &update), Said::Update(_)));

    // The turn's end lets the next one ask.
    said(
        &mut connection,
        &json!({ "id": 1, "result": { "stopReason": "cancelled" } }),
    );
    assert_eq!(
        said(&mut connection, &whole(5, "s")),
        Said::Asked(Id::Number(5))
    );
    // With no prompt under way, none is waited for.
    assert_eq!(connection.cancel("s").len(), 2);
    assert_eq!(
        said(&mut connection, &whole(6, "s")),
        Said::Asked(Id::Number(6))
    );
}

#[test]
fn an_id_in_use_closes_both_requests() {
    let unserved = json!({ "id": 7, "method": "fs/read_text_file", "params": {} });
    for (second, says) in [
        (whole(7, "s"), "no"),
        (form(7), "decline"),
        (unserved, "-32601"),
    ] {
        let mut connection = Connection::default();
        said(&mut connection, &whole(7, "s"));
        let read = read(&mut connection, &second);
        assert_eq!(read.said, Said::Closed(Id::Number(7)));
        let both = [(json!(7), "no".to_owned()), (json!(7), says.to_owned())];
        assert_eq!(replies(&read.reply), both);
        assert_eq!(connection.allow(&Id::Number(7)), None);
    }
}

#[test]
fn so_many_requests_are_open_at_once() {
    let mut connection = Connection::default();
    for id in 0..MAX_OPEN as u64 {
        said(&mut connection, &whole(id, "s"));
    }
    let more = read(&mut connection, &whole(99, "s"));
    assert_eq!(more.said, Said::Refused);
    assert_eq!(replies(&more.reply), [(json!(99), "no".to_owned())]);
}

#[test]
fn an_input_the_request_left_out_is_marked_and_never_allowed() {
    let mut connection = Connection::default();
    let id = Id::Number(1);
    let bare = permission(&json!(1), "s", &json!({ "toolCallId": "c" }));
    let input = |connection: &Connection| match connection.request(&id) {
        Some(Request::Ask(asked)) => match asked.input() {
            Input::Asked(raw) => ("asked", raw.value().cloned()),
            Input::Earlier(raw) => ("earlier", raw.value().cloned()),
            Input::Unknown => ("unknown", None),
        },
        other => panic!("no request: {other:?}"),
    };
    let ask = |connection: &mut Connection, line: &Value, from: (&str, Option<Value>)| {
        said(connection, line);
        assert_eq!(input(connection), from);
        let allowed = connection.allow(&id).is_some();
        assert_eq!(allowed, from.0 == "asked");
        assert_eq!(connection.reject(&id).is_some(), !allowed, "still open");
    };
    ask(&mut connection, &bare, ("unknown", None));

    // The last input counts, and an update without one keeps it.
    for call in [
        json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "a" } }),
        json!({ "toolCallId": "c", "rawInput": { "command": "b" } }),
        json!({ "toolCallId": "c", "status": "pending", "rawInput": null }),
    ] {
        said(&mut connection, &changed("s", &call));
    }
    // Another session's call of the same id is another call.
    let other = json!({ "toolCallId": "c", "rawInput": { "command": "z" } });
    said(&mut connection, &changed("s2", &other));
    ask(
        &mut connection,
        &bare,
        ("earlier", Some(json!({ "command": "b" }))),
    );
    ask(
        &mut connection,
        &whole(1, "s"),
        ("asked", Some(json!({ "command": "ls" }))),
    );

    // One too long to keep takes the place of the one before it too.
    let long = json!({ "toolCallId": "c", "rawInput": "x".repeat(MAX_RAW) });
    said(&mut connection, &changed("s", &long));
    ask(&mut connection, &bare, ("earlier", None));
}

#[test]
fn the_call_changed_longest_ago_is_forgotten_first() {
    let mut connection = Connection::default();
    let call = |id: usize| changed("s", &json!({ "toolCallId": id.to_string(), "title": "t" }));
    for id in 0..MAX_CALLS {
        said(&mut connection, &call(id));
    }
    said(&mut connection, &call(0));
    said(&mut connection, &call(MAX_CALLS));
    assert_eq!(connection.calls.len(), MAX_CALLS);
    let known = |id: usize| connection.known("s", &id.to_string()).is_some();
    assert_eq!([known(0), known(1), known(2)], [true, false, true]);
}

/// A step of a connection's life.
#[derive(Clone, Debug)]
enum Step {
    Line(Vec<u8>),
    Prompt,
    Cancel,
    /// Answers the open request at this place: allows, rejects or accepts it.
    Answer(prop::sample::Index, u8),
}

/// Few ids, sessions and calls, so that they meet.
fn step() -> impl Strategy<Value = Step> {
    let session = || prop::sample::select(vec!["s", "s2"]);
    let input = || prop::sample::select(vec![json!(null), json!({ "command": "ls" })]);
    prop_oneof![
        2 => fuzz_tests::line().prop_map(Step::Line),
        6 => (0..4u64, session(), input()).prop_map(|(id, session, input)| {
            let call = json!({ "toolCallId": "c", "rawInput": input });
            Step::Line(permission(&json!(id), session, &call).to_string().into_bytes())
        }),
        2 => (0..4u64).prop_map(|id| Step::Line(form(id).to_string().into_bytes())),
        2 => (session(), input()).prop_map(|(session, input)| {
            let call = json!({ "toolCallId": "c", "rawInput": input });
            Step::Line(changed(session, &call).to_string().into_bytes())
        }),
        2 => (0..4u64).prop_map(|id| {
            let line = json!({ "method": "$/cancel_request", "params": { "requestId": id } });
            Step::Line(line.to_string().into_bytes())
        }),
        1 => (1..6u64).prop_map(|id| {
            Step::Line(json!({ "id": id, "result": {} }).to_string().into_bytes())
        }),
        1 => Just(Step::Prompt),
        1 => Just(Step::Cancel),
        6 => (any::<prop::sample::Index>(), 0..3u8).prop_map(|(at, how)| Step::Answer(at, how)),
    ]
}

proptest! {
    #[test]
    fn each_request_gets_one_answer_whatever_comes(steps in prop::collection::vec(step(), 1..60)) {
        let mut connection = Connection::default();
        // How many requests came under each id, less the answers written to it.
        let mut waiting: HashMap<String, i64> = HashMap::new();
        // The options of each of them, in the order they came, which is the one they are answered in.
        let mut offered: HashMap<String, VecDeque<Value>> = HashMap::new();
        for step in steps {
            // The id of the call that may be allowed by this step.
            let mut may = None;
            let written = match step {
                Step::Line(line) => {
                    let came: Option<Value> = serde_json::from_slice(&line).ok();
                    let request = came.filter(|came| {
                        came.get("method").is_some() && came.get("id").is_some()
                    });
                    let read = connection.read(&line);
                    if let Some(request) = request {
                        // One whose id cannot be sent back is answered under `null`.
                        let unnamed = read.reply.last().is_some_and(|line| reply(line).0.is_null());
                        let id = if unnamed { Value::Null } else { request["id"].clone() };
                        *waiting.entry(id.to_string()).or_default() += 1;
                        let options = request["params"]["options"].clone();
                        offered.entry(id.to_string()).or_default().push_back(options);
                    }
                    read.reply
                }
                Step::Prompt => {
                    let _ = prompt_of(&mut connection);
                    Vec::new()
                }
                Step::Cancel => connection.cancel("s").split_off(1),
                Step::Answer(at, how) if !connection.open.is_empty() => {
                    let request = at.get(&connection.open).clone();
                    let id = request.id();
                    let line = match how {
                        0 => {
                            let shown = matches!(&request, Request::Ask(asked)
                                if matches!(asked.input(), Input::Asked(_)));
                            may = shown.then(|| id.value());
                            connection.allow(id)
                        }
                        1 => connection.reject(id),
                        _ => connection.accept(id, &[]),
                    };
                    line.into_iter().collect()
                }
                Step::Answer(..) => Vec::new(),
            };
            for line in &written {
                let (id, _) = reply(line);
                *waiting.entry(id.to_string()).or_default() -= 1;
                let options = offered.get_mut(&id.to_string()).and_then(VecDeque::pop_front);
                for kind in chosen(line, &options.unwrap_or_default()) {
                    let once = kind == "allow_once" && may.as_ref() == Some(&id);
                    prop_assert!(once || kind == "reject_once", "allowed unasked: {}", kind);
                }
            }
            let mut open: HashMap<String, i64> = HashMap::new();
            for request in &connection.open {
                *open.entry(request.id().value().to_string()).or_default() += 1;
            }
            waiting.retain(|_, count| *count != 0);
            prop_assert_eq!(&waiting, &open);
            prop_assert!(open.values().all(|count| *count == 1));
            prop_assert!(connection.open.len() <= MAX_OPEN && connection.calls.len() <= MAX_CALLS);
        }
    }
}
