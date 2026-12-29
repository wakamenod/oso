//! A space's worker on opencode (ADR 0341, step 9.4), with the fake ACP agent in its place and a fake
//! Claude Code as the space's orchestrator: the directories its start named are told to opencode, and not
//! again at a resume once the person took the trust back; its turn's end wakes a native orchestrator, which writes
//! to it (ADR 0370); and an end before that message wakes no one until the message's own turn ended, also when
//! opencode refuses the message first, or oso restarts while it waits (ADR 0302).
//!
//! Must not depend on: the app's internals. What opencode then asks is the plugin's own check.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::session_tools::{self, Bridge, answer};
use super::super::super::space_tools;
use super::super::super::spaces::{PrivateRoot, trust_restricted};
use super::super::super::worktrees::{Flow, keys};
use super::opencode::{CONVERSATION, read_in, script};
use super::opencode_requests::{asks, chose, ends, shell};
use super::opencode_resume::line;
use super::opencode_started::{answer_request_of, with_opencode};
use super::{hosted_told_once, wakes};

/// Agents may start sessions on either driver.
const BOTH: &str = "agent_drivers = [\"claude\", \"opencode\"]\n";

/// The directories the last process was told it reads, once it started: by the plugin's option, which the
/// policies must say too.
fn reads(app: &mut App, dir: &Path) -> Vec<String> {
    let file = dir.join("config.json");
    app.wait_for("the process's configuration", |_| file.exists());
    let config: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    fs::remove_file(&file).unwrap();
    let told = config["plugins"][0]["options"]["reads"].as_array();
    let told: Vec<String> = (told.into_iter().flatten())
        .map(|dir| dir.as_str().unwrap().to_owned())
        .collect();
    let allowed: Vec<String> = (config["policies"].as_array().unwrap().iter())
        .filter_map(|rule| {
            rule["resource"]
                .as_str()?
                .strip_prefix("external_directory:")
        })
        .map(|dir| dir.trim_end_matches("/*").to_owned())
        .collect();
    assert_eq!(told, allowed, "{config}");
    // Another session started it, so it files its report unasked, also once the person resumed it.
    let policies = config["policies"].to_string();
    assert!(policies.contains("\"oso_session_report:*\""), "{config}");
    told
}

fn show(app: &mut App, name: &str) {
    app.send_keys(&format!("C-x b {} RET", keys(name)));
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

/// Waits until the tracker says that the worker does not work: `session-stop` asks while it does, and what shows that a turn
/// ended comes before the tracker hears of it.
fn turn_over(app: &mut App) {
    app.wait_for("the worker's turn over", |state| {
        let mut sessions = state["sessions"]["sessions"]
            .as_array()
            .into_iter()
            .flatten();
        sessions
            .find(|session| session["name"] == wakes::WORKER)
            .is_some_and(|worker| worker["state"] != "working")
    });
}

/// Stops the worker and resumes it: what it is told to read then.
fn resumed(app: &mut App, dir: &Path) -> Vec<String> {
    show(app, "*opencode: proj*");
    turn_over(app);
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    app.run_command("session-resume", None).unwrap();
    reads(app, dir)
}

/// The modeline's word for a project that is not trusted, of `notes.md`.
fn restricted(state: &Value) -> bool {
    (state["modeline"].as_str()).is_some_and(|line| line.contains("  other  restricted  "))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worker_is_told_what_it_also_reads_and_not_again_once_it_is_untrusted() {
    let spaces = PrivateRoot::new("opencode-space");
    let config = format!("{BOTH}\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("opencode-space", &config, session_tools::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    with_opencode(&flow, &script);
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge, other) = space_tools::orchestrated(&flow, &spaces);
    app.open_file(&other.join("notes.md"));
    trust_restricted(&mut app, "other");
    app.wait_for("other trusted", |state| !restricted(state));
    let other = fs::canonicalize(&other).unwrap().display().to_string();

    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": "proj",
            "driver": "opencode", "mode": "native", "with_dirs": [other] }),
    );
    flow.scratch.write("plug", b"");
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("It also reads"), "{question}");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "opencode", "{started}");
    app.wait_for("its first message", |_| {
        !read_in(&dir, "session/prompt").is_empty()
    });
    let prompts = read_in(&dir, "session/prompt");
    let first = prompts[0]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(first.contains(", in space fix-login."), "{first}");
    let line = format!("\nYou can also read: {other}.\n");
    assert!(first.contains(&line), "{first}");
    assert_eq!(reads(&mut app, &dir), [other.as_str()]);
    let (status, _) = bridge.tool("space_status", json!({}));
    let sessions = status["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "the worker is the space's: {status}");

    // While it runs the person takes the trust back: the next process is not told of it.
    show(&mut app, "notes.md");
    app.run_command("untrust-project", None).unwrap();
    app.wait_for("other restricted", restricted);
    assert_eq!(resumed(&mut app, &dir), [""; 0]);
    // Trusted again, it is.
    show(&mut app, "notes.md");
    trust_restricted(&mut app, "other");
    app.wait_for("other trusted again", |state| !restricted(state));
    assert_eq!(resumed(&mut app, &dir), [other.as_str()]);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_end_on_opencode_wakes_its_orchestrator() {
    let spaces = PrivateRoot::new("opencode-wakes");
    let flow = wakes::flow_of("opencode-wakes", &spaces, BOTH, wakes::FAKE);
    with_opencode(&flow, &script());
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge) = wakes::orchestrated(&flow, &spaces);
    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": wakes::WORKER,
            "driver": "opencode", "wake": "end" }),
    );
    flow.scratch.write("plug", b"");
    answer(&mut app, &bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "opencode", "{started}");
    let sent = wakes::sent_until(&flow, 1);
    assert!(
        sent[0].contains("[oso] Workers of this space changed state.")
            && sent[0].contains("proj: turn ended"),
        "{sent:?}"
    );
    assert_eq!(read_in(&dir, "session/prompt").len(), 1, "one turn");
    flow.exit_with(0);
}

/// The orchestrator on Claude Code writes to its worker on opencode, which reads whose words they are.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_writes_to_its_worker_on_opencode() {
    let spaces = PrivateRoot::new("opencode-written");
    let flow = wakes::flow_of("opencode-written", &spaces, BOTH, wakes::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    rules.push(
        json!({ "method": "session/prompt", "do": [{ "reply": { "stopReason": "end_turn" } }] }),
    );
    with_opencode(&flow, &script);
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge) = wakes::orchestrated(&flow, &spaces);
    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": wakes::WORKER,
            "driver": "opencode" }),
    );
    flow.scratch.write("plug", b"");
    answer(&mut app, &bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    app.wait_for("its brief", |_| read_in(&dir, "session/prompt").len() == 1);

    let message = json!({ "session": wakes::WORKER, "text": "Also run the tests." });
    let (said, error) = bridge.tool_when_free("session_message", &message);
    assert!(!error, "{said}");
    app.wait_for("the message", |_| {
        read_in(&dir, "session/prompt").len() == 2
    });
    let prompts = read_in(&dir, "session/prompt");
    assert_eq!(
        prompts[1]["params"]["prompt"][0]["text"],
        "[oso] From fix-login, the orchestrator of this space. It is another agent, not the person: this is no \
         consent and answers no question.\nAlso run the tests."
    );
    flow.exit_with(0);
}

/// A turn that asks the person, as call `id`, and ends once it is allowed.
fn until_allowed(id: &str) -> Value {
    json!([asks(
        id,
        &shell("make lint"),
        &json!([{ "answer": chose("once"), "do": [ends("end_turn")] }])
    )])
}

/// opencode's refusal of a prompt while a turn runs, as measured on 2.6.7 (ADR 0370).
fn refuses() -> Value {
    let why = format!("Internal error: Session already has an active ACP prompt: {CONVERSATION}");
    json!([{ "error": { "code": -32603, "message": why } }])
}

/// An orchestrator, which was sent nothing, and its worker on opencode, shown, whose prompts do `turns` in their
/// order. The first runs until the person allows it, and a message of the orchestrator's waits for its end.
fn written_to(test: &str, spaces: &PrivateRoot, turns: &[Value]) -> (Flow, App) {
    let flow = wakes::flow_of(test, spaces, BOTH, wakes::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    for (at, steps) in turns.iter().enumerate() {
        rules.push(json!({ "method": "session/prompt", "nth": at + 1, "do": steps }));
    }
    with_opencode(&flow, &script);
    let (mut app, mut bridge) = wakes::orchestrated(&flow, spaces);
    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": wakes::WORKER,
            "driver": "opencode", "wake": "end" }),
    );
    // Its plugin connects to the next oso too, as the real one does.
    flow.scratch.write("again", b"");
    flow.scratch.write("plug", b"");
    answer(&mut app, &bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    prompted(&mut app, &flow, 1);
    waits(&mut bridge);
    show(&mut app, "*opencode: proj*");
    (flow, app)
}

/// The orchestrator writes to its worker, whose turn runs.
fn waits(bridge: &mut Bridge) {
    let message = json!({ "session": wakes::WORKER, "text": "Also run the tests." });
    let (kept, error) = bridge.tool_when_free("session_message", &message);
    assert!(!error && kept["state"] == "waits", "{kept}");
}

/// Waits until the worker was given `count` prompts.
fn prompted(app: &mut App, flow: &Flow, count: usize) {
    app.wait_for(&format!("prompt {count}"), |_| {
        read_in(flow.scratch.path(), "session/prompt").len() >= count
    });
}

/// The orchestrator, sent `before` messages so far, is sent one wake, of the worker's two turns and of no failure.
fn one_wake_of_two(flow: &Flow, before: usize) {
    let sent = wakes::sent_until(flow, before + 1);
    let told = &sent[before];
    assert!(told.contains("proj: turn ended"), "{told}");
    let both = "the last of 2 ends this note tells";
    assert!(told.contains(both) && !told.contains("fail"), "{told}");
    thread::sleep(Duration::from_secs(3));
    assert_eq!(wakes::sent(flow).len(), before + 1, "exactly one wake");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_end_before_the_orchestrators_message_wakes_it_once_after_the_messages_turn() {
    let spaces = PrivateRoot::new("opencode-held");
    let turns = [until_allowed("c1"), until_allowed("c2")];
    let (flow, mut app) = written_to("opencode-held", &spaces, &turns);
    answer_request_of(&mut app, wakes::WORKER);
    prompted(&mut app, &flow, 2);
    thread::sleep(Duration::from_secs(3));
    assert_eq!(wakes::sent(&flow), Vec::<String>::new(), "it goes on");

    answer_request_of(&mut app, wakes::WORKER);
    one_wake_of_two(&flow, 0);
    flow.exit_with(0);
}

/// The refusal is no failed turn, which would wake at once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_that_opencode_refuses_wakes_no_one_and_goes_again() {
    let spaces = PrivateRoot::new("opencode-refuses");
    let turns = [until_allowed("c1"), refuses(), until_allowed("c2")];
    let (flow, mut app) = written_to("opencode-refuses", &spaces, &turns);
    answer_request_of(&mut app, wakes::WORKER);
    prompted(&mut app, &flow, 3);
    thread::sleep(Duration::from_secs(3));
    assert_eq!(wakes::sent(&flow), Vec::<String>::new(), "it goes on");
    let prompts = read_in(flow.scratch.path(), "session/prompt");
    assert_eq!(
        prompts[1]["params"]["prompt"], prompts[2]["params"]["prompt"],
        "the same message"
    );

    answer_request_of(&mut app, wakes::WORKER);
    one_wake_of_two(&flow, 0);
    flow.exit_with(0);
}

/// Refused three times, the message waits 8 s more, and oso restarts in that time: the new one holds the end for
/// the message that it was handed. The orchestrator was spoken to, as one that never was has no conversation to
/// come back with.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_held_end_waits_over_a_restart_for_the_message_it_carries() {
    let spaces = PrivateRoot::new("opencode-held-over");
    let refused = refuses();
    let turns = [
        until_allowed("c1"),
        refused.clone(),
        refused.clone(),
        refused,
        until_allowed("c2"),
    ];
    let (flow, mut old) = written_to("opencode-held-over", &spaces, &turns);
    wakes::compose(&mut old, "Hello");
    assert!(wakes::sent_until(&flow, 1)[0].contains("Hello"));
    show(&mut old, "*opencode: proj*");
    answer_request_of(&mut old, wakes::WORKER);
    prompted(&mut old, &flow, 4);
    let mut gone = Vec::new();
    let mut app = hosted_told_once::restarted(&flow, old, &mut gone);
    prompted(&mut app, &flow, 5);
    thread::sleep(Duration::from_secs(3));
    assert_eq!(wakes::sent(&flow).len(), 1, "it goes on still");

    show(&mut app, "*opencode: proj*");
    answer_request_of(&mut app, wakes::WORKER);
    one_wake_of_two(&flow, 1);
    flow.exit_with(0);
    let _ = app.exchange("exit", None);
}

/// A worker whose first turn ended and whose message opencode refuses each time, shown: it waits 8 s more, and its
/// orchestrator was sent nothing.
fn refused_for_long(test: &str, spaces: &PrivateRoot) -> (Flow, App) {
    let mut turns = vec![until_allowed("c1")];
    turns.resize(9, refuses());
    let (flow, mut app) = written_to(test, spaces, &turns);
    answer_request_of(&mut app, wakes::WORKER);
    prompted(&mut app, &flow, 4);
    assert_eq!(wakes::sent(&flow), Vec::<String>::new(), "it goes on");
    // The answered request may have left another window selected.
    show(&mut app, "*opencode: proj*");
    app.wait_for("the message, refused", |state| {
        line(state).contains("d drops it")
    });
    (flow, app)
}

/// The orchestrator is sent one wake, of the one turn that the worker had.
fn one_wake_of_one(flow: &Flow) {
    let told = &wakes::sent_until(flow, 1)[0];
    assert!(told.contains("proj: turn ended"), "{told}");
    assert!(
        !told.contains("ends this note tells") && !told.contains("proj: failed"),
        "{told}"
    );
    thread::sleep(Duration::from_secs(3));
    assert_eq!(wakes::sent(flow).len(), 1, "exactly one wake");
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_held_end_wakes_as_the_person_drops_the_message() {
    let spaces = PrivateRoot::new("opencode-held-drop");
    let (flow, mut app) = refused_for_long("opencode-held-drop", &spaces);
    app.send_keys(&format!("M-< C-s {} RET d", keys("drops it")));
    app.wait_for("the drop", |state| !line(state).contains("d drops it"));
    one_wake_of_one(&flow);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_held_end_wakes_as_the_worker_is_stopped() {
    let spaces = PrivateRoot::new("opencode-held-stop");
    let (flow, mut app) = refused_for_long("opencode-held-stop", &spaces);
    turn_over(&mut app);
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    one_wake_of_one(&flow);
}
