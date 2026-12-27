//! The questions of a session on opencode in their float (ADR 0341, step 8.3), with the fake ACP agent in
//! its place: answered with picks and in the person's own words, declined, too many to show, withdrawn,
//! and asked again after a crash and over a restart.
//!
//! Must not depend on: the app's internals. What a form asks and what an answer gives its fields have
//! their own tests, as have the gate and the float's text. No flow runs a real opencode.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{CONVERSATION, send_long, update};
use super::opencode_hosted::{Goes, at_work, exits, next, said};
use super::opencode_requests::{answers, ends, exit, shows, turns, worked};
use super::opencode_restart::never_two;
use super::questions::{in_float, line_asks, pick, question, read_all, send, shows as float_shows};
use super::text;

/// The fields of a question that `asked` and offers `labels`, `several` of them or one.
pub(super) fn field(
    at: usize,
    asked: &str,
    labels: &[&str],
    several: bool,
) -> [(String, Value); 2] {
    let options: Value = (labels.iter())
        .map(|label| json!({ "const": label, "title": label, "description": "" }))
        .collect();
    let mut field = json!({ "title": format!("Part {at}"), "description": asked });
    if several {
        field["type"] = json!("array");
        field["items"] = json!({ "anyOf": options });
    } else {
        field["type"] = json!("string");
        field["oneOf"] = options;
    }
    let own = json!({ "type": "string", "title": format!("Part {at} (other)"),
        "description": "Type your own answer" });
    [(format!("q{at}"), field), (format!("q{at}_custom"), own)]
}

/// The agent's call `id` asks what `fields` say, and does `then` once it is answered.
pub(super) fn asks(id: &str, fields: Vec<[(String, Value); 2]>, then: Value) -> [Value; 2] {
    let properties: serde_json::Map<String, Value> = fields.into_iter().flatten().collect();
    let input = json!({ "questions": [{ "question": "What to do?" }] });
    let call = json!({ "sessionUpdate": "tool_call_update", "toolCallId": id,
        "name": "question", "title": "question", "kind": "other", "status": "in_progress",
        "rawInput": input });
    let form = json!({ "request": { "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": CONVERSATION, "toolCallId": id, "message": "Questions",
        "requestedSchema": { "type": "object", "properties": properties, "required": [] },
    }, "then": then } });
    [update(&call), form]
}

/// Call `id` came to `status`.
pub(super) fn came(id: &str, status: &str) -> Value {
    update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status }))
}

/// Once the call `id` is answered, it is done, and the turn ends.
fn goes_on(id: &str) -> Value {
    json!([{ "answer": {}, "do": [came(id, "completed"), ends("end_turn")] }])
}

/// As opencode 2.6.7 does after a decline: the call fails, and the turn ends as if it was cancelled.
fn declined(id: &str) -> Value {
    json!([{ "answer": {}, "do": [came(id, "failed"), ends("cancelled")] }])
}

/// Opens the float of the `count` questions that wait, whose title says that opencode asks them.
pub(super) fn open(app: &mut App, count: usize) -> Value {
    app.send_keys("C-c C-o");
    let state = app.wait_for("the questions' line", |state| line_asks(state, count));
    let title = "⚠ opencode asks";
    assert!(text(&state).contains(title), "{}", text(&state));
    app.send_keys("C-c C-j");
    let state = app.wait_for("the float", in_float);
    read_all(app, count);
    state
}

/// The person's own `words` for the question at the mark, whose options are `options`.
fn own(app: &mut App, options: usize, words: &str) {
    app.send_keys(&vec!["C-n"; options].join(" "));
    app.send_keys("RET");
    app.wait_for("the own answer's prompt", |state| {
        !state["prompts"][0]["prompt"].is_null()
    });
    app.send_keys(&format!("{} RET", keys(words)));
    app.wait_for("the own answer kept", |state| {
        in_float(state) && question(state)["own"].to_string().contains("true")
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn opencodes_questions_are_answered_with_picks_and_in_own_words() {
    let two = vec![
        field(0, "Which size?", &["Small, or less", "Large"], false),
        field(1, "Which colors?", &["Red", "Green, dark"], true),
    ];
    let one = vec![field(0, "Which name?", &["Ann", "Bob"], false)];
    let (flow, mut app) = turns(
        "opencode-questions",
        &[
            json!(asks("q1", two, goes_on("q1"))),
            json!(asks("q2", one, goes_on("q2"))),
        ],
    );
    let state = open(&mut app, 2);
    for row in ["Which size?", "Small, or less", "Green, dark"] {
        assert!(float_shows(&state, row), "{row}: {state}");
    }
    pick(&mut app, "1");
    app.send_keys("M-n");
    app.wait_for("the second question", |state| {
        question(state)["spot"] == json!([1, 0])
    });
    pick(&mut app, "2");
    own(&mut app, 1, "Blue, light");
    assert_eq!(answers(&flow), Vec::<Value>::new());
    send(&mut app, "C-c C-c");
    app.wait_for("the answer", |_| answers(&flow).len() == 1);
    let content =
        json!({ "q0": "Small, or less", "q1": ["Green, dark"], "q1_custom": "Blue, light" });
    let accepted = json!({ "action": "accept", "content": content });
    assert_eq!(answers(&flow)[0]["result"], accepted);
    worked(&mut app, "Part 0 → Small, or less · Part 1");

    send_long(&mut app, &flow, "ask me again");
    open(&mut app, 1);
    own(&mut app, 2, "Carol 2");
    send(&mut app, "C-c C-c");
    app.wait_for("the second answer", |_| answers(&flow).len() == 2);
    assert_eq!(
        answers(&flow)[1]["result"],
        json!({ "action": "accept", "content": { "q0_custom": "Carol 2" } })
    );
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn declined_questions_of_opencodes_and_too_many_end_the_turn_and_say_so() {
    let one = vec![field(0, "Which name?", &["Ann", "Bob"], false)];
    let five = (0..5)
        .map(|at| field(at, &format!("Question {at}?"), &["Yes"], false))
        .collect();
    let none = vec![field(0, "Anything?", &[], false)];
    let (flow, mut app) = turns(
        "opencode-declined",
        &[
            json!(asks("q1", one, declined("q1"))),
            json!(asks("q2", five, declined("q2"))),
            json!(asks("q3", none, declined("q3"))),
        ],
    );
    open(&mut app, 1);
    send(&mut app, "C-c C-k");
    app.wait_for("the decline", |_| answers(&flow).len() == 1);
    worked(&mut app, "Declined: opencode ended its turn.");

    let whys = [
        "it asks 5 questions, more than 4",
        "a question has no options to pick from",
    ];
    for (at, why) in whys.into_iter().enumerate() {
        send_long(&mut app, &flow, "ask me again");
        app.wait_for("the decline", |_| answers(&flow).len() == at + 2);
        // Under the turn, which folds as it ends.
        let state = shows(&mut app, &format!("its turn ended: {why}"));
        let shown = text(&state);
        assert!(
            shown.rfind("▸ Worked") < shown.rfind("oso declined"),
            "{shown}"
        );
        assert!(app.state()["request"].is_null());
    }
    for answer in answers(&flow) {
        assert_eq!(answer["result"], json!({ "action": "decline" }));
    }
    exit(app);
}

/// Questions withdrawn while their float shows take it with them, and nothing picked is sent.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_of_opencodes_withdrawn_close_their_float() {
    let withdrawn =
        json!({ "notify": { "method": "$/cancel_request", "params": { "requestId": 1 } } });
    let fields = vec![
        field(0, "Which size?", &["Small", "Large"], false),
        field(1, "Which name?", &["Ann", "Bob"], false),
    ];
    let [call, form] = asks("q1", fields, json!([]));
    let wait = json!({ "sleep_ms": 9000 });
    let turn = json!([
        call,
        form,
        wait,
        withdrawn,
        came("q1", "failed"),
        ends("cancelled")
    ]);
    let (flow, mut app) = turns("opencode-withdrawn", &[turn]);
    open(&mut app, 2);
    pick(&mut app, "1");
    app.wait_for("the float gone", |state| {
        state["request"].is_null() && state["float"].is_null()
    });
    worked(&mut app, "opencode stopped waiting before you answered");
    let said = answers(&flow);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0]["result"], json!({ "action": "cancel" }));
    exit(app);
}

/// They are asked again by the next oso, whole and with nothing picked, and are answered once.
fn questions_wait(test: &str, goes: Goes) {
    let fields = vec![
        field(0, "Which size?", &["Small", "Large"], false),
        field(1, "Which colors?", &["Red", "Green"], true),
    ];
    let then = json!([{ "answer": {}, "do": [came("q1", "completed"), said("m1", "Heard."),
        ends("end_turn")] }]);
    let (flow, mut old) = at_work(test, &json!(asks("q1", fields, then)));
    open(&mut old, 2);
    pick(&mut old, "2");
    let (_old, mut new) = next(&flow, old, goes);
    let state = open(&mut new, 2);
    assert_eq!(question(&state)["picked"], json!([[], []]), "{state}");
    assert_eq!(answers(&flow), Vec::<Value>::new());
    pick(&mut new, "1");
    new.send_keys("M-n");
    new.wait_for("the second question", |state| {
        question(state)["spot"] == json!([1, 0])
    });
    pick(&mut new, "2");
    send(&mut new, "C-c C-c");
    new.wait_for("the answer", |_| answers(&flow).len() == 1);
    let content = json!({ "q0": "Small", "q1": ["Green"] });
    let accepted = json!({ "action": "accept", "content": content });
    assert_eq!(answers(&flow)[0]["result"], accepted);
    shows(&mut new, "Heard.");
    never_two(&flow, 1);
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_of_opencodes_are_answered_after_a_crash() {
    questions_wait("ocquestions-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_of_opencodes_are_answered_over_a_restart() {
    questions_wait("ocquestions-restart", Goes::Restart);
}
