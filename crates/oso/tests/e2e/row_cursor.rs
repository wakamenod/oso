//! The cursor and the completion popup placed by row pixels through a running instance
//! (ADR 0246, PR 4): `get-state` gives the cursor's place for the input method and the popup's
//! panel in pixels, `cursor.px` and `popup.px`. On a line below a block, the cursor's place is
//! its row's top and height, and the popup hangs from its bottom, or ends at its top near the
//! window's bottom; with the cursor's line scrolled past under a `vscroll`, it has no place.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Rows of uneven
//! heights, and what the renderer draws on them, are in oso-core's and oso-render's tests; the
//! blocks here are whole rows of text tall.

use serde_json::{Value, json};

use super::config::set_mode;
use super::cursor;
use super::harness::{App, Scratch};
use super::row_heights::{cell_px, grid, numbers};
use super::starts::{project, record_line};

/// A `[x, y, width, height]` of `get-state`, or `None` for null.
fn px(value: &Value) -> Option<[f64; 4]> {
    let rect = value.as_array()?;
    let at = |i: usize| rect[i].as_f64().expect("a pixel");
    Some([at(0), at(1), at(2), at(3)])
}

/// The selected window's text area's top, in physical pixels.
fn text_top(state: &Value) -> f64 {
    let ([_, y0], [_, height]) = grid(state);
    let windows = state["windows"].as_array().expect("windows");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .expect("a selected window");
    let row = window["area"]["row"].as_f64().expect("an area's row");
    y0 + row * height
}

/// The fake server's script: a message once oso has its `initialize` answer, and two items for
/// every completion asked.
fn script() -> Value {
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-8",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "completionProvider": {},
            }}}]},
            {"method": "initialized", "do": [
                {"notify": {"method": "window/showMessage", "params": {"type": 3, "message": "hello"}}}
            ]},
            {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": [
                {"label": "foo", "kind": 6},
                {"label": "format", "kind": 3},
            ]}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "encoding": "utf-8",
    })
}

/// The app on a trusted project's `main.rs` of `text`, the fake server answering completions.
fn started(scratch: &Scratch, text: &str) -> App {
    set_mode(scratch.path(), 0o700);
    let root = project(scratch, "proj-rows", &["main.rs"]);
    let main = scratch.write("proj-rows/src/main.rs", text.as_bytes());
    let script = scratch.write("conf/fake-lsp.json", script().to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&main, scratch.path(), &config, &[]);
    app.wait_until_ready();
    // `C-M-i` before the server is ready asks no one. The modeline says `lsp` while it starts
    // too; its message comes after oso has its `initialize` answer, when it is ready.
    app.wait_for("the server is ready", |state| {
        state["echo"].as_str() == Some("rust-analyzer: hello")
    });
    // Only now: each of them says so in the echo area, over a message that was there before.
    app.visual_aids_off();
    app
}

/// Opens the popup at the cursor with `C-M-i` and waits for it.
fn popped(app: &mut App) -> Value {
    app.send_keys("C-M-i");
    app.wait_for("the popup", |state| !state["popup"]["px"].is_null())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_cursor_and_the_popup_take_their_rows_pixels_next_to_a_block() {
    let scratch = Scratch::new("row-cursor");
    // l0, l1, a word to complete, l3 to l59, and the word on line 40 too: typed, it would be
    // an edit, which drops the blocks.
    let mut text = String::from("l0\nl1\nfo\n");
    text.extend((3..60).map(|line| match line {
        40 => "fo\n".to_owned(),
        _ => format!("l{line}\n"),
    }));
    let mut app = started(&scratch, &text);
    let h = cell_px(&app.state());
    let set = json!({ "start": 0, "end": 61, "blocks": [[1, 3 * h]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );

    // On the word below the block: its entry is the fourth, after the block's one.
    app.send_keys("M-< C-n C-n C-e");
    let state = popped(&mut app);
    assert_eq!(cursor(&state), (2, 2));
    assert_eq!(state["popup"]["rows"], json!(["foo", "format"]), "{state}");
    let (tops, heights) = (numbers(&state, "tops"), numbers(&state, "heights"));
    let top = text_top(&state);
    assert_eq!(heights[..4], [h, h, 3 * h, h]);
    let [_, y, _, height] = px(&state["cursor"]["px"]).expect("the cursor's place");
    assert_eq!(
        (y, height),
        (top + tops[3] as f64, heights[3] as f64),
        "{state}"
    );
    // Below the cursor's row, from its bottom.
    let [_, popup, _, _] = px(&state["popup"]["px"]).expect("the popup's place");
    assert_eq!(popup, y + height, "{state}");

    // On line 40 at the window's bottom, `C-l` thrice: the popup ends at the row's top.
    app.send_keys("C-g C-u 3 8 C-n C-e C-l C-l C-l");
    let state = popped(&mut app);
    assert_eq!(cursor(&state), (40, 2));
    let [_, y, _, _] = px(&state["cursor"]["px"]).expect("the cursor's place");
    let [_, popup, _, rows] = px(&state["popup"]["px"]).expect("the popup's place");
    assert_eq!(popup + rows, y, "above the row: {state}");
    app.send_keys("C-g");
    app.wait_for("no popup", |state| state["popup"].is_null());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_cursor_scrolled_past_under_a_vscroll_has_no_place() {
    let scratch = Scratch::new("row-cursor-vscroll");
    let text: String = (0..40).map(|line| format!("l{line}\n")).collect();
    let mut app = started(&scratch, &text);
    let state = app.state();
    let rows = state["window"]["rows"].as_u64().expect("the window's rows");
    // A block ten rows taller than the window below l1: `C-v` pages into it, the cursor
    // staying on l1, scrolled past.
    let height = (rows + 10) * cell_px(&state);
    let set = json!({ "start": 0, "end": 40, "blocks": [[1, height]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );
    app.send_keys("C-n");
    let state = app.state();
    assert!(px(&state["cursor"]["px"]).is_some(), "{state}");
    app.send_keys("C-v");
    let state = app.state();
    assert_eq!(cursor(&state), (1, 0));
    assert!(state["scroll"]["vscroll"].as_u64() > Some(0), "{state}");
    assert_eq!(state["cursor"]["px"], Value::Null, "{state}");
    // Back at the top, it has one again.
    app.send_keys("M-<");
    let state = app.state();
    assert!(px(&state["cursor"]["px"]).is_some(), "{state}");
}
