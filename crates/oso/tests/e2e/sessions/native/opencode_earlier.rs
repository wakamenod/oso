//! The earlier turns of a session on opencode that ran on while oso did not (ADR 0341, step 7.4): read by a second
//! opencode, which is a copy of the fake ACP agent, started as opencode itself is.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::{App, process_exists};
use super::super::super::worktrees::keys;
use super::opencode::{CONVERSATION, begun_with, read, send_long, update};
use super::opencode_hosted::{Goes, another_with, exits, next, said};
use super::opencode_restart::{WATCHED, never_two, resumable, show, shows};
use super::opencode_resume::line;
use super::opencode_turns::says;
use super::{Flow, MESSAGE, text};

/// `opencode` that becomes a copy of the agent in the flow's directory, whose files there answer a second one.
const COPIED: &str = r#"mkdir -p "$dir/bin"
[ -e "$dir/bin/opencode" ] || cp 'AGENT' "$dir/bin/opencode"
exec "$dir/bin/opencode" "$dir/script.json" "$@" 2> "$dir/read""#;

const SECOND: &str = "And now";
const FAILED: &str = "Earlier messages could not be read. Press g to try again.";
const UPDATED: &str =
    "Earlier messages are not shown: opencode was updated after this session started.";

fn person(id: &str, words: &str) -> Value {
    let content = json!({ "type": "text", "text": words });
    update(&json!({
        "sessionUpdate": "user_message_chunk", "messageId": id, "content": content,
    }))
}

/// What the second opencode does: `answers` for the load.
fn reader(answers: &Value) -> Value {
    json!({ "log": true, "rules": [
        { "method": "initialize", "do": [{ "reply": { "protocolVersion": 1,
            "agentInfo": { "name": "OpenCode", "version": "2.6.7" }, "agentCapabilities": {} } }] },
        { "method": "session/load", "do": answers },
    ] })
}

/// The conversation as opencode has it once the flow lets it [`reads`]: the turn before, and what the one under way
/// said so far.
fn conversation() -> Value {
    json!([
        { "wait_for": "reads" },
        person("u1", MESSAGE),
        said("m1", "There is one file."),
        person("u2", SECOND),
        said("m2", "First half."),
        { "reply": {} },
    ])
}

/// A session with a turn that is over and a second under way, which says its second half once the flow has it
/// [`go_on`]; the second opencode does `answers`, and says that it is `version`.
fn at_work(test: &str, answers: &Value, version: &str) -> (Flow, App) {
    let mut script = resumable();
    let rules = script["rules"].as_array_mut().unwrap();
    let second = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/prompt" && rule["nth"].is_null())
        .unwrap();
    second["do"] = json!([
        said("m2", "First half."),
        { "wait_for": "go-on" },
        said("m3", "Second half."),
        { "reply": { "stopReason": "end_turn" } },
    ]);
    let (flow, mut app) = begun_with(test, &script, &WATCHED.replace("RUN", COPIED), "");
    flow.scratch.write("plug", b"");
    flow.scratch.write("again", b"");
    answer(&flow, answers);
    (flow.scratch).write("bin/version", format!("opencode v{version}\n").as_bytes());
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    shows(&mut app, "There is one file.");
    send_long(&mut app, &flow, SECOND);
    let running = json!([CONVERSATION]).to_string();
    flow.scratch.write("running", running.as_bytes());
    app.send_keys("C-c C-o");
    shows(&mut app, "First half.");
    (flow, app)
}

/// The turn under way goes on.
fn go_on(flow: &Flow) {
    flow.scratch.write("go-on", b"");
}

/// The second opencode, which waits, gives the conversation.
fn reads(flow: &Flow) {
    flow.scratch.write("bin/reads", b"");
}

fn answer(flow: &Flow, answers: &Value) {
    let script = reader(answers).to_string();
    flow.scratch.write("bin/reader.json", script.as_bytes());
}

/// The methods that the second opencodes read, in order.
fn asked(flow: &Flow) -> Vec<String> {
    let read = fs::read_to_string(flow.scratch.path().join("bin/reader.read")).unwrap_or_default();
    (read.lines())
        .filter_map(|line| serde_json::from_str::<Value>(line.strip_prefix("read: ")?).ok())
        .map(|message| message["method"].as_str().unwrap_or("an answer").to_owned())
        .collect()
}

/// `count` second opencodes ran, and none does now; the one at work was asked nothing.
fn all_ended(flow: &Flow, count: usize) {
    let pids = fs::read_to_string(flow.scratch.path().join("bin/reader.pids")).unwrap_or_default();
    let pids: Vec<u32> = pids.lines().map(|pid| pid.parse().unwrap()).collect();
    assert_eq!(pids.len(), count);
    let until = Instant::now() + Duration::from_secs(10);
    while pids.iter().any(|pid| process_exists(*pid)) {
        assert!(Instant::now() < until, "{pids:?} run on");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(read(flow, "session/load"), Vec::<Value>::new());
    assert_eq!(read(flow, "session/resume"), Vec::<Value>::new());
    never_two(flow, 1);
}

/// The turn under way comes to its end in `app`, which ends then.
fn ends_whole(flow: &Flow, mut app: App) {
    go_on(flow);
    app.send_keys("M->");
    shows(&mut app, "Second half.");
    exits(app);
}

/// Each part of the conversation shows once, in its order.
fn whole(shown: &str) {
    let parts = [MESSAGE, "There is one file.", SECOND, "First half."];
    let places: Vec<usize> = (parts.iter())
        .map(|part| {
            assert_eq!(shown.matches(part).count(), 1, "{part}: {shown}");
            shown.find(part).unwrap()
        })
        .collect();
    assert!(places.is_sorted(), "{places:?}: {shown}");
}

/// The second opencode read the conversation, and what it said was taken in.
fn was_read(flow: &Flow) {
    let until = Instant::now() + Duration::from_secs(10);
    while asked(flow).len() < 2 {
        assert!(Instant::now() < until, "it was not asked");
        std::thread::sleep(Duration::from_millis(50));
    }
    all_ended(flow, 1);
    std::thread::sleep(Duration::from_millis(500));
}

/// The transcript from its start, once `words` are in it: what comes in above does not move what is in view.
fn above(app: &mut App, words: &str) -> String {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        app.send_keys("M-<");
        let shown = line(&app.state());
        if shown.contains(words) {
            return shown;
        }
        assert!(Instant::now() < until, "no {words}: {shown}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The earlier turn comes in above the one at work, which goes on; what is in view does not move, at the
/// buffer's start.
fn comes_in(test: &str, goes: Goes) {
    let (flow, old) = at_work(test, &conversation(), "2.6.7");
    let (_old, mut new) = next(&flow, old, goes);
    shows(&mut new, "First half.");
    new.send_keys("M-<");
    let before = text(&new.state());
    assert!(
        !before.contains("There is one file."),
        "too early: {before}"
    );
    reads(&flow);
    was_read(&flow);
    let after = text(&new.state());
    assert_eq!(after.lines().next(), before.lines().next(), "{after}");
    assert!(!after.contains("There is one file."), "it moved: {after}");
    // It is above.
    new.send_keys("M-<");
    whole(&shows(&mut new, "There is one file."));
    go_on(&flow);
    new.send_keys("M->");
    whole(&shows(&mut new, "Second half."));
    assert_eq!(asked(&flow), ["initialize", "session/load"]);
    all_ended(&flow, 1);
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn earlier_turns_on_opencode_come_in_above_after_a_crash() {
    comes_in("ocearlier-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn earlier_turns_on_opencode_come_in_above_over_a_restart() {
    comes_in("ocearlier-restart", Goes::Restart);
}

/// The takeover takes long, and its plugin is back before that is over: its earlier turn comes in all the same, and
/// what the plugin says is heard, as the next message goes.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn earlier_turns_on_opencode_come_in_when_its_plugin_is_back_first() {
    let (flow, old) = at_work("ocearlier-plugin", &conversation(), "2.6.7");
    reads(&flow);
    old.crash();
    let long = [("OSO_DEV_HOST_PAST_DELAY_MS", OsStr::new("4000"))];
    let mut new = another_with(&flow, &long);
    show(&mut new);
    whole(&above(&mut new, "There is one file."));
    all_ended(&flow, 1);
    go_on(&flow);
    new.send_keys("M->");
    whole(&shows(&mut new, "Second half."));
    says(&flow, 1, CONVERSATION, "succeeded");
    send_long(&mut new, &flow, "And then");
    exits(new);
}

/// A load that fails leaves the live turn and says how to try again, which then shows them.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn earlier_turns_on_opencode_that_were_not_read_are_read_again_with_g() {
    let refused = json!([{ "error": { "code": -32603, "message": "x" } }]);
    let (flow, old) = at_work("ocearlier-again", &refused, "2.6.7");
    let (_old, mut new) = next(&flow, old, Goes::Crash);
    let shown = above(&mut new, FAILED);
    assert!(shown.contains("First half."), "{shown}");
    assert!(shown.find(FAILED) < shown.find(SECOND), "{shown}");
    all_ended(&flow, 1);
    answer(&flow, &conversation());
    new.send_keys("g");
    // The second reading waits meanwhile.
    let shown = line(&new.state());
    assert!(!shown.contains(FAILED), "{shown}");
    reads(&flow);
    new.wait_for("the second reading", |_| asked(&flow).len() == 4);
    all_ended(&flow, 2);
    std::thread::sleep(Duration::from_millis(500));
    new.send_keys("M-<");
    let shown = shows(&mut new, "There is one file.");
    whole(&shown);
    assert!(!shown.contains(FAILED), "{shown}");
    all_ended(&flow, 2);
    // Read, they are not read again.
    new.send_keys("g");
    new.wait_for("the echo", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("No earlier messages wait"))
    });
    all_ended(&flow, 2);
    ends_whole(&flow, new);
}

/// Of an opencode updated since, none is started: it could change the data that the one at work uses.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn earlier_turns_are_not_read_with_an_opencode_of_another_version() {
    let (flow, old) = at_work("ocearlier-updated", &conversation(), "2.6.8");
    let (_old, mut new) = next(&flow, old, Goes::Crash);
    let shown = above(&mut new, UPDATED);
    assert!(shown.contains("First half."), "{shown}");
    assert_eq!(asked(&flow), Vec::<String>::new());
    all_ended(&flow, 0);
    let shown = line(&new.state());
    assert!(!shown.contains("There is one file."), "{shown}");
    ends_whole(&flow, new);
}
