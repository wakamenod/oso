//! The values that a key asks for in the running app (ADR 0371): a look at the name under the cursor, which goes
//! again at each stop, and an expression, which goes only by a key and holds the steps meanwhile.
//!
//! Must not depend on: the app's internals, or what the tests of the client and the rows check.

use super::*;

/// Waits until the debugger was asked for a value `times` times, and says each one's text, call and way.
#[track_caller]
fn asked(flow: &Flow, times: usize) -> Vec<(String, u64, String)> {
    asked_last(flow, "evaluate", times, "context");
    let said = |of: &Value| of.as_str().unwrap_or_default().to_owned();
    (flow.asked("evaluate").iter())
        .map(|asked| {
            let frame = asked["frameId"].as_u64().unwrap_or_default();
            (said(&asked["expression"]), frame, said(&asked["context"]))
        })
        .collect()
}

fn of(text: &str, frame: u64, way: &str) -> (String, u64, String) {
    (text.into(), frame, way.into())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_look_goes_at_each_stop_and_an_expression_only_by_a_key() {
    let flow = Flow::new("debug-expressions");
    let mut script: Vec<Value> = serde_json::from_str(&flow.read("script.json")).unwrap();
    script.retain(|step| step["on"] != "next" || step["nth"].is_null());
    let slow = json!([
        {"sleep_ms": 1500}, {"reply": {"result": "31108", "variablesReference": 0}}
    ]);
    script.extend([
        json!({"on": "initialize", "do": [{"reply": {
            "supportsConfigurationDoneRequest": true, "supportsEvaluateForHovers": true
        }}]}),
        json!({"on": "evaluate", "nth": 2, "do": slow}),
        json!({"on": "evaluate", "do": [
            {"reply": {"result": "51966", "type": "int", "variablesReference": 0}}
        ]}),
    ]);
    let script = Value::from(script).to_string();
    flow.scratch.write("script.json", script.as_bytes());
    let mut app = flow.start();
    app.send_keys(&format!("M-x {} RET", typing("debug-look")));
    app.wait_for("no program", |state| {
        state["echo"] == "No name of a value here" || state["echo"] == "No program is debugged here"
    });
    flow.debug(&mut app);
    asked_last(&flow, "variables", 1, "variablesReference");
    beside_is(&mut app, "*debug: proj-debug*");

    // On `a` in `  a += 1;`.
    app.send_keys("C-f C-f C-c b e");
    assert_eq!(asked(&flow, 1), [of("a", 2, "hover")]);

    let scopes = flow.asked("scopes").len();
    app.send_keys("C-c b x");
    prompt(&mut app, "Work out");
    app.send_keys(&format!("{} RET", typing("a*7777")));
    assert_eq!(asked(&flow, 2)[1], of("a*7777", 2, "watch"));
    // The program goes on by no step while it is worked out, and all is asked for anew after it.
    app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    asked_last(&flow, "scopes", scopes + 1, "frameId");
    assert_eq!(flow.asked("next").len(), 0);
    assert_eq!(asked(&flow, 3)[2], of("a", 2, "hover"));

    app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    flow.stands(&mut app, 3);
    assert_eq!(asked(&flow, 4)[3], of("a", 2, "hover"));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(flow.asked("evaluate").len(), 4, "no expression by itself");

    // The window's cursor is on the expression's row, where only one of the two keys has it worked out.
    app.send_keys("C-x o e");
    app.wait_for("the word on the other key", |state| {
        state["echo"] == "This is an expression: g works it out again"
    });
    assert_eq!(flow.asked("evaluate").len(), 4);
    app.send_keys("g");
    assert_eq!(asked(&flow, 5)[4], of("a*7777", 2, "watch"));
    assert_eq!(asked(&flow, 6)[5], of("a", 2, "hover"));
    std::thread::sleep(Duration::from_millis(500));
    app.send_keys("d g");
    std::thread::sleep(Duration::from_millis(500));
    let last = flow.asked("evaluate");
    let typed = last.iter().filter(|of| of["context"] == "watch");
    assert_eq!(typed.count(), 2, "its row is gone: {last:?}");

    // On `cart` among the variables: its name.
    app.send_keys("M-< C-n C-n C-n C-n C-n C-n C-n e");
    let asked = asked(&flow, last.len() + 1);
    assert_eq!(asked[last.len()], of("cart", 2, "hover"));

    app.wait_for("the rows", |state| {
        let rows = state["text"]["rows"].as_array().cloned();
        let asked = ["Asked", "  a     51966", "  cart  51966"];
        rows.is_some_and(|rows| rows.windows(3).any(|rows| rows == asked))
    });
    let log = app.stop_and_read_log();
    for seen in ["7777", "31108", "51966"] {
        assert!(!log.contains(seen), "{seen} in the log");
    }
}
