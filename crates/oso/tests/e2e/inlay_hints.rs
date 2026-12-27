//! Inlay hints in the running app (ADR 0369), against the fake server: the rows as they are drawn,
//! and when the server is asked. `*LSP*` says each answer, read in one window while the other shows
//! the file. The dev socket's keys stand in for the person's.
//!
//! Must not depend on: the app's internals, or how a hint looks, which the grid snapshots and the
//! renderer's tests check.

use serde_json::{Value, json};

use super::harness::App;
use super::lsp::{lsp_log_with, modeline_has, started};

/// What `*LSP*` says of each answer.
const ANSWERED: &str = "answered with 1 inlay hint";

/// The lines of the file with hints, more than a window shows.
const LINES: usize = 200;

/// What a server that gives hints does, with `hints` as each answer.
fn rules(hints: &[Value]) -> Value {
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "textDocumentSync": {"openClose": true, "change": 2},
            "inlayHintProvider": {},
        }}}]},
        {"method": "textDocument/inlayHint", "do": [{"reply": hints}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

/// A `u8` type hint at `character` of `line`.
fn hint(line: usize, character: usize) -> Value {
    json!({"position": {"line": line, "character": character}, "label": ": u8", "kind": 1})
}

/// Row `row` of the window as it is drawn, if that is not its text alone.
fn drawn(state: &Value, row: usize) -> Option<&str> {
    state["text"]["shown"][row].as_str()
}

/// Waits until row `row` is drawn as `shown`, or as its text alone.
fn wait_drawn(app: &mut App, row: usize, shown: Option<&'static str>) -> Value {
    app.wait_for("the row as it should be drawn", move |state| {
        drawn(state, row) == shown
    })
}

/// `C-c t i` shows the hints of the lines in view, but for the cursor's line; the text has none.
/// Those of the file's end come once it is in view, and `C-u C-c t i` hides this buffer's.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn hints_show_in_the_lines_in_view_but_not_where_the_cursor_is() {
    let hints: Vec<Value> = (0..LINES).map(|line| hint(line, 5)).collect();
    let (_scratch, root, mut app) = started("inlay-lines", &rules(&hints));
    let file = root.join("src/hinted.rs");
    std::fs::write(&file, "let a = 1;\n".repeat(LINES)).unwrap();
    app.open_file(&file);
    modeline_has(&mut app, "the server in the modeline", "lsp");
    app.send_keys("C-c t i");
    let state = wait_drawn(&mut app, 1, Some("let a: u8 = 1;"));
    assert_eq!(drawn(&state, 0), None, "the cursor is there");
    assert_eq!(state["text"]["rows"][1], "let a = 1;");

    app.send_keys("C-n");
    let state = app.state();
    assert_eq!(drawn(&state, 0), Some("let a: u8 = 1;"));
    assert_eq!(drawn(&state, 1), None);
    // An edit moves the hints after it at once, before the server is asked again.
    app.send_keys("C-e RET x");
    assert_eq!(drawn(&app.state(), 3), Some("let a: u8 = 1;"));

    // Line 200 of the text the server answers about, now one line further from the end.
    app.send_keys("M-> C-p");
    let state = app.wait_for("hints at the end", |state| {
        state["text"]["start_row"]
            .as_u64()
            .is_some_and(|top| top > 100)
            && drawn(state, 0) == Some("let a: u8 = 1;")
    });
    let row =
        state["cursor"]["row"].as_u64().unwrap() - state["text"]["start_row"].as_u64().unwrap();
    assert_eq!(drawn(&state, usize::try_from(row).unwrap()), None);

    app.send_keys("C-u C-c t i");
    assert!(app.state()["text"]["shown"].is_null(), "off in this buffer");
}

/// Two keys handled in one turn of the loop, as a macro's are, switch hints off and on: the app
/// sees them on before and after, and still asks for those the buffer let go.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn hints_switched_off_and_on_at_once_are_asked_for_again() {
    let (_scratch, _root, mut app) = started("inlay-switch", &rules(&[hint(0, 9)]));
    modeline_has(&mut app, "the server in the modeline", "lsp");
    app.send_keys("C-x 2 C-c t i");
    lsp_log_with(&mut app, "main.rs", ANSWERED, 1);
    app.send_keys("C-c t i C-c t i");
    lsp_log_with(&mut app, "main.rs", ANSWERED, 2);
}
