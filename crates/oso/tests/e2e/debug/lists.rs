//! A list in the debugger's window opens to its items in the running app (ADR 0371): `RET` looks at it by its name
//! and shows the parts of what that gives, at the next stop too, and any other value opens as it is.
//!
//! Must not depend on: the app's internals, or what the tests of the values check.

use super::conditions::script;
use super::*;

/// Waits until the window of the calls, which is selected, has `wanted` as neighbouring rows.
#[track_caller]
fn has(app: &mut App, wanted: &[&str]) {
    app.wait_for("the rows", |state| {
        let rows = state["text"]["rows"].as_array().cloned();
        rows.is_some_and(|rows| rows.windows(wanted.len()).any(|rows| rows == wanted))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_list_opens_to_its_items_by_a_look_and_again_at_the_next_stop() {
    let flow = Flow::new("debug-lists");
    let value = |name: &str, value: &str, holds: u64| json!({"name": name, "evaluateName": name, "value": value, "type": "T", "variablesReference": holds});
    let raw = json!([value("nums", "size=2", 30), value("cart", "", 20)]);
    let items = json!([value("[0]", "7", 0), value("[1]", "9", 0)]);
    // The fake tells its answers apart by their order: the variables, and the items of what a look gave.
    let reply = |variables: &Value| json!([{"reply": {"variables": variables}}]);
    script(
        &flow,
        json!([
            {"on": "initialize", "do": [{"reply": {
                "supportsConfigurationDoneRequest": true, "supportsEvaluateForHovers": true
            }}]},
            {"on": "evaluate", "do": [{"reply": {"result": "size=2", "variablesReference": 40}}]},
            {"on": "next", "nth": 1, "do": [
                {"reply": null}, {"event": "stopped", "body": {"reason": "step", "threadId": 5}}
            ]},
            {"on": "variables", "nth": 2, "do": reply(&items)},
            {"on": "variables", "nth": 4, "do": reply(&items)},
            {"on": "variables", "do": reply(&raw)}
        ]),
    );
    let mut app = flow.start();
    flow.debug(&mut app);
    beside_is(&mut app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    has(&mut app, &["\u{25b8} nums  size=2", "\u{25b8} cart  T"]);
    app.send_keys("M-< C-n C-n C-n C-n C-n C-n RET");
    let look = json!({"expression": "nums", "frameId": 2, "context": "hover"});
    asked_last(&flow, "evaluate", 1, "context");
    assert_eq!(flow.asked("evaluate"), std::slice::from_ref(&look));
    assert_eq!(asked_last(&flow, "variables", 2, "variablesReference"), 40);
    has(
        &mut app,
        &["\u{25be} nums  size=2", "    [0]  7", "    [1]  9"],
    );

    app.send_keys("n");
    asked_last(&flow, "evaluate", 2, "context");
    assert_eq!(flow.asked("evaluate"), [look.clone(), look]);
    assert_eq!(asked_last(&flow, "variables", 4, "variablesReference"), 40);
    has(
        &mut app,
        &["\u{25be} nums  size=2", "    [0]  7", "    [1]  9"],
    );
}
