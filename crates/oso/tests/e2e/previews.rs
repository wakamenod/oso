//! The window of a file's previews (ADR 0360, step 3): it opens beside the code, follows the
//! cursor and the text, and its keys choose a preview and go to it.
//!
//! Must not depend on: Xcode or a simulator: nothing is drawn.

use serde_json::Value;

use super::harness::{App, Scratch};

const CODE: &str = "import SwiftUI\n\nstruct Card: View {\n  var body: some View { Text(\"a\") }\n}\n\n#Preview(\"Card, short\") {\n  Card()\n}\n\n#Preview(\"Card, long\") {\n  Card()\n}\n\n#Preview {\n  Card()\n}\n";

fn shows(state: &Value, buffer: &str) -> bool {
    state["buffer"]["name"] == buffer
}

/// The cursor's line, from 1.
fn line(state: &Value) -> Option<u64> {
    state["cursor"]["row"].as_u64().map(|row| row + 1)
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn the_previews_of_a_swift_file_are_listed_beside_it_and_ret_goes_to_one() {
    let scratch = Scratch::new("previews");
    let file = scratch.write("Card.swift", CODE.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.run_command("preview-open", None).unwrap();
    let state = app.wait_for("two windows", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    assert!(shows(&state, "Card.swift"), "the selection stays: {state}");
    app.send_keys("C-x o");
    // The rows come with the first report of the file's definitions.
    app.wait_for("the list", |state| {
        shows(state, "*previews*") && state["text"].to_string().contains("Card, long")
    });
    // The first is chosen, then the next: the second's `#Preview` is on line 11.
    app.send_keys("n RET");
    app.wait_for("the second preview", |state| {
        shows(state, "Card.swift") && line(state) == Some(11)
    });
    // The list follows the cursor: on line 16, in the third, that is the chosen one.
    app.send_keys("M-> C-p C-p C-x o RET");
    app.wait_for("the third preview", |state| {
        shows(state, "Card.swift") && line(state) == Some(15)
    });
    app.send_keys("C-x o q");
    app.wait_for("one window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 1)
    });
}
