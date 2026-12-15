//! Blocks below lines through a running instance (ADR 0250): `set-blocks` over the socket puts a
//! blank row of its height in pixels below a line (ADR 0246, PR 5), `get-state` gives it once
//! between the rows of text, `C-n` goes over it, `C-v` and `M-v` never leave the top on it, and
//! a frame draws one as tall as three rows of text as it draws three empty lines.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. How blocks follow
//! edits and folds, and how a screen and the scrolling rules count their rows, are in
//! oso-core's tests.

use serde_json::{Value, json};

use super::harness::{App, Scratch, window_px};
use super::row_heights::cell_px;
use super::{cursor, scroll_top};

/// The first `n` rows the window shows.
fn rows(state: &Value, n: usize) -> Vec<Value> {
    let rows = state["text"]["rows"].as_array().expect("the rows in view");
    rows[..n.min(rows.len())].to_vec()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_blocks_row_shows_blank_and_motion_and_scrolling_go_past_it() {
    let scratch = Scratch::new("blocks");
    let lines: String = (0..40).map(|line| format!("l{line}\n")).collect();
    let file = scratch.write("lines.txt", lines.as_bytes());
    // The same lines with three empty ones where the block is, to compare frames with.
    let spaced = lines.replacen("l1\n", "l1\n\n\n\n", 1);
    let spaced = scratch.write("spaced.txt", spaced.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();

    // Three rows of text tall.
    let tall = 3 * cell_px(&app.state());
    let set = json!({ "start": 0, "end": 40, "blocks": [[1, tall]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );
    let state = app.state();
    assert_eq!(
        rows(&state, 4),
        [
            json!("l0"),
            json!("l1"),
            json!({ "block": tall }),
            json!("l2")
        ]
    );

    // `C-n` from l1 goes over the block to l2.
    app.send_keys("C-n");
    assert_eq!(cursor(&app.state()), (1, 0));
    app.send_keys("C-n");
    assert_eq!(cursor(&app.state()), (2, 0));
    app.send_keys("C-p");
    assert_eq!(cursor(&app.state()), (1, 0));

    // Two rows down from the top would be the block's: the top goes past it, to l2. One row
    // back up would be the block's too: the top goes to its line, l1.
    app.send_keys("M-< C-u 2 C-v");
    let state = app.state();
    assert_eq!(scroll_top(&state), 3);
    assert_eq!(rows(&state, 1), [json!("l2")]);
    app.send_keys("C-u 1 M-v");
    let state = app.state();
    assert_eq!(scroll_top(&state), 1);
    assert_eq!(rows(&state, 2), [json!("l1"), json!({ "block": tall })]);

    // The block's row is drawn as three empty lines are: only its background.
    app.send_keys("M-<");
    assert_eq!(scroll_top(&app.state()), 0);
    let blocked = app.screenshot();
    app.open_file(&spaced);
    app.wait_for("the spaced file", |state| {
        state["buffer"]["name"] == "spaced.txt" && state["buffer"]["loading"].is_null()
    });
    let blank = app.screenshot();
    // The text area's top half, from under the header, which names the buffer (ADR 0300).
    let (top, half) = (window_px(&app.state()).1.start, blocked.height / 2);
    assert!(
        blocked.drawn_in(0..blocked.width, top..half) > 0,
        "the lines are drawn"
    );
    assert_eq!(blocked.differs_in(&blank, top..half), 0);
}
