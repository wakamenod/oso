//! A native session on opencode (ADR 0341, step 6.6), with the fake ACP agent in its place, and a
//! fake of oso's plugin that connects as opencode's server would have it: started by the agent's
//! own process.
//!
//! Must not depend on: the app's internals; the start's order, the plugin's word and the lines
//! have their own tests. No flow runs a real opencode.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::super::harness::{App, emergency_dir};
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, MESSAGE, in_composer, text};

pub(super) const CONVERSATION: &str = "ses_0000000000abcdefABCDEF0001";

/// `opencode`: the plugin's process first, whose parent is then the agent, as the script becomes it.
pub(super) const FAKE: &str = r#"#!/bin/sh
dir='DIR'
printf '%s\n' "$@" > "$dir/args.part"
mv "$dir/args.part" "$dir/args"
'AGENT' plug "$dir" < /dev/null > /dev/null 2>&1 &
exec 'AGENT' "$dir/script.json" "$@" 2> "$dir/read"
"#;

pub(super) fn update(update: &Value) -> Value {
    json!({ "notify": { "method": "session/update",
        "params": { "sessionId": CONVERSATION, "update": update } } })
}

/// What the agent does: its first turn is one reply, and a later one goes on until it is cancelled.
pub(super) fn script() -> Value {
    let reply = json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m1",
        "content": { "type": "text", "text": "There is one file." } });
    json!({ "log": true, "rules": [
        { "method": "initialize", "do": [{ "reply": { "protocolVersion": 1,
            "agentInfo": { "name": "OpenCode", "version": "2.6.7" }, "agentCapabilities": {} } }] },
        { "method": "session/new", "nth": 1, "do": [{ "error": { "code": -32603, "message": "x",
            "data": { "errorName": "CatalogNotReady" } } }] },
        { "method": "session/new", "do": [{ "reply": { "sessionId": CONVERSATION } }] },
        { "method": "session/prompt", "nth": 1, "do": [update(&reply),
            { "reply": { "stopReason": "end_turn" } }] },
        { "method": "session/prompt", "do": [update(&json!({
            "sessionUpdate": "agent_message_chunk", "messageId": "m2",
            "content": { "type": "text", "text": "This takes long." } }))] },
        { "method": "session/cancel", "do": [{ "reply_to": { "method": "session/prompt",
            "result": { "stopReason": "cancelled" } } }] },
    ] })
}

/// A flow whose new sessions run on the fake opencode, its project trusted, and a session started
/// with [`MESSAGE`] sent.
fn started(test: &str) -> (Flow, App) {
    started_with(test, &script())
}

/// [`started`], the agent doing what `script` says.
pub(super) fn started_with(test: &str, script: &Value) -> (Flow, App) {
    let (flow, mut app) = begun(test, script, FAKE);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    (flow, app)
}

/// A session begun on `fake`, with its composer selected and nothing written there.
fn begun(test: &str, script: &Value, fake: &str) -> (Flow, App) {
    begun_with(test, script, fake, "")
}

/// [`begun`], with `more` in `[sessions]`.
pub(super) fn begun_with(test: &str, script: &Value, fake: &str, more: &str) -> (Flow, App) {
    let flow = Flow::new(test);
    let dir = flow.scratch.path().display().to_string();
    let agent = env!("CARGO_BIN_EXE_fake-acp-agent");
    let fake = fake.replace("DIR", &dir).replace("AGENT", agent);
    let fake: PathBuf = flow.scratch.write("fake-opencode", fake.as_bytes());
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    flow.scratch
        .write("script.json", script.to_string().as_bytes());
    let config = fs::read_to_string(&flow.config).unwrap();
    let ours = format!("driver = \"opencode\"\nopencode = \"{}\"\n", fake.display());
    fs::write(&flow.config, config + &ours + more).unwrap();
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        !modeline(state).contains("restricted")
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    (flow, app)
}

fn modeline(state: &Value) -> &str {
    state["modeline"].as_str().unwrap_or_default()
}

/// The messages the agent read of `method`.
pub(super) fn read(flow: &Flow, method: &str) -> Vec<Value> {
    read_in(flow.scratch.path(), method)
}

/// [`read`], of the agent whose files are in `dir`.
pub(super) fn read_in(dir: &Path, method: &str) -> Vec<Value> {
    let read = fs::read_to_string(dir.join("read")).unwrap_or_default();
    (read.lines())
        .filter_map(|line| serde_json::from_str(line.strip_prefix("read: ")?).ok())
        .filter(|message: &Value| message["method"] == method)
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_on_opencode_takes_a_message_only_once_its_plugin_stands() {
    let (flow, mut app) = started("opencode-turn");
    assert_eq!(flow.wait_for_file("args").trim(), "acp");
    // Its configuration: everything asks, no approval is kept, and the person's own session has
    // opencode's tools.
    let config: Value = serde_json::from_str(&flow.wait_for_file("config.json")).unwrap();
    assert_eq!(config["plugins"][0]["options"]["hook"], true, "{config}");
    assert_eq!(config["plugins"].as_array().map(Vec::len), Some(1));
    // Refused once as not ready, the session was asked for again; and no message goes yet.
    app.wait_for("the second session/new", |_| {
        read(&flow, "session/new").len() >= 2
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(read(&flow, "session/prompt"), Vec::<Value>::new());

    flow.scratch.write("plug", b"");
    let state = app.wait_for("the reply", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("There is one file.")
    });
    assert!(text(&state).contains(MESSAGE), "{state}");
    let prompts = read(&flow, "session/prompt");
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert_eq!(prompts[0]["params"]["prompt"][0]["text"], MESSAGE);
    assert!(flow.wait_for_file("plugged").starts_with("true"));

    // The record names what it runs on and opencode's own name for the conversation. Its worker
    // writes it, and an exit does not wait for that.
    let state = emergency_dir(&flow.project);
    let record = state.parent().unwrap().join("sessions");
    app.wait_for("the session's line", |_| {
        let lines = fs::read_to_string(&record).unwrap_or_default();
        (lines.lines())
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|line| line["driver"] == "opencode" && line["conversation"] == CONVERSATION)
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();

    // The next oso knows what it ran on, and shows none of its turns yet.
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    app.send_keys(&format!("C-x b {} RET", keys("*claude: proj*")));
    app.wait_for("the session, stopped", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && text(state).contains("opencode keeps its conversation")
            && !text(state).contains("resumes it here")
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_on_opencode_ends_once_its_plugin_is_gone() {
    let (flow, mut app) = started("opencode-unplugged");
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    flow.scratch.write("unplug", b"");
    // It may come back for ten seconds.
    let state = app.wait_for("the session ended", |state| {
        modeline(state).contains("failed")
    });
    let shown = text(&state).replace('\n', " ");
    assert!(shown.contains("oso ended it"), "{shown}");
    assert!(!shown.contains("by a signal"), "{shown}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Sends `note` with `session-send`, from the transcript, and gives what oso said of it.
fn send_note(app: &mut App, note: &str) -> String {
    let asks = |state: &Value, what: &str| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|prompt| prompt.starts_with(what))
    };
    app.send_keys("C-c a m");
    app.wait_for("the session prompt", |state| asks(state, "Send to session"));
    app.send_keys(&format!("{} RET", keys("*claude: proj*")));
    app.wait_for("the note prompt", |state| asks(state, "Note"));
    app.send_keys(&format!("{} RET", keys(note)));
    let state = app.wait_for("what the send said", |state| {
        state["prompts"][0].is_null() && !state["echo"].is_null()
    });
    state["echo"].as_str().unwrap_or_default().to_owned()
}

/// opencode trims a message, so the space that keeps a note from being a command of Claude Code's
/// does not keep it from being one of opencode's: it does not go into the composer.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_note_opencode_would_run_as_a_command_is_not_put_into_the_composer() {
    let (flow, mut app) = started("opencode-note");
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    let said = send_note(&mut app, "/init is not it");
    assert!(
        said.contains("opencode may run this as a command"),
        "{said}"
    );
    let said = send_note(&mut app, "about /init");
    assert!(said.starts_with("Put into"), "{said}");
    let state = app.wait_for("the composer", in_composer);
    assert_eq!(text(&state), "about /init");
    assert_eq!(read(&flow, "session/prompt").len(), 1);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Sends `message` from the transcript, and waits until its turn is under way.
pub(super) fn send_long(app: &mut App, flow: &Flow, message: &str) {
    let before = read(flow, "session/prompt").len();
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(message));
    app.send_keys("C-c C-c");
    app.wait_for("the prompt", |_| {
        read(flow, "session/prompt").len() == before + 1
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_interrupt_and_a_stop_cancel_the_turn_and_a_restart_names_the_session() {
    let (flow, mut app) = started("opencode-stops");
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });

    // An interrupt is a cancel, and the process stays.
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-k");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the interrupted turn", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("✗ interrupted")
    });
    assert!(!modeline(&state).contains("stopped"), "{state}");
    assert_eq!(read(&flow, "session/cancel").len(), 1);

    // It cannot be carried, so a restart asks, idle as it is.
    app.run_command("oso-restart", None).unwrap();
    let state = app.wait_for("the question", |state| {
        !state["prompts"][0]["prompt"].is_null()
    });
    let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    let named = "*claude: proj* ends, as oso cannot carry a session on opencode yet";
    assert!(asked.starts_with(named), "{asked}");
    app.send_keys("n");

    // A stop cancels the turn too, before the process ends.
    app.wait_for("no question", |state| state["prompts"][0].is_null());
    send_long(&mut app, &flow, "take long again");
    app.run_command("session-stop", None).unwrap();
    app.wait_for("whether to stop it", |state| {
        !state["prompts"][0]["prompt"].is_null()
    });
    app.send_keys("y");
    app.send_keys("C-c C-o");
    app.wait_for("the session stopped", |state| {
        modeline(state).contains("stopped")
    });
    assert_eq!(read(&flow, "session/cancel").len(), 2);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// oso's exit cancels a turn under way before it ends the process; an idle session is written nothing.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn osos_exit_cancels_the_turn_under_way_and_nothing_else() {
    for (test, working) in [("opencode-exit-busy", true), ("opencode-exit-idle", false)] {
        let (flow, mut app) = started(test);
        flow.scratch.write("plug", b"");
        app.wait_for("the reply", |state| {
            text(state).contains("There is one file.")
        });
        if working {
            send_long(&mut app, &flow, "take long");
        }
        let _ = app.exchange("exit", None);
        app.wait_for_exit();
        assert_eq!(
            read(&flow, "session/cancel").len(),
            usize::from(working),
            "{test}"
        );
    }
}

/// [`script`], but for an agent that is not signed in.
fn signed_out() -> Value {
    let mut script = script();
    script["rules"][1] = json!({ "method": "session/new", "do": [{ "error": {
        "code": -32000, "message": "Authentication required" } }] });
    script
}

/// An `opencode` that exits with status 0 when it is told to end.
const CLEAN: &str = r#"#!/bin/sh
trap 'exit 0' TERM
exec 3<&0
'AGENT' 'DIR/script.json' "$@" 2> 'DIR/read' <&3 &
wait
"#;

/// Ended by oso, a session says why though it ended cleanly and was given nothing.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn why_opencode_did_not_start_stays_to_be_read_when_nothing_was_written() {
    let (_flow, mut app) = begun("opencode-refused-clean", &signed_out(), CLEAN);
    app.send_keys("C-c C-o");
    // Its process ended: `stopped`, as with status 0.
    let state = app.wait_for("the session, stopped", |state| {
        modeline(state).contains("stopped")
    });
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    assert!(
        text(&state).replace('\n', " ").contains("not signed in"),
        "{state}"
    );
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Refused, a session keeps what was written to it: its transcript says why and shows the message,
/// which `RET` takes back into the composer.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_is_there_to_take_back_when_opencode_is_not_signed_in() {
    let (flow, mut app) = started_with("opencode-signed-out", &signed_out());
    app.wait_for("why it did not start", |state| {
        let shown = text(state).replace('\n', " ");
        shown.contains("not signed in") && shown.contains(MESSAGE)
    });
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys("C-c C-q");
    app.wait_for("the queue", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    app.send_keys("RET");
    app.wait_for("the message in the composer", |state| {
        in_composer(state) && text(state).contains(MESSAGE)
    });
    assert_eq!(read(&flow, "session/prompt"), Vec::<Value>::new());
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
