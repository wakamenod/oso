//! Org's concealed markup through a running instance (ADR 0244): with `[org]
//! hide-emphasis-markers`, a file's emphasis markers and links' brackets hide, the line that
//! holds the cursor shows as typed, `C-n` lands on the next line as typed, the toggles change
//! what hides, the text the socket reads stays as typed, and the echo area names the target of
//! the link the cursor stays on. The dev socket reports each row as it shows as its `shown`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. What each line
//! hides is in oso-core's tests, against Emacs.

use serde_json::{Value, json};

use super::harness::{App, Scratch};

const TEXT: &str = "#+STARTUP: showeverything\nA *bold* [[https://example.com][link]]\nB /it/ x\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn org_markup_hides_but_on_the_cursors_line_and_the_toggles_show_it() {
    let scratch = Scratch::new("org-conceal");
    let file = scratch.write("notes.org", TEXT.as_bytes());
    let config = scratch.write("config.toml", b"[org]\nhide-emphasis-markers = true\n");
    let mut app = App::start_with_config(Some(&file), scratch.path(), &config);
    app.wait_until_ready();
    let lines = json!([
        "#+STARTUP: showeverything",
        "A *bold* [[https://example.com][link]]",
        "B /it/ x",
        ""
    ]);
    app.wait_for("the file's rows", |state| state["text"]["rows"] == lines);
    // The cursor is on the first line, which shows as typed.
    assert_eq!(
        app.state()["text"]["shown"],
        json!([null, "A bold link", "B it x", null])
    );

    // Onto the link's line: it shows as typed, its target too, and the line it left hides.
    app.run_command("next-line", None).unwrap();
    let state = app.state();
    assert_eq!(state["text"]["shown"], json!([null, null, "B it x", null]));
    // The text the socket reads is as typed.
    assert_eq!(state["text"]["rows"], lines);

    // `C-n` from column 5 lands at column 5 of `B /it/ x` as typed, its closing `/`, where
    // the line as it showed, `B it x`, has `x`.
    app.run_command("move-beginning-of-line", None).unwrap();
    app.run_command("forward-char", Some(5)).unwrap();
    app.run_command("next-line", None).unwrap();
    let state = app.state();
    let line_start = TEXT.find("B /it/").unwrap();
    assert_eq!(state["cursor"]["offset"], line_start + 5);
    assert_eq!(state["cursor"]["column"], 5);
    assert_eq!(
        state["text"]["shown"],
        json!([null, "A bold link", null, null])
    );

    app.run_command("org-toggle-link-display", None).unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Literal links display");
    assert_eq!(
        state["text"]["shown"],
        json!([null, "A bold [[https://example.com][link]]", null, null])
    );
    app.run_command("org-toggle-emphasis-markers", None)
        .unwrap();
    let state = app.state();
    assert_eq!(state["echo"], "Emphasis markers shown");
    assert_eq!(state["text"]["shown"], Value::Null);
    assert_eq!(state["text"]["rows"], lines);

    // With the cursor on the link a moment, the echo area names its target.
    app.run_command("previous-line", None).unwrap();
    app.run_command("move-beginning-of-line", None).unwrap();
    app.run_command("forward-char", Some(10)).unwrap();
    app.wait_for("the link's target in the echo area", |state| {
        state["echo"] == "LINK: https://example.com"
    });
}
