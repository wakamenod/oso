//! Org's virtual indentation through a running instance (ADR 0237): a file whose `#+STARTUP`
//! says `indent` opens with each line drawn after its prefix, the text as it was, and
//! `org-indent-mode` turns it off and on. The dev socket reports the blank cells before each
//! row as its `leads`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which prefix each
//! line takes is in oso-core's tests, against Emacs, and the screen's rows in the dispatcher's.

use serde_json::{Value, json};

use super::harness::{App, Scratch};

const TEXT: &str = "#+STARTUP: showall indent\n* A\nbody\n** B\n- item\nx\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_org_file_opens_indented_as_its_startup_says_and_the_mode_toggles() {
    let scratch = Scratch::new("org-indent");
    let file = scratch.write("notes.org", TEXT.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let indented = json!([0, 0, 2, 1, 4, 4, 0]);
    app.wait_for("the lines after their prefixes", |state| {
        state["text"]["leads"] == indented
    });
    let state = app.state();
    // No text changes: the rows are the lines as they are.
    let lines = json!([
        "#+STARTUP: showall indent",
        "* A",
        "body",
        "** B",
        "- item",
        "x",
        ""
    ]);
    assert_eq!(state["text"]["rows"], lines);

    app.run_command("org-indent-mode", None).unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Org-Indent mode disabled in current buffer");
    assert_eq!(state["text"]["leads"], Value::Null);
    assert_eq!(state["text"]["rows"], lines);
    app.run_command("org-indent-mode", None).unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Org-Indent mode enabled in current buffer");
    assert_eq!(state["text"]["leads"], indented);
}
