//! Scrolling into a block taller than the window through a running instance (ADR 0246, PR 3):
//! `C-v` and `M-v` page through it by `vscroll`, the cursor stays on its line, the wheel and
//! `C-l` go into it, `C-n` past it brings the next line in at the bottom, and a click below the
//! window's top finds its row. `get-state` gives the window's `vscroll` in pixels, and the
//! screen's first row, perhaps the block's, and its own `vscroll` into it.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The scrolling rules
//! over rows of mixed heights are in oso-core's tests; the block here is whole rows of text
//! tall, so that pages end on rows' edges.

use serde_json::{Value, json};

use super::cursor;
use super::harness::{App, Scratch};
use super::row_heights::{cell_px, click, numbers};

/// The selected window's top row and `vscroll`.
fn top(state: &Value) -> (u64, u64) {
    let scroll = &state["scroll"];
    let at = |key: &str| scroll[key].as_u64().expect("a scroll position");
    (at("top"), at("vscroll"))
}

/// The rows of the selected window's text area.
fn window_rows(state: &Value) -> u64 {
    state["window"]["rows"].as_u64().expect("the window's rows")
}

/// The window's sizes: a cell's pixels, the window's rows, and the rows of text the block below
/// l1 is as tall as.
#[derive(Clone, Copy)]
struct Sizes {
    h: u64,
    r: u64,
    b: u64,
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_block_taller_than_the_window_is_scrolled_through_by_its_vscroll() {
    let scratch = Scratch::new("row-scroll");
    let lines: String = (0..40).map(|line| format!("l{line}\n")).collect();
    let file = scratch.write("lines.txt", lines.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();

    let state = app.state();
    let (h, r) = (cell_px(&state), window_rows(&state));
    assert!(h > 0 && r >= 5, "a window of {r} rows of {h} px");
    // Ten rows more than the window below l1: l1's unit is taller than the window.
    let sizes = Sizes { h, r, b: r + 10 };
    let set = json!({ "start": 0, "end": 40, "blocks": [[1, sizes.b * h]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );
    pages_and_wheels_through(&mut app, sizes);
    follows_recenters_and_clicks(&mut app, sizes);

    // Back to the start: no vscroll.
    app.send_keys("M-<");
    assert_eq!(top(&app.state()), (0, 0));
}

/// `C-v` pages into the block a page in pixels at a time, the cursor on l1, until the view goes
/// past it whole, and `M-v` back; the wheel moves three rows a notch.
fn pages_and_wheels_through(app: &mut App, Sizes { h, r, b }: Sizes) {
    let page = (r - 2) * h;
    // C-v: into l1's block; l0 left behind goes to l1, which stays.
    app.send_keys("C-v");
    let state = app.state();
    assert_eq!(top(&state), (1, page - h));
    assert_eq!(cursor(&state), (1, 0));
    assert_eq!(state["text"]["rows"][0], json!({ "block": b * h }));
    assert_eq!(state["text"]["start_row"], 2, "the block's row");
    assert_eq!(
        state["text"]["vscroll"],
        page - 2 * h,
        "the page less l0 and l1"
    );
    assert_eq!(numbers(&state, "tops")[0], 0);

    let wheel = |lines: i64| json!({ "lines": [0, lines], "at": { "row": 2, "column": 2 } });
    app.call("wheel", Some(wheel(-1)));
    assert_eq!(top(&app.state()), (1, page + 2 * h));
    app.call("wheel", Some(wheel(1)));
    assert_eq!(top(&app.state()), (1, page - h));

    let mut px = page;
    let (row, vscroll) = loop {
        app.send_keys("C-v");
        let at = top(&app.state());
        px += page;
        if at.0 != 1 {
            break at;
        }
        assert_eq!(at.1, px - h);
        assert_eq!(cursor(&app.state()), (1, 0));
    };
    // Its top: the `row - 1` rows of text before it and the block, `b` rows' worth.
    assert_eq!(
        ((row - 1 + b) * h, vscroll),
        (px, 0),
        "past the block, at a row's top"
    );
    assert!(row > 2, "a row after the block");
    let line = cursor(&app.state()).0;
    assert_eq!(line, row - 1, "the cursor on the top's line");
    // M-v: back into it, with two rows of context.
    app.send_keys("M-v");
    let state = app.state();
    assert_eq!(top(&state), (1, px - page - h));
    assert_eq!(cursor(&state).0, line, "still in view, at the bottom");
}

/// `C-n` past the block brings l2 in at the bottom by the fewest pixels, `C-l` puts it in the
/// middle, and clicks count from the window's top.
fn follows_recenters_and_clicks(app: &mut App, Sizes { h, r, b }: Sizes) {
    app.send_keys("M-< C-n C-n");
    let state = app.state();
    assert_eq!(cursor(&state), (2, 0));
    assert_eq!(top(&state), (1, (b + 2 - r) * h));
    let rows = state["text"]["rows"].as_array().expect("rows").clone();
    assert_eq!(rows.last(), Some(&json!("l2")));

    app.send_keys("C-l");
    let state = app.state();
    assert_eq!(top(&state), (1, (b + 1 - r / 2) * h));
    let rows = state["text"]["rows"].as_array().expect("rows").clone();
    let l2 = rows.iter().position(|row| row == "l2").expect("l2 shows");
    assert_eq!(rows[0], json!({ "block": b * h }));
    // The block's top is that far above the window's: a row is at its top less it.
    let vscroll = state["text"]["vscroll"]
        .as_u64()
        .expect("the screen's vscroll");
    assert_eq!(vscroll, (b - r / 2) * h);

    // On l2, and on the block, which puts point at the end of its line, l1, in view.
    let tops = numbers(&state, "tops");
    click(app, tops[l2] - vscroll + 1, 1);
    assert_eq!(cursor(&app.state()), (2, 1));
    let shown = top(&app.state());
    click(app, 1, 0);
    let state = app.state();
    assert_eq!(cursor(&state), (1, 2), "l1's end");
    assert_eq!(top(&state), shown, "the view stays");
}
