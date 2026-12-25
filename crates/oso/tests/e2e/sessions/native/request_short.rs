//! A native session's call in a conversation shorter than its window (ADR 0353): it stands right above
//! its keys' row, also once the composer grew by a line, and `y` allows it there.
//!
//! Must not depend on: the app's internals; the room's height has its own tests.

use serde_json::{Value, json};

use super::cards::{CARDS_FAKE, ask};
use super::pictures::{all_blocks, said_room};
use super::request::{Keyboard, answer, asks, go, on_line, request, until};
use super::{Flow, MESSAGE, in_composer, sent, text};

/// Checks that the last row of the transcript `state` shows, which is the call's, ends where the row of
/// its keys starts, and that the transcript's first row is the window's.
fn at_its_keys(state: &Value) {
    let number = |value: &Value| value.as_u64().unwrap_or_else(|| panic!("{value}: {state}"));
    let its = &state["text"];
    let rows = its["rows"].as_array().expect("rows");
    let last = rows.len() - 1;
    assert_eq!(rows[last], "  Build it", "{state}");
    assert_eq!(its["start_row"], 0, "{state}");
    let height = |row: usize| number(&its["heights"][row]);
    let bottom = number(&its["tops"][last]) + height(last);
    let windows = state["windows"].as_array().expect("windows");
    let row = |found: &dyn Fn(&Value) -> bool| {
        let window = windows.iter().find(|window| found(window));
        number(&window.expect("the window")["area"]["row"])
    };
    let line = row(&|window| window["docked"]["slot"] == "request");
    let host =
        row(&|window| window["docked"].is_null() && window["buffer"] == state["buffer"]["id"]);
    assert_eq!(bottom, (line - host) * height(last), "{state}");
    // The room below the person's words, then the request's (ADR 0354): a first message has none above.
    let rooms = all_blocks(state);
    assert_eq!((rooms.len(), rooms[0]), (2, said_room(state)), "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_in_a_short_conversation_is_at_its_keys() {
    let make = json!({"command": "make", "description": "Build it"});
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "b1", "name": "Bash", "input": make}]}}),
    ];
    let stream: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let flow = Flow::with("native-request-short", CARDS_FAKE, &stream);
    let asked = format!("{}\n", ask(2, "Bash", "b1", &make));
    flow.scratch.write("asks.jsonl", asked.as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the call", |state| text(state).contains("Bash"));
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    request(&mut app, "the block");
    at_its_keys(&app.state());

    // The composer a line higher, and the call and its keys with it.
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys("a RET b");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    at_its_keys(&state);

    go(&mut app);
    until(&mut app, "all of it read", |state| {
        state["request"]["allows"] == true
    });
    answer(&mut app, "y");
    let state = app.wait_for("the call allowed", |state| {
        state["request"].is_null() && !on_line(state)
    });
    assert!(!text(&state).contains("asks to run"), "{state}");
    let answered = flow.wait_for_file("answered");
    let allowed = json!({"behavior": "allow", "updatedInput": make});
    assert_eq!(super::said(answered.trim_end()), allowed);
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
