//! Buffers in the running app (ADR 0088): `C-x b` with its preview in the window behind its float
//! following the selection (ADR 0232), a modified buffer killed after its question, `M-,`
//! and `M-/`, and `*Help*` and `*Lossage*` in a window split off, which `q` deletes
//! (ADR 0247).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The order, the
//! names and the rules of a kill have their own tests.

use serde_json::Value;

use super::harness::{App, Scratch};

/// The id of the buffer named `name` in `state`.
fn id_of(state: &Value, name: &str) -> Value {
    let buffers = state["buffers"].as_array().expect("buffers are listed");
    let buffer = buffers.iter().find(|buffer| buffer["name"] == name);
    buffer.map_or(Value::Null, |buffer| buffer["id"].clone())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_b_previews_the_selected_buffer_and_switches_to_it() {
    let scratch = Scratch::new("buffers-switch");
    let plan = scratch.write("plan.md", b"budget\nhiring\n");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&plan), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.open_file(&notes);
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "notes.md");
    // The window as it is before `C-x b`: the input method's place (`cursor.px`) is the
    // prompt's while it is open, so only this state shows the window's own.
    let (cursor, scroll) = (state["cursor"].clone(), state["scroll"].clone());
    let before = app.screenshot().foreground().expect("the text is drawn");

    app.send_keys("C-x b");
    let state = app.state();
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["kind"], "complete");
    assert_eq!(prompt["prompt"], "Switch to buffer:");
    let completion = &prompt["completion"];
    assert_eq!(
        completion["rows"][0], "plan.md",
        "the one shown before first"
    );
    assert_eq!(completion["preview"], id_of(&state, "plan.md"));
    assert_eq!(
        completion["behind"],
        id_of(&state, "plan.md"),
        "the window behind the float shows it"
    );
    assert_eq!(
        state["buffer"]["name"], "notes.md",
        "but still shows its own"
    );
    let shown = app.screenshot().foreground().expect("the float is drawn");
    assert_ne!(shown.pixels, before.pixels);

    app.send_keys("C-n");
    let state = app.state();
    let completion = &state["prompts"][0]["completion"];
    assert_eq!(completion["selected"], 1);
    assert_ne!(completion["behind"], id_of(&state, "plan.md"), "it follows");
    assert_eq!(state["buffer"]["name"], "notes.md");

    // C-g leaves the window as it was, as nothing of it moved, the input method's place back
    // in it.
    app.send_keys("C-g");
    let state = app.state();
    assert_eq!(state["prompts"], serde_json::json!([]));
    assert_eq!(state["buffer"]["name"], "notes.md");
    assert_eq!(state["cursor"], cursor);
    assert_eq!(state["scroll"], scroll);

    app.send_keys("C-x b RET");
    let state = app.state();
    assert_eq!(state["prompts"], serde_json::json!([]));
    assert_eq!(state["buffer"]["name"], "plan.md");

    // M-, goes back, and M-/ comes back from there.
    app.send_keys("M-,");
    assert_eq!(app.state()["buffer"]["name"], "notes.md");
    app.send_keys("M-/");
    assert_eq!(app.state()["buffer"]["name"], "plan.md");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_k_asks_before_killing_a_modified_buffer() {
    let scratch = Scratch::new("buffers-kill");
    let plan = scratch.write("plan.md", b"budget\n");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&plan), scratch.path());
    app.wait_until_ready();
    app.open_file(&notes);
    app.wait_until_ready();
    app.send_keys("x C-x k RET");
    let state = app.state();
    let question = &state["prompts"][0];
    assert_eq!(question["kind"], "question");
    let label = question["prompt"].as_str().unwrap_or_default();
    assert!(label.starts_with("notes.md is modified"), "{label}");
    app.send_keys("y");
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "plan.md", "the one shown before");
    assert_eq!(id_of(&state, "notes.md"), Value::Null, "gone");
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap(),
        "agenda\n",
        "nothing was saved"
    );
}

/// How many windows `state` has, and the name of the selected one's buffer.
fn windows_and_shown(state: &Value) -> (usize, String) {
    let windows = state["windows"].as_array().map_or(0, Vec::len);
    let name = state["buffer"]["name"].as_str().unwrap_or_default();
    (windows, name.to_owned())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn help_and_the_lossage_show_in_a_window_split_off_which_q_deletes() {
    let scratch = Scratch::new("buffers-help");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    let alone = |state: &Value| windows_and_shown(state) == (1, "notes.md".to_owned());

    // `C-h k` selects `*Help*`, as helpful's `pop-to-buffer` does; `q` deletes its window.
    app.send_keys("C-x 1 C-h k C-f");
    app.wait_for("*Help* selected beside", |state| {
        windows_and_shown(state) == (2, "*Help*".to_owned())
    });
    app.send_keys("q");
    app.wait_for("one window on notes.md", alone);

    // `C-h l` leaves the selection where it was, as help-mode's `view-lossage` does.
    app.send_keys("C-h l");
    app.wait_for("*Lossage* beside", |state| {
        windows_and_shown(state) == (2, "notes.md".to_owned())
    });
    app.send_keys("C-x o");
    app.wait_for("*Lossage* selected", |state| {
        windows_and_shown(state) == (2, "*Lossage*".to_owned())
    });
    app.send_keys("q");
    app.wait_for("one window on notes.md again", alone);
}
