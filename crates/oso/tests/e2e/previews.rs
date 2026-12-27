//! The window of a file's previews (ADR 0360, steps 3 and 4): it opens beside the code, follows the
//! cursor and the text, and its keys choose a preview and go to it.
//!
//! Must not depend on: Xcode, a simulator or the Android tools: nothing is drawn. `previews_compose`
//! has the drawing.

use serde_json::Value;

use super::harness::{App, Scratch};

const CODE: &str = "import SwiftUI\n\nstruct Card: View {\n  var body: some View { Text(\"a\") }\n}\n\n#Preview(\"Card, short\") {\n  Card()\n}\n\n#Preview(\"Card, long\") {\n  Card()\n}\n\n#Preview {\n  Card()\n}\n";

const KOTLIN: &str = "package a\n\n@Composable\nfun Card() {}\n\n@Preview(name = \"Short\")\n@Composable\nfun CardShort() {\n  Card()\n}\n\n@Preview(name = \"Light\")\n@Preview(name = \"Dark\")\n@Composable\nprivate fun CardLong() {\n  Card()\n}\n";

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

/// A Kotlin file's list has a row for each `@Preview`, by its own name, and says why it is not drawn.
/// The cursor on one chooses it, and in the function the chosen one stays.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn the_previews_of_a_kotlin_file_are_its_annotations_by_their_names() {
    let scratch = Scratch::new("previews-kotlin");
    let file = scratch.write("Card.kt", KOTLIN.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.run_command("preview-open", None).unwrap();
    app.send_keys("C-x o");
    let state = app.wait_for("the list", |state| {
        shows(state, "*previews*") && state["text"].to_string().contains("Dark")
    });
    let rows = state["text"]["rows"].as_array().unwrap();
    let words: Vec<Vec<&str>> = (rows.iter())
        .map(|row| row.as_str().unwrap().split_whitespace().collect())
        .collect();
    assert_eq!(
        words[..3],
        [["Short", "6"], ["Light", "12"], ["Dark", "13"]]
    );
    assert!(
        state["text"]
            .to_string()
            .contains("Not drawn: the file is in no project"),
        "{state}"
    );
    // Line 13 is the function's second `@Preview`, and line 16 is in its body.
    app.send_keys("C-x o M-> C-p C-p C-p C-p C-p");
    app.wait_for("the second annotation", |state| {
        shows(state, "Card.kt") && line(state) == Some(13)
    });
    app.send_keys("C-n C-n C-n C-x o RET");
    app.wait_for("its second preview", |state| {
        shows(state, "Card.kt") && line(state) == Some(13)
    });
}
