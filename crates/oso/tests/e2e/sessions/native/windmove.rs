//! `windmove` past a native session's docks (ADR 0170): with the session's transcript above a
//! file, down goes from the transcript to its composer and on to the file, and up comes back.
//!
//! Must not depend on: the app's internals. Driven by its control socket and the fake alone;
//! where each dock goes and the strip's rows have their own unit tests.

use serde_json::Value;

use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, in_composer};

/// The buffers of the windows in the selected window's column, the docked ones apart, top to
/// bottom: the sessions' side window has a column of its own.
fn column(state: &Value) -> Vec<Value> {
    let windows = state["windows"].as_array().map_or(&[][..], Vec::as_slice);
    let at = |window: &Value, key: &str| window["area"][key].as_u64().unwrap_or(0);
    let Some(selected) = windows.iter().find(|window| window["selected"] == true) else {
        return Vec::new();
    };
    let mut shown: Vec<&Value> = (windows.iter())
        .filter(|window| {
            window["docked"].is_null() && at(window, "column") == at(selected, "column")
        })
        .collect();
    shown.sort_by_key(|window| at(window, "row"));
    shown
        .iter()
        .map(|window| window["buffer"].clone())
        .collect()
}

/// The transcript's buffer: the one the composer is docked under.
fn transcript(state: &Value) -> Option<Value> {
    (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["docked"]["slot"] == "composer")
        .map(|composer| composer["docked"]["host"].clone())
}

/// Whether the selected window is the tree's one showing `name`, not a dock.
fn on(state: &Value, name: &str) -> bool {
    state["buffer"]["name"] == name && !in_composer(state)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn windmove_down_leaves_a_sessions_composer_for_the_window_under_it() {
    let flow = Flow::new("native-windmove");
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);

    // The transcript above, the file below, which is selected.
    app.send_keys("C-x 2");
    app.wait_for("the split", |state| column(state).len() == 2);
    app.send_keys("C-x b");
    app.send_keys(&keys("notes.md"));
    app.send_keys("RET");
    let state = app.wait_for("the file below", |state| {
        let file = state["buffer"]["id"].clone();
        state["buffer"]["name"] == "notes.md"
            && transcript(state).is_some_and(|session| column(state) == [session, file])
    });
    assert!(!in_composer(&state), "{state}");

    // Up to the transcript, down to its composer, down again to the file.
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the transcript", |state| on(state, "*claude: proj*"));
    app.run_command("windmove-down", None).unwrap();
    app.wait_for("its composer", in_composer);
    app.run_command("windmove-down", None).unwrap();
    app.wait_for("the file under the session", |state| on(state, "notes.md"));
    assert!(
        app.run_command("windmove-down", None).is_err(),
        "nothing under the file"
    );
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the transcript again", |state| on(state, "*claude: proj*"));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
