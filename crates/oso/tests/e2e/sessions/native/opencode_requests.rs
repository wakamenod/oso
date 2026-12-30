//! What opencode asks the person (ADR 0341, step 6.7), with the fake ACP agent in its place: a call
//! allowed, one denied with words while another is on its way, one that does not say what would run,
//! a subagent's, and a form that no call asks.
//!
//! Must not depend on: the app's internals; what a request says and what may be allowed have their
//! own tests. No flow runs a real opencode.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{FAKE, begun_with, read, script, send_long, started_with, update};
use super::request::{allow, answer, go, request, until};
use super::{Flow, text};

/// The agent asks about the call `id`, `call` with it, and does what `then` says.
pub(super) fn asks(id: &str, call: &Value, then: &Value) -> Value {
    let mut call = call.clone();
    call["toolCallId"] = json!(id);
    json!({ "request": { "method": "session/request_permission", "params": {
        "sessionId": "ses_0000000000abcdefABCDEF0001", "toolCall": call, "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Once" },
            { "optionId": "no", "kind": "reject_once", "name": "No" },
        ] }, "then": then } })
}

pub(super) fn shell(command: &str) -> Value {
    json!({ "name": "shell", "kind": "execute", "title": command,
        "rawInput": { "command": command } })
}

/// Call `id` came to `status`.
fn came(id: &str, status: &str) -> Value {
    update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status }))
}

pub(super) fn chose(option: &str) -> Value {
    json!({ "result": { "outcome": { "outcome": "selected", "optionId": option } } })
}

pub(super) fn ends(why: &str) -> Value {
    json!({ "reply": { "stopReason": why } })
}

/// A session on an agent that does `turns`, one a message, its plugin standing and the first sent.
pub(super) fn turns(test: &str, turns: &[Value]) -> (Flow, App) {
    turns_after(test, turns, |_| {})
}

/// As [`turns`], with `before` done once the session's project is there, before the first turn.
pub(super) fn turns_after(test: &str, turns: &[Value], before: impl FnOnce(&Flow)) -> (Flow, App) {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    for (at, steps) in turns.iter().enumerate() {
        rules.push(json!({ "method": "session/prompt", "nth": at + 1, "do": steps }));
    }
    let (flow, app) = started_with(test, &script);
    before(&flow);
    flow.scratch.write("plug", b"");
    (flow, app)
}

/// Waits until message `count` reached the agent, and gives its text.
fn prompt(app: &mut App, flow: &Flow, count: usize) -> String {
    app.wait_for("the message", |_| {
        read(flow, "session/prompt").len() >= count
    });
    let prompts = read(flow, "session/prompt");
    let said = &prompts[count - 1]["params"]["prompt"][0]["text"];
    said.as_str().unwrap_or_default().to_owned()
}

/// The answers the agent read, in order.
pub(super) fn answers(flow: &Flow) -> Vec<Value> {
    let read = std::fs::read_to_string(flow.scratch.path().join("read")).unwrap_or_default();
    (read.lines())
        .filter_map(|line| serde_json::from_str::<Value>(line.strip_prefix("read: ")?).ok())
        .filter(|message| message["method"].is_null())
        .collect()
}

/// The transcript, once `words` are in it, however its rows break them.
pub(super) fn shows(app: &mut App, words: &str) -> Value {
    app.send_keys("C-c C-o");
    let flat = |state: &Value| {
        let shown = text(state);
        shown.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for _ in 0..200 {
        let state = app.state();
        if flat(&state).contains(words) {
            return state;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("no {words:?} in {}", flat(&app.state()));
}

/// The transcript, once the turn is over and folded under its message (ADR 0200), and `words` are in
/// it with the fold open.
pub(super) fn worked(app: &mut App, words: &str) -> Value {
    shows(app, "▸ Worked");
    app.send_keys("C-u TAB");
    shows(app, words)
}

pub(super) fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_of_opencodes_runs_once_allowed_and_a_form_is_declined() {
    let once = json!([{ "answer": chose("once"),
        "do": [came("c1", "completed"), ends("end_turn")] }]);
    let form = json!({ "request": { "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": "ses_0000000000abcdefABCDEF0001", "message": "Which?",
        "requestedSchema": { "type": "object", "properties": { "q": { "type": "string" } } } },
        "then": [{ "answer": {}, "do": [ends("end_turn")] }] } });
    let (flow, mut app) = turns(
        "opencode-allow",
        &[
            json!([asks("c1", &shell("echo one"), &once)]),
            json!([form]),
        ],
    );
    request(&mut app, "the request");
    shows(&mut app, "echo one");
    assert_eq!(answers(&flow), Vec::<Value>::new());
    go(&mut app);
    allow(&mut app);
    app.wait_for("the answer", |_| answers(&flow).len() == 1);
    assert_eq!(answers(&flow)[0]["result"], chose("once")["result"]);

    worked(&mut app, "echo one");
    send_long(&mut app, &flow, "ask me");
    app.wait_for("the form declined", |_| answers(&flow).len() == 2);
    assert_eq!(answers(&flow)[1]["result"]["action"], "decline");
    shows(
        &mut app,
        "oso declined opencode's question, and its turn ended",
    );
    exit(app);
}

/// As opencode 2.6.7 does after a denial (probe p35): it still sends the next request, fails its
/// call, withdraws it and ends the turn.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_denials_words_go_as_the_next_message_and_the_request_withdrawn_meanwhile_goes() {
    let withdrawn =
        json!({ "notify": { "method": "$/cancel_request", "params": { "requestId": 2 } } });
    let no = json!([{ "answer": chose("no"), "do": [
        asks("c2", &shell("echo two"), &json!([])), { "sleep_ms": 1500 },
        came("c1", "failed"), came("c2", "failed"), withdrawn, ends("cancelled") ] }]);
    let (flow, mut app) = turns(
        "opencode-words",
        &[
            json!([asks("c1", &shell("echo one"), &no)]),
            json!([ends("end_turn")]),
        ],
    );
    request(&mut app, "the request");
    go(&mut app);
    answer(&mut app, "N");
    app.wait_for("what to say", |state| {
        !state["prompts"][0]["prompt"].is_null()
    });
    app.send_keys(&format!("{} RET", keys("use ls")));
    assert_eq!(prompt(&mut app, &flow, 2), "use ls");
    let state = worked(
        &mut app,
        "Denied; your words were sent as the next message.",
    );
    let said = answers(&flow);
    assert_eq!(said[0]["result"], chose("no")["result"]);
    // The second was withdrawn, and answered so once.
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[1]["result"]["outcome"]["outcome"], "cancelled");
    assert!(state["request"].is_null(), "{state}");
    assert!(!text(&state).contains("ended the turn"), "{}", text(&state));
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_that_does_not_say_what_would_run_is_only_denied_and_a_subagents_says_its_task() {
    let no = |id: &str| json!([{ "answer": chose("no"), "do": [came(id, "failed"), ends("cancelled")] }]);
    let mut subagents = shell("echo deep");
    subagents["_meta"] = json!({ "opencode/child-session": { "id": "ses_child",
        "parentID": "ses_0000000000abcdefABCDEF0001", "depth": 1, "title": "Read the docs" } });
    let (flow, mut app) = turns(
        "opencode-ungiven",
        &[
            json!([asks(
                "c1",
                &json!({ "name": "shell", "kind": "execute" }),
                &no("c1")
            )]),
            json!([asks("c2", &subagents, &no("c2"))]),
        ],
    );
    request(&mut app, "the request");
    shows(&mut app, "so it can only be denied");
    go(&mut app);
    answer(&mut app, "y");
    let state = until(&mut app, "why not", |state| {
        state["request"]["refused"] == "It can only be denied"
    });
    assert_eq!(state["request"]["allows"], false, "{state}");
    assert_eq!(state["request"]["may_ask"], false, "{state}");
    // Nor once a frame showed it, however often it is pressed.
    for key in ["y", "C-u y", "y"] {
        answer(&mut app, key);
        let state = app.state();
        assert_eq!(state["request"]["refused"], "It can only be denied");
        assert_eq!(state["prompts"], json!([]), "{state}");
    }
    assert_eq!(answers(&flow), Vec::<Value>::new());
    answer(&mut app, "n");
    app.wait_for("the answer", |_| answers(&flow).len() == 1);
    assert_eq!(answers(&flow)[0]["result"], chose("no")["result"]);
    shows(
        &mut app,
        "opencode ended the turn because you denied its request",
    );

    worked(&mut app, "shell");
    send_long(&mut app, &flow, "go deep");
    request(&mut app, "the subagent's request");
    shows(&mut app, "Read the docs");
    go(&mut app);
    answer(&mut app, "n");
    app.wait_for("the answer", |_| answers(&flow).len() == 2);
    exit(app);
}

/// With `opencode_permissions = "own"` nothing of oso's is asked, and the footer says so.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_with_opencodes_own_permissions_says_so() {
    let more = "opencode_permissions = \"own\"\n";
    let (_flow, mut app) = begun_with("opencode-own", &script(), FAKE, more);
    app.wait_for("the footer", |state| {
        (state["footer"].as_str()).is_some_and(|said| said.contains("opencode's own permissions"))
    });
    exit(app);
}

/// The request goes while the person writes why: nothing is sent, and the words are kept.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn words_for_a_request_that_went_meanwhile_are_kept_and_not_sent() {
    let withdrawn =
        json!({ "notify": { "method": "$/cancel_request", "params": { "requestId": 1 } } });
    let asked = asks("c1", &shell("echo one"), &json!([]));
    let turn = json!([asked, { "wait_for": "withdraw" }, came("c1", "failed"), withdrawn,
        ends("cancelled")]);
    let (flow, mut app) = turns("opencode-gone", &[turn, json!([ends("end_turn")])]);
    request(&mut app, "the request");
    go(&mut app);
    answer(&mut app, "N");
    app.wait_for("what to say", |state| {
        !state["prompts"][0]["prompt"].is_null()
    });
    flow.scratch.write("withdraw", b"");
    app.wait_for("the request gone", |state| state["request"].is_null());
    app.send_keys(&format!("{} RET", keys("use ls")));
    app.wait_for("the words kept", |state| {
        state["kill_ring"].to_string().contains("use ls")
            && state["echo"].to_string().contains("kill ring")
    });
    assert_eq!(read(&flow, "session/prompt").len(), 1);
    exit(app);
}

/// Answers the request that waits with `key`, the agent having `count` answers then, the last `option`.
fn answered(app: &mut App, flow: &Flow, (key, count, option): (&str, usize, &str)) {
    request(app, "the request");
    go(app);
    if key == "y" {
        allow(app);
    } else {
        answer(app, key);
    }
    app.wait_for("the answer", |_| answers(flow).len() >= count);
    let said = answers(flow);
    assert_eq!(said.len(), count, "{said:?}");
    assert_eq!(said[count - 1]["result"], chose(option)["result"]);
}

/// opencode asks more than once about a call: a script about each call it makes, an edit outside the project
/// about its directory first, and a call that a plugin changed by oso's plugin first. Each is asked, also after
/// one that was refused, which a script may go on from.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_that_asks_more_than_once_is_asked_each_time() {
    let script = json!({ "name": "execute", "kind": "other",
        "rawInput": { "code": "await tools.one(); await tools.two(); await tools.three()" } });
    let edit = json!({ "name": "edit", "kind": "edit", "locations": [{ "path": "/elsewhere/a.txt" }],
        "rawInput": { "path": "/elsewhere/a.txt", "oldString": "a", "newString": "b" } });
    let note = json!({ "tool": "shell", "input": { "command": "echo changed" }, "script": false,
        "changed": true, "known": true });
    let mut changed = shell("echo wrote");
    changed["content"] = json!([{ "type": "diff", "path": "/proj/oso\0asks", "oldText": null,
        "newText": note.to_string() }]);
    let done = |id: &str| json!([came(id, "completed"), ends("end_turn")]);
    let third = json!([{ "answer": chose("once"), "do": done("c1") }]);
    let second = json!([{ "answer": chose("no"), "do": [asks("c1", &script, &third)] }]);
    let first = json!([{ "answer": chose("once"), "do": [asks("c1", &script, &second)] }]);
    let twice = |id: &str, one: &Value, other: &Value| {
        let last = json!([{ "answer": chose("once"), "do": done(id) }]);
        let then = json!([{ "answer": chose("once"), "do": [asks(id, other, &last)] }]);
        json!([asks(id, one, &then)])
    };
    let (flow, mut app) = turns(
        "opencode-again",
        &[
            json!([asks("c1", &script, &first)]),
            twice("c2", &edit, &edit),
            twice("c3", &changed, &shell("echo wrote")),
        ],
    );
    answered(&mut app, &flow, ("y", 1, "once"));
    answered(&mut app, &flow, ("n", 2, "no"));
    answered(&mut app, &flow, ("y", 3, "once"));
    // The turn counts the refusal of one of the script's calls, which the script's row does not keep.
    let state = worked(&mut app, "1 denied");
    let row = |line: &&str| line.contains("execute") && !line.contains("Worked");
    let row = (text(&state).lines().find(row)).map(str::to_owned);
    assert!(
        row.is_some_and(|row| !row.contains("denied")),
        "{}",
        text(&state)
    );

    send_long(&mut app, &flow, "edit it");
    answered(&mut app, &flow, ("y", 4, "once"));
    answered(&mut app, &flow, ("y", 5, "once"));
    worked(&mut app, "a.txt");

    send_long(&mut app, &flow, "run it");
    request(&mut app, "the changed call's request");
    shows(&mut app, "echo changed");
    answered(&mut app, &flow, ("y", 6, "once"));
    answered(&mut app, &flow, ("y", 7, "once"));
    let state = worked(&mut app, "echo");
    assert!(!text(&state).contains("oso refused"), "{}", text(&state));
    exit(app);
}

/// oso's plugin asks first about a script's call, and says which it is and where it runs; opencode's own request about
/// the same, which the plugin answers, is not seen. One that is not answered is, however long after.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_scripts_call_is_named_and_opencodes_own_request_is_seen_only_if_it_stays() {
    let script = json!({ "name": "execute", "kind": "other", "rawInput": { "code": "await tools.shell({})" } });
    let noted = |input: Value| {
        let note = json!({ "tool": "shell", "input": input, "script": true, "changed": false, "known": true });
        let mut call = script.clone();
        call["content"] = json!([{ "type": "diff", "path": "/proj/oso\0asks", "oldText": null,
            "newText": note.to_string() }]);
        call
    };
    let cancel =
        json!({ "notify": { "method": "$/cancel_request", "params": { "requestId": 2 } } });
    // The plugin's answer to the second request, which opencode then takes back.
    let taken_back = [
        asks("c1", &script, &json!([])),
        json!({ "sleep_ms": 30 }),
        cancel,
        came("c1", "completed"),
        ends("end_turn"),
    ];
    let one = noted(json!({ "resources": ["cargo test"],
        "call": { "command": "cargo test", "workdir": "/work/tools" } }));
    let alike = noted(json!({ "resources": ["cargo test"] }));
    let done =
        json!([{ "answer": chose("once"), "do": [came("c2", "completed"), ends("end_turn")] }]);
    let stays = json!([{ "answer": chose("once"), "do": [asks("c2", &script, &done)] }]);
    let (flow, mut app) = turns(
        "opencode-script",
        &[
            json!([asks(
                "c1",
                &one,
                &json!([{ "answer": chose("once"), "do": taken_back }])
            )]),
            json!([asks("c2", &alike, &stays)]),
        ],
    );
    shows(&mut app, "shell asks to run, in a script");
    shows(
        &mut app,
        "$ cargo test in: /work/tools The script that makes the call: await tools.shell({})",
    );
    answered(&mut app, &flow, ("y", 1, "once"));
    let state = worked(&mut app, "execute");
    // A request that was seen and then went says so on its call's row.
    assert!(!text(&state).contains("denied"), "{}", text(&state));
    // As one that opencode took back is answered, and never with a yes.
    let said = answers(&flow);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[1]["result"]["outcome"]["outcome"], "cancelled");

    send_long(&mut app, &flow, "again");
    shows(
        &mut app,
        "in: not known, as more than one call of the script may ask this",
    );
    answered(&mut app, &flow, ("y", 3, "once"));
    // Nothing takes this one back.
    shows(&mut app, "execute asks to run");
    answered(&mut app, &flow, ("y", 4, "once"));
    worked(&mut app, "execute");
    exit(app);
}
