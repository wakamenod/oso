//! `C-c C-j` pressed again and again goes through all that waits (ADR 0315, "One key for all that
//! waits"): two native sessions' requests, and an agent's question that came after them. Each takes the
//! next key.
//!
//! Must not depend on: the app's internals; the order alone has its own tests.

use std::thread;

use serde_json::{Value, json};

use super::super::super::agent::{Agent, press_at_once};
use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask};
use super::point::end;
use super::request::Keyboard::Plain;
use super::request::keyboard;
use super::{Flow, MESSAGE, in_composer, sent};

const FIRST: &str = "*request: proj*";
const SECOND: &str = "*request: proj-2*";

/// The stream of both sessions: the message replayed, and a call.
fn stream(input: &Value) -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "b1", "name": "Bash", "input": input},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// How many sessions need input.
fn waiting(state: &Value) -> usize {
    (state["sessions"]["sessions"].as_array()).map_or(0, |sessions| {
        (sessions.iter())
            .filter(|session| {
                (session["state"].as_str()).is_some_and(|state| state.starts_with("needs"))
            })
            .count()
    })
}

/// `C-c C-j`, which goes to the request whose line is `line`.
fn goes_to(app: &mut App, line: &str) {
    app.send_keys("C-c C-j");
    app.wait_for(line, |state| state["buffer"]["name"] == line);
}

/// `C-c C-j`, which opens the agent's question.
fn goes_to_question(app: &mut App) {
    app.send_keys("C-c C-j");
    app.wait_for("the agent's question", |state| {
        (state["prompts"].as_array()).is_some_and(|prompts| prompts.len() == 1)
    });
}

/// Denies the request point is at, with the next key: again only while no frame showed it.
fn deny(app: &mut App) {
    loop {
        app.send_keys("n");
        let state = app.state();
        if state["request"]["refused"] != "Not drawn yet: press it again" {
            assert!(state["request"]["refused"].is_null(), "{state}");
            return;
        }
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn one_key_goes_through_all_that_waits() {
    let input = json!({"command": "make", "description": "Build it"});
    let flow = Flow::with("native-walk", CARDS_FAKE, &stream(&input));
    let asks = format!("{}\n", ask(2, "Bash", "b1", &input));
    flow.scratch.write("asks.jsonl", asks.as_bytes());
    let mut app = sent(&flow);
    // Listed, the first has started: `claude` offers the sessions of its directory (ADR 0333). While
    // one is still starting, it asks whether to start beside it instead.
    app.wait_for("the first session listed", |state| {
        (state["sessions"]["sessions"].as_array()).is_some_and(|sessions| sessions.len() == 1)
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the sessions here, a new one selected", |state| {
        let prompt = &state["prompts"][0];
        prompt["prompt"] == "Sessions in proj: "
            && prompt["completion"]["rows"][0] == "New session"
            && prompt["completion"]["selected"] == 0
    });
    app.send_keys("RET");
    app.wait_for("the second session's composer", |state| {
        in_composer(state) && state["buffer"]["name"].to_string().contains("proj-2")
    });
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.open_file(&flow.project.join("notes.md"));
    // Until the file is known to hold no secret, the state leaves out what the echo area says.
    app.wait_for("the file", |state| {
        let buffer = &state["buffer"];
        buffer["name"] == "notes.md" && buffer["loading"].is_null() && buffer["secret"] == false
    });
    keyboard(&mut app, Plain);
    app.send_keys("C-c C-j");
    app.wait_for("word that nothing waits", |state| {
        state["echo"] == "Nothing waits for you"
    });
    flow.scratch.write("ask", b"");
    app.wait_for("both to wait", |state| waiting(state) == 2);

    // From the file to one, then the other, then the first again. Which came first is the fakes' race.
    app.send_keys("C-c C-j");
    let state = app.wait_for("a request's line", |state| {
        [FIRST, SECOND]
            .iter()
            .any(|line| state["buffer"]["name"] == *line)
    });
    let (one, other) = match state["buffer"]["name"] == FIRST {
        true => (FIRST, SECOND),
        false => (SECOND, FIRST),
    };
    goes_to(&mut app, other);
    goes_to(&mut app, one);

    // What comes later goes before those gone to. Put off, it comes after what was left longer ago.
    let _ = app.run_command("agent-channel-start", None);
    let mut agent = Agent::connect(&app);
    let version = thread::spawn(move || agent.call("version", None));
    app.wait_for("the question to wait", |state| {
        (state["agent_question"]["waits"].as_u64()).is_some_and(|waits| waits > 0)
    });
    goes_to_question(&mut app);
    app.send_keys("C-g");
    app.wait_for("the question put off", |state| {
        state["prompts"] == json!([])
    });
    // The request under point waits a moment, as the question closed over it: the key would end that.
    app.wait_for("the request to take a key", |state| {
        state["buffer"]["name"] == one && state["request"]["refusal"].is_null()
    });
    goes_to(&mut app, other);
    deny(&mut app);
    app.wait_for("one answered", |state| waiting(state) == 1);

    goes_to_question(&mut app);
    press_at_once(&mut app, "y");
    assert_eq!(version.join().unwrap().unwrap()["protocol"], json!(2));
    goes_to(&mut app, one);
    // Alone, it is gone to where point is, and takes the next key.
    goes_to(&mut app, one);
    deny(&mut app);
    app.wait_for("both answered", |state| waiting(state) == 0);
    end(&flow, app);
}
