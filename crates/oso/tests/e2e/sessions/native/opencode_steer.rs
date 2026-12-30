//! A message sent into the turn under way of a session on opencode (ADR 0341, step 8.4), with the fake ACP agent and
//! its plugin in their place: read in the turn, read by the empty prompt that oso sends at its end, kept over the
//! person's stop, sent as the next message where no turn took it, and shown again by the oso after a crash or a restart.
//!
//! Must not depend on: the app's internals. When it is open whether one was read has its own tests; no flow runs a
//! real opencode.

use std::cell::Cell;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{CONVERSATION, read, script, send_long, started_with, update};
use super::opencode_hosted::{Goes, exits, next, plugged};
use super::opencode_questions::{asks, came, field, open};
use super::opencode_requests::answers;
use super::questions::send as send_answer;
use super::{Flow, in_composer, text};

const WAITS: &str = "opencode reads this with your next message";

fn says(id: &str, text: &str) -> Value {
    let content = json!({ "type": "text", "text": text });
    update(&json!({ "sessionUpdate": "agent_message_chunk", "messageId": id, "content": content }))
}

fn steered(outcome: &str) -> Value {
    json!({ "reply": { "outcome": outcome } })
}

/// Ends the turn under way.
fn ends() -> Value {
    json!({ "reply_to": { "method": "session/prompt", "result": { "stopReason": "end_turn" } } })
}

/// A session whose second turn runs. Its agent takes messages into a turn: it does `steers` for each, in order, and
/// `third` for the third prompt.
fn started(test: &str, steers: &[Value], third: &Value) -> (Flow, App) {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules[0]["do"][0]["reply"]["agentCapabilities"] = json!({ "_meta": {
        "steering": { "supported": true } } });
    rules[0]["do"][0]["reply"]["_meta"] = json!({ "steering": { "supported": true } });
    let does = (steers.iter().zip(1..))
        .map(|(steer, nth)| json!({ "method": "_session/steering", "nth": nth, "do": steer }));
    let third = json!({ "method": "session/prompt", "nth": 3, "do": third });
    rules.splice(0..0, does.chain([third]));
    let (flow, mut app) = started_with(test, &script);
    flow.scratch.write("plug", b"");
    shows(&mut app, "There is one file.");
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    shows(&mut app, "This takes long.");
    (flow, app)
}

/// The transcript's text on one line, however it wraps.
fn line(state: &Value) -> String {
    text(state).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shows(app: &mut App, words: &str) -> String {
    line(&app.wait_for(words, |state| line(state).contains(words)))
}

/// Sends `message` from the composer, back in the transcript after it.
fn send(app: &mut App, message: &str) {
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(message));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
}

/// The texts of the prompts the agent read; an empty prompt's is `-`.
fn prompts(flow: &Flow) -> Vec<String> {
    (read(flow, "session/prompt").iter())
        .map(|prompt| {
            let text = &prompt["params"]["prompt"][0]["text"];
            text.as_str().unwrap_or("-").to_owned()
        })
        .collect()
}

fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_goes_into_the_turn_and_one_left_unread_is_read_after_it() {
    let (flow, mut app) = started(
        "opencode-steer",
        &[
            json!([steered("injected"), says("m3", "I read the first.")]),
            json!([steered("injected"), ends()]),
        ],
        &json!([says("m4", "I read the second."), { "reply": { "stopReason": "end_turn" } }]),
    );
    send(&mut app, "first word");
    let shown = shows(&mut app, "I read the first.");
    assert!(shown.contains("〉first word I read the first."), "{shown}");
    assert_eq!(prompts(&flow).len(), 2);

    send(&mut app, "second word");
    // Between them stands when the turn it was sent into ended.
    let shown = shows(&mut app, "I read the second.");
    assert!(
        shown.find("〉second word") < shown.find("I read the second."),
        "{shown}"
    );
    assert_eq!(shown.matches("second word").count(), 1, "{shown}");
    assert!(!shown.contains(WAITS) && !shown.contains('↳'), "{shown}");
    assert_eq!(read(&flow, "_session/steering").len(), 2);
    assert_eq!(prompts(&flow)[2..], ["-"], "one empty prompt");
    exit(app);
}

/// opencode keeps it: the composer stays as it is, a line says when it is read, and it goes once it is.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_stop_leaves_an_unread_message_with_opencode() {
    let (flow, mut app) = started(
        "opencode-steer-stop",
        &[json!([steered("injected")])],
        &json!([says("m3", "I read both."), { "reply": { "stopReason": "end_turn" } }]),
    );
    send(&mut app, "wait for me");
    shows(&mut app, "〉wait for me");
    app.send_keys("C-c C-k");
    let shown = shows(&mut app, "✗ interrupted");
    assert!(shown.contains(&format!("〉wait for me {WAITS}")), "{shown}");
    app.send_keys("i");
    let state = app.wait_for("the composer", in_composer);
    assert_eq!(text(&state).trim(), "", "{state}");
    assert_eq!(prompts(&flow).len(), 2, "no empty prompt after a stop");

    app.send_keys("C-c C-o");
    send(&mut app, "go on");
    let shown = shows(&mut app, "I read both.");
    assert!(!shown.contains(WAITS), "{shown}");
    assert_eq!(prompts(&flow)[2..], ["go on"]);
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_no_turn_took_goes_next_once() {
    let answer = steered("promptRequired");
    goes_next(
        "opencode-steer-late",
        &json!([answer, { "sleep_ms": 300 }, ends()]),
        false,
    );
}

/// As above, the turn over before opencode answers.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_no_turn_took_goes_at_once_after_the_turn() {
    let answer = steered("promptRequired");
    goes_next(
        "opencode-steer-later",
        &json!([ends(), { "sleep_ms": 1500 }, answer]),
        true,
    );
}

/// The message goes once, soon. The session `works` all the while, or its turn ends first, as before any queued
/// message: its end and the next turn are told one after the other, so a state between them may say it is done.
fn goes_next(test: &str, steer: &Value, works: bool) {
    let (flow, mut app) = started(
        test,
        std::slice::from_ref(steer),
        &json!([says("m3", "I read it now."), { "reply": { "stopReason": "end_turn" } }]),
    );
    send(&mut app, "too late");
    let since = Instant::now();
    let idle = Cell::new(false);
    let shown = line(&app.wait_for("the reply", |state| {
        let replied = line(state).contains("I read it now.");
        idle.set(idle.get() || !replied && super::tracked(state) != "working");
        replied
    }));
    assert!(!(works && idle.get()), "told idle before the message went");
    // Before the 5 s after which oso gives up a turn that it waits for.
    assert!(since.elapsed() < Duration::from_secs(4), "{shown}");
    assert!(
        shown.find("〉too late") < shown.find("I read it now."),
        "{shown}"
    );
    assert_eq!(shown.matches("too late").count(), 1, "{shown}");
    assert_eq!(prompts(&flow)[2..], ["too late"]);
    exit(app);
}

/// A session whose turn asks the person after `before` joined it, and that `meanwhile` joins while the question waits.
/// Once that is answered, the agent does `then`.
fn asked(test: &str, then: &Value) -> (Flow, App) {
    let one = vec![field(0, "Which name?", &["Ann", "Bob"], false)];
    let [call, form] = asks("q1", one, json!([{ "answer": {}, "do": then }]));
    let (flow, mut app) = started(
        test,
        &[
            json!([steered("injected"), call, form]),
            json!([steered("injected")]),
        ],
        &json!([says("m9", "On I go."), { "reply": { "stopReason": "end_turn" } }]),
    );
    send(&mut app, "before");
    app.wait_for("the question", |state| !state["request"].is_null());
    send(&mut app, "meanwhile");
    shows(&mut app, "〉meanwhile");
    app.wait_for("both in the turn", |_| {
        read(&flow, "_session/steering").len() == 2
    });
    (flow, app)
}

/// A decline ends the turn: oso does not start it again for what it left unread, and the person's next message goes.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_declined_question_leaves_unread_messages_and_sends_nothing() {
    let ends = json!({ "reply_to": { "method": "session/prompt",
        "result": { "stopReason": "cancelled" } } });
    let (flow, mut app) = asked(
        "opencode-steer-declined",
        &json!([came("q1", "failed"), ends]),
    );
    open(&mut app, 1);
    send_answer(&mut app, "C-c C-k");
    app.wait_for("the decline", |_| answers(&flow).len() == 1);
    // An answer leaves the person in the composer.
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "opencode may not have read this yet");
    for message in ["〉before", "〉meanwhile"] {
        assert_eq!(shown.matches(message).count(), 1, "{shown}");
    }
    app.wait_for("the turn over", |state| super::tracked(state) != "working");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(prompts(&flow).len(), 2, "no empty prompt");
    send(&mut app, "go on");
    let shown = shows(&mut app, "On I go.");
    assert!(!shown.contains("may not have read"), "{shown}");
    assert_eq!(prompts(&flow)[2..], ["go on"]);
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_answered_question_goes_on_and_reads_the_messages() {
    let (flow, mut app) = asked(
        "opencode-steer-answered",
        &json!([came("q1", "completed"), says("m3", "I read both."), ends()]),
    );
    open(&mut app, 1);
    // A pick answers the only question.
    send_answer(&mut app, "1");
    app.wait_for("the answer", |_| answers(&flow).len() == 1);
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "I read both.");
    assert!(!shown.contains("read this"), "{shown}");
    app.wait_for("the turn over", |state| super::tracked(state) != "working");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(prompts(&flow).len(), 2, "no empty prompt");
    exit(app);
}

/// The turn ends in the oso after, which cannot tell whether the message was read: it shows it once, says so, and
/// sends nothing.
fn unread_over(test: &str, goes: Goes) {
    let (flow, mut old) = started(
        test,
        &[json!([steered("injected"), { "wait_for": "end" }, ends()])],
        &json!([{ "reply": { "stopReason": "end_turn" } }]),
    );
    // Its plugin connects again, and says that the turn runs.
    flow.scratch.write("again", b"");
    let running = json!([CONVERSATION]).to_string();
    flow.scratch.write("running", running.as_bytes());
    send(&mut old, "wait for me");
    shows(&mut old, "〉wait for me");
    let plugged = plugged(&flow);
    let (_old, mut new) = next(&flow, old, goes);
    shows(&mut new, "This takes long.");
    plugged.again(&mut new);
    flow.scratch.write("end", b"");
    let shown = shows(&mut new, "opencode may not have read this yet");
    assert_eq!(shown.matches("〉wait for me").count(), 1, "{shown}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(prompts(&flow).len(), 2, "no empty prompt");
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unread_message_is_shown_after_a_crash_and_nothing_is_sent() {
    unread_over("opencode-steer-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unread_message_is_shown_after_a_restart_and_nothing_is_sent() {
    unread_over("opencode-steer-restart", Goes::Restart);
}
