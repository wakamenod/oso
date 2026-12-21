//! smerge-mode through a running instance (ADR 0335): a file with a conflict opens in the mode,
//! the modeline says so, `C-c ^ n` goes to the conflict and `C-c ^ l` keeps its lower side,
//! after which the echo area says none is left and the mode is off; an undo brings the conflict
//! back, and the scan the undo asks for, run off the UI thread, turns the mode on again.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The marker rule,
//! the keeps and the moves are in oso-core's tests, and each command's words in the tip crate's.
//! Markers are built at run time, so this file holds none at a line's start for the
//! repository's marker check to trip on.

use serde_json::{Value, json};

use super::harness::{App, Scratch};

fn mark(c: char) -> String {
    c.to_string().repeat(7)
}

/// The file's rows, as the instance holds them.
fn rows(app: &mut App) -> Vec<String> {
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 50 })));
    (rows["rows"].as_array().cloned().unwrap_or_default().iter())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn in_smerge(state: &Value) -> bool {
    state["modeline"]
        .as_str()
        .is_some_and(|modeline| modeline.contains(" SMerge"))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_conflict_is_shown_kept_and_brought_back_by_an_undo() {
    let scratch = Scratch::new("smerge");
    let text = format!(
        "fn rain() {{\n{} HEAD\n    drizzle();\n{}\n    shower();\n{} topic\n}}\n",
        mark('<'),
        mark('='),
        mark('>')
    );
    let file = scratch.write("rain.rs", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let state = app.wait_for("smerge-mode", in_smerge);
    assert_eq!(state["cursor"]["row"], 0, "{state}");

    app.send_keys("C-c ^ n");
    assert_eq!(app.state()["cursor"]["row"], 1, "at the upper marker");
    app.send_keys("C-c ^ l");
    let state = app.wait_for("the last one said", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("No conflicts left"))
    });
    assert!(!in_smerge(&state), "off once none is left: {state}");
    assert_eq!(rows(&mut app), ["fn rain() {", "    shower();", "}", ""]);

    // One undo brings the whole conflict back, and the mode with it.
    app.send_keys("C-z");
    app.wait_for("smerge-mode again", in_smerge);
    assert_eq!(rows(&mut app).len(), 8);
}
