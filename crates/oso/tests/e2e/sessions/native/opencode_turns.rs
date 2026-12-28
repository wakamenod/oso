//! The turns that opencode starts itself, and a prompt it does not answer (ADR 0341, step 6.8), with
//! the fake ACP agent and its plugin in their place.
//!
//! Must not depend on: the app's internals; the orders in which a turn's word can come have their own
//! tests. No flow runs a real opencode.

use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{CONVERSATION, read, script, send_long, started_with, update};
use super::{Flow, text, tracked};

/// Has the plugin say, as its line number `nth`, that `session`'s turn is `what`.
pub(super) fn says(flow: &Flow, nth: usize, session: &str, what: &str) {
    let line = json!({ "type": format!("session.execution.{what}"), "session": session });
    // Whole at once, as the plugin reads it as soon as it is there.
    let part = flow.scratch.write("part", format!("{line}\n").as_bytes());
    fs::rename(part, flow.scratch.path().join(format!("say-{nth}"))).unwrap();
}

/// What oso told the plugin.
fn told(flow: &Flow) -> Vec<Value> {
    let told = fs::read_to_string(flow.scratch.path().join("told")).unwrap_or_default();
    (told.lines())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// A session whose first message was answered, and whose agent writes a text of a turn of its own a
/// moment later.
fn answered(test: &str) -> (Flow, App) {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    let first = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/prompt" && rule["nth"] == 1)
        .unwrap();
    let later = json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m9",
        "content": { "type": "text", "text": "I looked once more." } });
    let steps = first["do"].as_array_mut().unwrap();
    steps.extend([json!({ "sleep_ms": 1500 }), update(&later)]);
    let (flow, mut app) = started_with(test, &script);
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    (flow, app)
}

fn modeline(state: &Value) -> &str {
    state["modeline"].as_str().unwrap_or_default()
}

fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// A command that failed says so on its row, though opencode calls it completed; a search that found nothing
/// does not.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_command_that_failed_says_so_and_a_search_that_found_nothing_does_not() {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    let second = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/prompt" && rule["nth"].is_null())
        .unwrap();
    let ran = |id: &str, command: &str, exit: i64| {
        let mut call = json!({ "sessionUpdate": "tool_call", "toolCallId": id, "name": "shell" });
        call["title"] = json!(command);
        call["kind"] = json!("execute");
        call["status"] = json!("completed");
        call["rawInput"] = json!({ "command": command });
        call["rawOutput"] = json!({ "metadata": { "status": "completed", "exit": exit } });
        update(&call)
    };
    let steps = second["do"].as_array_mut().unwrap();
    steps.splice(0..0, [ran("c1", "exit 3", 3), ran("c2", "rg none", 1)]);
    let (flow, mut app) = started_with("opencode-exit", &script);
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the commands", |state| text(state).contains("rg none"));
    let row = |command: &str| {
        let shown = text(&state);
        let row = shown.lines().find(|line| line.contains(command));
        row.unwrap_or_else(|| panic!("no {command}: {shown}"))
            .to_owned()
    };
    assert!(row("exit 3").contains("error"), "{state}");
    assert!(!row("rg none").contains("error"), "{state}");
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_waits_for_a_turn_opencode_started_itself_and_goes_once_it_ends() {
    let (flow, mut app) = answered("opencode-own-turn");
    says(&flow, 1, CONVERSATION, "started");
    app.wait_for("the text of its own turn", |state| {
        text(state).contains("I looked once more.")
    });
    app.send_keys("i");
    app.wait_for("the composer", super::in_composer);
    app.send_keys("n e x t");
    app.send_keys("C-c C-c");
    app.wait_for("the message queued", |state| {
        state["echo"].to_string().contains("Queued as 1")
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(read(&flow, "session/prompt").len(), 1);

    says(&flow, 2, CONVERSATION, "succeeded");
    app.wait_for("the message sent", |_| {
        read(&flow, "session/prompt").len() == 2
    });
    assert_eq!(told(&flow), Vec::<Value>::new());
    exit(app);
}

/// A turn of opencode's own is over once nothing more came of it for a moment, which is a time alone: no event
/// says it. So nothing is asked of the app meanwhile, and another file is shown, as a frame of the session's
/// moving mark would be an event too.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_of_its_own_ends_when_its_time_comes_and_no_event_does() {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    for nth in 1..=4 {
        let said = update(&json!({ "sessionUpdate": "agent_message_chunk",
            "messageId": format!("m{nth}"),
            "content": { "type": "text", "text": format!("Answer {nth}.") } }));
        rules.push(json!({ "method": "session/prompt", "nth": nth,
            "do": [said, { "reply": { "stopReason": "end_turn" } }] }));
    }
    let (flow, mut app) = started_with("opencode-times", &script);
    flow.scratch.write("plug", b"");
    for round in 1..=3 {
        app.wait_for("the message answered", |state| {
            text(state).contains(&format!("Answer {round}.")) && tracked(state) != "working"
        });
        says(&flow, 2 * round - 1, CONVERSATION, "started");
        app.wait_for("its own turn", |state| tracked(state) == "working");
        app.send_keys("i");
        app.wait_for("the composer", super::in_composer);
        app.send_keys("n e x t");
        app.send_keys("C-c C-c");
        app.wait_for("the message queued", |state| {
            state["echo"].to_string().contains("Queued as 1")
        });
        show(&mut app, "notes.md");
        // What the move itself brings comes within a second.
        std::thread::sleep(Duration::from_secs(2));
        says(&flow, 2 * round, CONVERSATION, "succeeded");
        let since = Instant::now();
        while read(&flow, "session/prompt").len() == round {
            let waited = since.elapsed();
            assert!(
                waited < Duration::from_secs(10),
                "end {round} brought no message"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        show(&mut app, "*opencode: proj*");
    }
    exit(app);
}

/// Shows buffer `name` where the session was.
fn show(app: &mut App, name: &str) {
    app.send_keys(&format!("C-x b {} RET", keys(name)));
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_interrupt_reaches_a_turn_opencode_started_itself_by_the_plugin() {
    let (flow, mut app) = answered("opencode-own-interrupt");
    says(&flow, 1, CONVERSATION, "started");
    app.wait_for("the text of its own turn", |state| {
        text(state).contains("I looked once more.")
    });
    app.send_keys("C-c C-k");
    app.wait_for("the interrupt", |_| !told(&flow).is_empty());
    says(&flow, 2, CONVERSATION, "interrupted");
    let state = app.wait_for("the interrupted turn", |state| {
        text(state).contains("✗ interrupted")
    });
    assert!(!modeline(&state).contains("stopped"), "{state}");
    let told = told(&flow);
    assert!(
        (told.iter()).all(|line| *line == json!({ "interrupt": CONVERSATION })),
        "{told:?}"
    );
    assert_eq!(read(&flow, "session/cancel"), Vec::<Value>::new());
    exit(app);
}

/// Its turn is over, as the plugin says, and opencode never answers the prompt.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_prompt_with_no_answer_is_cancelled_and_its_turn_ended_as_the_plugin_said() {
    let (flow, mut app) = answered("opencode-unanswered");
    app.wait_for("the agent's last text", |state| {
        text(state).contains("I looked once more.")
    });
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    says(&flow, 1, CONVERSATION, "started");
    let since = Instant::now();
    says(&flow, 2, CONVERSATION, "succeeded");
    app.wait_for("the cancel", |_| read(&flow, "session/cancel").len() == 1);
    assert!(since.elapsed() >= Duration::from_secs(2), "not at once");
    // The session takes the next message, and nobody interrupted anything.
    send_long(&mut app, &flow, "and now");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        text(state).contains("This takes long.")
    });
    assert!(!text(&state).contains("interrupted"), "{state}");
    assert_eq!(told(&flow), Vec::<Value>::new());
    exit(app);
}

/// oso's exit has the plugin stop a turn that opencode started itself; one that is over is told nothing.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn osos_exit_stops_a_turn_opencode_started_itself_by_the_plugin() {
    for (test, over) in [("opencode-own-exit", false), ("opencode-own-over", true)] {
        let (flow, mut app) = answered(test);
        says(&flow, 1, CONVERSATION, "started");
        app.wait_for("the text of its own turn", |state| {
            text(state).contains("I looked once more.")
        });
        if over {
            // A message that waits goes once it is over, so oso heard of the end.
            app.send_keys("i");
            app.wait_for("the composer", super::in_composer);
            app.send_keys("n e x t");
            app.send_keys("C-c C-c");
            says(&flow, 2, CONVERSATION, "succeeded");
            app.wait_for("the message sent", |_| {
                read(&flow, "session/prompt").len() == 2
            });
        }
        exit(app);
        let stops = match over {
            true => Vec::new(),
            false => vec![json!({ "interrupt": CONVERSATION })],
        };
        assert_eq!(told(&flow), stops, "{test}");
    }
}

/// A subagent's turn, which outlives the session's own.
pub(super) const CHILD: &str = "ses_child";

/// The session works until its last subagent ends, though its own turn was answered, and is done then.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_is_done_only_once_its_last_subagent_ends() {
    let (flow, mut app) = answered("opencode-child-done");
    app.wait_for("the agent's last text", |state| {
        text(state).contains("I looked once more.")
    });
    says(&flow, 1, CHILD, "started");
    app.wait_for("the subagent's work", |state| tracked(state) == "working");
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    app.send_keys("C-c C-k");
    app.wait_for("the turn interrupted", |state| {
        text(state).contains("✗ interrupted")
    });
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(tracked(&app.state()), "working");
    says(&flow, 2, CHILD, "succeeded");
    app.wait_for("the end", |state| tracked(state) != "working");
    exit(app);
}

/// oso's exit stops a subagent's turn, which the end of its parent's does not, beside a prompt or alone.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn osos_exit_stops_a_subagents_turn_too() {
    for (test, prompted) in [
        ("opencode-child-exit", false),
        ("opencode-child-both", true),
    ] {
        let (flow, mut app) = answered(test);
        says(&flow, 1, CHILD, "started");
        app.wait_for("the subagent's work", |state| tracked(state) == "working");
        if prompted {
            send_long(&mut app, &flow, "take long");
            says(&flow, 2, CONVERSATION, "started");
        }
        exit(app);
        assert_eq!(told(&flow), [json!({ "interrupt": CHILD })], "{test}");
        assert_eq!(
            read(&flow, "session/cancel").len(),
            usize::from(prompted),
            "{test}"
        );
    }
}

/// With a turn of its own the first `C-c C-k` is that turn's, and the next, with none, the subagent's.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_interrupt_with_no_turn_of_its_own_stops_the_subagent() {
    let (flow, mut app) = answered("opencode-child-interrupt");
    app.wait_for("the agent's last text", |state| {
        text(state).contains("I looked once more.")
    });
    says(&flow, 1, CHILD, "started");
    app.wait_for("the subagent's work", |state| tracked(state) == "working");
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    app.send_keys("C-c C-k");
    app.wait_for("the turn interrupted", |state| {
        text(state).contains("✗ interrupted")
    });
    assert_eq!(told(&flow), Vec::<Value>::new(), "the subagent goes on");

    app.send_keys("C-c C-k");
    let state = app.wait_for("the subagent told", |_| !told(&flow).is_empty());
    assert!(
        state["echo"].to_string().contains("Stopping the subagents"),
        "{state}"
    );
    says(&flow, 2, CHILD, "interrupted");
    app.wait_for("the end", |state| tracked(state) != "working");
    app.send_keys("C-c C-k");
    app.wait_for("nothing left to interrupt", |state| {
        state["echo"].to_string().contains("No turn runs")
    });
    assert_eq!(told(&flow), [json!({ "interrupt": CHILD })]);
    assert_eq!(read(&flow, "session/cancel").len(), 1);
    exit(app);
}
