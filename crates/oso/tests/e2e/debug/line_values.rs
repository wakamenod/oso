//! The values behind the lines of the code in the running app (ADR 0371): the lines that declare the variables
//! are asked for at each stop and for each call looked at, and for none once a key turned the values off.
//!
//! Must not depend on: the app's internals, or what the tests of the rows and of the drawing check.

use super::*;

/// How often the fake was asked where a variable is declared, once that is `times` at least.
#[track_caller]
fn places(flow: &Flow, times: usize) -> Vec<Value> {
    asked_last(flow, "locations", times, "locationReference");
    // One more than wanted would come at once.
    std::thread::sleep(Duration::from_millis(300));
    let asked = flow.asked("locations").into_iter();
    asked.map(|of| of["locationReference"].clone()).collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_declaring_lines_are_asked_for_at_each_stop_until_a_key_turns_the_values_off() {
    let flow = Flow::new("debug-line-values");
    let source = fs::canonicalize(flow.root.join("main.txt")).unwrap();
    let mut rules: Vec<Value> = serde_json::from_str(&flow.read("script.json")).unwrap();
    rules.retain(|rule| rule["on"] != "next" || rule["nth"].is_null());
    // Each call's variables have numbers of their own.
    let variables = |first: u64| {
        let of = |name: &str, value: &str, holds: u64, declared: u64| {
            json!({
                "name": name, "value": value, "type": "T", "variablesReference": holds,
                "declarationLocationReference": declared
            })
        };
        let none = json!({"name": "none", "value": "1", "type": "T", "variablesReference": 0});
        let all = [
            of("a", "51966", 0, first),
            of("cart", "", 20, first + 1),
            none,
        ];
        json!([{"reply": {"variables": all}}])
    };
    let place = json!({"source": {"path": source}, "line": 2});
    let new = [
        json!({"on": "variables", "nth": 2, "do": variables(18)}),
        json!({"on": "variables", "do": variables(8)}),
        json!({"on": "locations", "do": [{"reply": place}]}),
    ];
    let script: Vec<Value> = new.into_iter().chain(rules).collect();
    flow.scratch
        .write("script.json", Value::from(script).to_string().as_bytes());

    let mut app = flow.start();
    flow.debug(&mut app);
    assert_eq!(places(&flow, 2), [8, 9]);
    // Of a caller, and at the next stop.
    app.send_keys(&format!("M-x {} RET", typing("debug-up")));
    assert_eq!(places(&flow, 4), [8, 9, 18, 19]);
    app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    flow.stands(&mut app, 3);
    assert_eq!(places(&flow, 6).len(), 6);

    app.send_keys("C-c b h");
    app.wait_for("the word on it", |state| {
        state["echo"] == "Values behind lines are off"
    });
    let scopes = flow.asked("scopes").len();
    app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    asked_last(&flow, "scopes", scopes + 1, "frameId");
    assert_eq!(places(&flow, 6).len(), 6);
    // On again, those of this stop are asked for at once.
    app.send_keys("C-c b h");
    assert_eq!(places(&flow, 8).len(), 8);
    let log = app.stop_and_read_log();
    assert!(!log.contains("51966"), "a value in the log");
}
