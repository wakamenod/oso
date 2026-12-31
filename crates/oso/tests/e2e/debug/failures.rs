//! A stop at an exception in the running app (ADR 0371): what the debugger is asked for once a key chose it, and
//! what the window says of such a stop. That at a panic is in the flow of a program that cargo built.
//!
//! Must not depend on: the app's internals, or what the tests of the client check.

use super::conditions::{begins, script};
use super::*;

/// Has the fake take breakpoints on functions, and stop by the one for a panic, which gets the number 9.
pub(super) fn stops_at_a_panic(flow: &Flow) {
    let panics = json!({"reason": "breakpoint", "threadId": 5, "hitBreakpointIds": [9]});
    let placed = json!({"breakpoints": [{"id": 9, "verified": true}]});
    let rules = json!([
        able(),
        {"on": "setFunctionBreakpoints", "do": [{"reply": placed}]},
        {"on": "configurationDone", "do": [{"reply": null}, {"event": "stopped", "body": panics}]}
    ]);
    script(flow, rules);
}

/// The fake was asked `times` times for a stop at a panic.
#[track_caller]
pub(super) fn panics_are_asked_for(flow: &Flow, times: usize) {
    let asked = asked_last(flow, "setFunctionBreakpoints", times, "breakpoints");
    assert_eq!(asked, json!([{"name": "rust_panic"}]));
}

/// The window beside the code says that the program stands at one.
#[track_caller]
pub(super) fn stands_at_a_panic(app: &mut App) {
    beside_is(app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    begins(app, "stopped  a panic");
    app.send_keys("C-x o");
}

/// What the debugger offers, as LLDB does.
fn able() -> Value {
    let filters = ["cpp_catch", "cpp_throw", "swift_throw"].map(|one| json!({"filter": one}));
    json!({"on": "initialize", "do": [{"reply": {
        "supportsConfigurationDoneRequest": true, "supportsFunctionBreakpoints": true,
        "exceptionBreakpointFilters": filters
    }}]})
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_exception_stops_a_program_once_a_key_chose_it_and_a_panic_only_one_of_rust() {
    let flow = Flow::new("debug-failures");
    let thrown = json!({"reason": "exception", "description": "C++ Throw", "threadId": 5});
    script(
        &flow,
        json!([
            able(),
            {"on": "configurationDone", "do": [
                {"reply": null}, {"event": "stopped", "body": thrown}
            ]}
        ]),
    );
    let mut app = flow.start();
    app.send_keys("C-c b p");
    prompt(&mut app, "Stop at");
    app.send_keys(&format!("{} RET", typing("C++")));
    app.wait_for("the word on it", |state| {
        state["echo"] == "Programs stop at C++ exceptions"
    });
    flow.debug(&mut app);
    let filters = asked_last(&flow, "setExceptionBreakpoints", 1, "filters");
    assert_eq!(filters, json!(["cpp_throw"]));
    assert_eq!(flow.asked("setFunctionBreakpoints").len(), 0, "not Rust's");
    beside_is(&mut app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    begins(&mut app, "stopped  an exception is thrown");

    // Taken back in the program that stands there.
    app.send_keys("C-c b p");
    prompt(&mut app, "Stop at");
    app.send_keys(&format!("{} RET", typing("C++")));
    let filters = asked_last(&flow, "setExceptionBreakpoints", 2, "filters");
    assert_eq!(filters, json!([]));
}
