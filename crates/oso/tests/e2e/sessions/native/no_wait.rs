//! A wait the person went to takes their next key (ADR 0315, "A going takes no wait"): a call's line
//! and an agent's question gone to with `C-c C-j`. What takes its place by itself waits half a second,
//! until they go to it too.
//!
//! Must not depend on: the app's internals.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::agent::{Agent, press_at_once};
use super::super::super::harness::App;
use super::in_composer;
use super::point::end;
use super::request::Keyboard::Plain;
use super::request::{asking, go, keyboard, until};

/// Within what the second key must come for the flow to tell: less than oso's quiet wait.
const SOON: Duration = Duration::from_millis(400);

/// What the line says of a key pressed before its wait was over.
const TOO_SOON: &str = "Too soon: press it again";

/// The tool whose call the line asks about.
fn asks_of(state: &Value, tool: &str) -> bool {
    (state["request"]["line"].as_str()).is_some_and(|line| line.contains(tool))
}

/// Sends `key` to the line at once, again only while it says that no frame showed it yet: whatever else
/// it says of the last one. The pauses between let a frame come: oso draws once nothing it was sent
/// waits, and a next request that comes while it still works after the last holds that back.
pub(super) fn press(app: &mut App, key: &str) -> Value {
    let started = Instant::now();
    loop {
        app.send_keys(key);
        let state = app.state();
        if state["request"]["refused"] != "Not drawn yet: press it again" {
            return state;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{state}");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_line_gone_to_takes_the_next_key_and_the_next_request_there_waits() {
    let (flow, mut app) = asking("native-no-wait");
    keyboard(&mut app, Plain);
    flow.scratch.write("ask", b"");
    flow.scratch.write("ask2", b"");
    until(&mut app, "the edit, the command behind it", |state| {
        asks_of(state, "Edit") && state["request"]["seen"] == true
    });
    go(&mut app);
    // The next key denies the edit, and the command takes its place under point.
    press(&mut app, "n");
    let state = app.wait_for("the command in its place", |state| asks_of(state, "Bash"));
    let came = Instant::now();
    assert_eq!(state["buffer"]["name"], "*request: proj*", "{state}");
    // The second press of a double `n` answers nothing there.
    let state = press(&mut app, "n");
    if came.elapsed() < SOON {
        assert_eq!(state["request"]["refused"], TOO_SOON, "{state}");
        assert!(asks_of(&state, "Bash"), "{state}");
    }
    // Going to it, though point is there, ends that wait: on a slow runner it was over already.
    if asks_of(&state, "Bash") {
        app.send_keys("C-c C-j");
        let state = press(&mut app, "n");
        assert_ne!(state["request"]["refused"], TOO_SOON, "{state}");
    }
    app.wait_for("both answered", |state| state["request"].is_null());
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agents_question_gone_to_from_a_native_session_takes_the_next_key() {
    let (flow, mut app) = asking("native-asks-no-wait");
    keyboard(&mut app, Plain);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    // The channel may be on for the session already.
    let _ = app.run_command("agent-channel-start", None);
    let mut agent = Agent::connect(&app);
    let version = thread::spawn(move || agent.call("version", None));
    app.wait_for("the question to wait", |state| {
        (state["agent_question"]["waits"].as_u64()).is_some_and(|waits| waits > 0)
    });
    app.send_keys("C-c C-j");
    press_at_once(&mut app, "y");
    let version = version.join().unwrap();
    assert_eq!(version.unwrap()["protocol"], json!(2));
    end(&flow, app);
}
