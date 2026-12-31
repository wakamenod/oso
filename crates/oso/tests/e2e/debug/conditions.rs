//! Conditions of breakpoints in the running app (ADR 0371): typed by a key, kept over a quit, sent with the
//! breakpoint and never left out of it, and what the window says once one could not be worked out.
//!
//! Must not depend on: the app's internals, or what the tests of the client, the file and the rows check.

use super::kept::{quit, start_beside};
use super::*;

/// How LLDB says that the condition of breakpoint 1 could not be worked out.
const WRONG: &str =
    "error: stopped due to an error evaluating condition of breakpoint 1.1: \"nosuch\"\n";

/// Has the fake do `rules` before those it has.
pub(super) fn script(flow: &Flow, rules: Value) {
    let before: Vec<Value> = serde_json::from_str(&flow.read("script.json")).unwrap();
    let mut rules = rules.as_array().unwrap().clone();
    rules.extend(before);
    let text = Value::from(rules).to_string();
    flow.scratch.write("script.json", text.as_bytes());
}

/// Asks for the condition at the cursor, and changes what the prompt holds with `keys`.
fn stop_if(app: &mut App, keys: &str) {
    app.send_keys("C-c b i");
    prompt(app, "Stop here only if");
    app.send_keys(&format!("{keys} RET"));
}

/// Waits until the first line of the window of the calls, which is selected, begins with `wanted`.
#[track_caller]
pub(super) fn begins(app: &mut App, wanted: &str) {
    let started = Instant::now();
    loop {
        let rows = app.state()["text"]["rows"].clone();
        if (rows[0].as_str()).is_some_and(|row| row.starts_with(wanted)) {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{rows}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_condition_outlives_oso_goes_with_its_breakpoint_and_a_wrong_one_is_said() {
    let flow = Flow::new("debug-conditions");
    let said = |kind: &str| json!({"event": "output", "body": {"category": kind, "output": WRONG}});
    script(
        &flow,
        json!([
            {"on": "initialize", "do": [{"reply": {
                "supportsConfigurationDoneRequest": true, "supportsConditionalBreakpoints": true
            }}]},
            {"on": "setBreakpoints", "do": [
                {"reply": {"breakpoints": [{"id": 1, "verified": true, "line": 3}]}}
            ]},
            // The program itself can print the same words.
            {"on": "configurationDone", "do": [
                {"reply": null},
                {"event": "stopped", "body": {
                    "reason": "breakpoint", "threadId": 5, "hitBreakpointIds": [1]
                }},
                said("stdout")
            ]},
            // As one goes to the caller, so that the row before is seen too.
            {"on": "scopes", "nth": 2, "do": [{"reply": {"scopes": []}}, said("important")]}
        ]),
    );
    let mut app = flow.start();
    stop_if(&mut app, &format!("{} SPC = = SPC 1", typing("nosuch")));
    quit(app);
    let kept = flow.scratch.path().join("state");
    let kept = [kept.join("oso/breakpoints"), kept.join("breakpoints")];
    let kept = kept.iter().find(|path| path.is_file());
    let text = fs::read_to_string(kept.expect("the file is kept")).unwrap();
    assert!(text.starts_with("{\"form\":2}\n"), "{text}");
    assert!(text.contains(",\"nosuch == 1\"]"), "{text}");

    // Its file is not open as the program starts.
    let mut app = start_beside(&flow);
    flow.debug(&mut app);
    let sent = asked_last(&flow, "setBreakpoints", 1, "breakpoints");
    assert_eq!(sent, json!([{"line": 3, "condition": "nosuch == 1"}]));
    beside_is(&mut app, "*debug: proj-debug*");
    asked_last(&flow, "scopes", 1, "frameId");
    app.send_keys("C-x o");
    begins(&mut app, "stopped  breakpoint  if nosuch == 1");
    app.send_keys("u");
    begins(&mut app, "stopped  the condition could not be worked out");

    // The prompt has the one that is there. A changed one goes to the program at once, and so does none.
    app.send_keys("C-x o M-< C-n C-n");
    let times = flow.asked("setBreakpoints").len();
    stop_if(&mut app, "2");
    let sent = asked_last(&flow, "setBreakpoints", times + 1, "breakpoints");
    assert_eq!(sent, json!([{"line": 3, "condition": "nosuch == 12"}]));
    stop_if(&mut app, "C-a C-k");
    let sent = asked_last(&flow, "setBreakpoints", times + 2, "breakpoints");
    assert_eq!(sent, json!([{"line": 3}]));
    let log = app.stop_and_read_log();
    assert!(!log.contains("nosuch"), "a condition in the log");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_debugger_that_knows_no_conditions_is_not_asked_for_the_breakpoint_without_it() {
    let flow = Flow::new("debug-no-conditions");
    let mut app = flow.start();
    stop_if(&mut app, "a");
    // On the line below too, with none.
    app.send_keys(&format!(
        "C-n M-x {} RET",
        typing("debug-toggle-breakpoint")
    ));
    flow.debug(&mut app);
    let sent = asked_last(&flow, "setBreakpoints", 1, "breakpoints");
    assert_eq!(sent, json!([{"line": 4}]));
}
