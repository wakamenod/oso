//! Registers through the socket's keys (ADR 0288): text copied with `C-x r s` and inserted with
//! `C-x r i`, a place kept with `C-x r SPC` that follows an edit and is gone to with
//! `C-x r j` from another buffer, and a buffer that may hold secrets refusing a copy, which leaves
//! the register empty.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Pieces for
//! several cursors, appending, the bounds and the list are in the editor's and the
//! dispatcher's tests.

use serde_json::Value;

use super::harness::{App, FAKE_SECRET, Scratch};

fn first_row(state: &Value) -> String {
    state["text"]["rows"][0]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn text_and_places_go_through_registers_and_a_secret_buffer_copies_nothing() {
    let scratch = Scratch::new("registers");
    let file = scratch.write("notes.txt", b"alpha beta\n");
    let other = scratch.write("other.txt", b"other\n");
    let env = scratch.write(".env", format!("{FAKE_SECRET}\n").as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    let state = app.wait_until_ready();
    let notes = state["buffer"]["id"].clone();

    app.send_keys("C-SPC M-f C-x r s a C-e C-x r i a");
    let state = app.wait_for("the insertion", |state| {
        first_row(state) == "alpha betaalpha"
    });
    assert_eq!(state["windows"][0]["mark_active"], false);

    // A place before `beta` moves with the text put before it.
    app.send_keys("C-a M-f C-f C-x r SPC p C-a");
    app.send_keys("m y SPC");
    app.open_file(&other);
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "other.txt");
    app.send_keys("C-x r j p");
    let state = app.wait_for("the jump", |state| state["buffer"]["id"] == notes);
    assert_eq!(state["cursor"]["offset"], 9);

    app.open_file(&env);
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["secret"], true);
    // The echo area is withheld while it shows; the register left empty says it was refused.
    app.send_keys("C-SPC C-e C-x r s s");
    app.show_buffer(&notes);
    app.send_keys("C-x r i s");
    let state = app.wait_for("the empty register", |state| {
        state["echo"] == "Register s is empty"
    });
    assert_eq!(first_row(&state), "my alpha betaalpha");
}
