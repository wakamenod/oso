//! Org's same-width glyphs through a running instance (ADR 0240): `org-modern-mode` draws a
//! heading's stars and a list's bullets as glyphs, the text as it was, the leading stars as
//! typed while `org-indent-mode` is on, and turns off again. The dev socket reports each row as
//! drawn as its `glyphs`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which line takes
//! which glyph is in oso-core's tests, against Emacs, and the rows in the dispatcher's.

use serde_json::{Value, json};

use super::harness::{App, Scratch};

const TEXT: &str = "#+STARTUP: showall\n* A\n- item\n** B\n  * star\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn org_modern_mode_draws_stars_and_bullets_as_glyphs_and_turns_off() {
    let scratch = Scratch::new("org-modern");
    let file = scratch.write("notes.org", TEXT.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let lines = json!([
        "#+STARTUP: showall",
        "* A",
        "- item",
        "** B",
        "  * star",
        ""
    ]);
    app.wait_for("the file's rows", |state| state["text"]["rows"] == lines);
    // Off unless `[org] modern` says.
    assert_eq!(app.state()["text"]["glyphs"], Value::Null);

    app.run_command("org-modern-mode", None).unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Org-Modern mode enabled in current buffer");
    let drawn = json!([null, "◉ A", "◦ item", " ○ B", "  • star", null]);
    assert_eq!(state["text"]["glyphs"], drawn);
    // No text changes: the rows are the lines as they are.
    assert_eq!(state["text"]["rows"], lines);

    // As org-modern leaves them under `org-indent-mode`.
    app.run_command("org-indent-mode", None).unwrap();
    assert_eq!(app.state()["text"]["glyphs"][3], "*○ B");
    app.run_command("org-indent-mode", None).unwrap();

    app.run_command("org-modern-mode", None).unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Org-Modern mode disabled in current buffer");
    assert_eq!(state["text"]["glyphs"], Value::Null);
    assert_eq!(state["text"]["rows"], lines);
}
