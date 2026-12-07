//! Rows placed in pixels through a running instance (ADR 0246, PR 2): `get-state` gives each
//! row's top and height in the grid's cells, a block's row as tall as the block, set in pixels
//! (PR 5), and a click in pixels finds its row by them, on a block's row too, and on a wrapped
//! line's next row.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. How a screen places
//! its rows and how a click reads them are in oso-core's tests, and how the renderer draws them
//! at their tops in oso-render's.

use serde_json::{Value, json};

use super::cursor;
use super::harness::{App, Scratch};

/// The numbers in `state`'s `text[key]`.
pub(super) fn numbers(state: &Value, key: &str) -> Vec<u64> {
    let numbers = state["text"][key].as_array().expect("one for each row");
    numbers
        .iter()
        .map(|n| n.as_u64().expect("a number"))
        .collect()
}

/// The grid's first cell's corner and a cell's size, in physical pixels.
pub(super) fn grid(state: &Value) -> ([f64; 2], [f64; 2]) {
    let pair = |key: &str| {
        let pair = &state["grid"][key];
        let at = |i: usize| pair[i].as_f64().expect("a pixel");
        [at(0), at(1)]
    };
    (pair("origin"), pair("cell"))
}

/// A cell's height in whole physical pixels, as a row of text's: what a flow sets a block in.
pub(super) fn cell_px(state: &Value) -> u64 {
    let (_, [_, height]) = grid(state);
    height.round() as u64
}

/// A left click on the selected window's text, at pixel `y` from its text area's top and in the
/// middle of cell `column` from its left.
pub(super) fn click(app: &mut App, y: u64, column: u64) {
    let state = app.state();
    let ([x0, y0], [width, height]) = grid(&state);
    let windows = state["windows"].as_array().expect("windows");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .expect("a selected window");
    let cell = |key: &str| window["area"][key].as_f64().expect("an area's cell");
    let at = json!({
        "x": x0 + (cell("column") + column as f64 + 0.5) * width,
        "y": y0 + cell("row") * height + y as f64,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn rows_have_tops_and_heights_and_a_click_finds_its_row_by_them() {
    let scratch = Scratch::new("row-heights");
    let lines: String = (0..40).map(|line| format!("l{line}\n")).collect();
    let file = scratch.write("lines.txt", lines.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    let h = cell_px(&app.state());
    assert!(h > 0, "a cell has a height");
    let set = json!({ "start": 0, "end": 40, "blocks": [[1, 3 * h]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );

    // Rows of the cell's height, the block three rows' worth, each top below the last.
    let state = app.state();
    let (tops, heights) = (numbers(&state, "tops"), numbers(&state, "heights"));
    assert_eq!(tops[..4], [0, h, 2 * h, 5 * h]);
    assert_eq!(heights[..4], [h, h, 3 * h, h]);
    assert_eq!(tops.len(), state["text"]["rows"].as_array().unwrap().len());
    for (index, pair) in tops.windows(2).enumerate() {
        assert_eq!(
            pair[1],
            pair[0] + heights[index],
            "row {index} ends where the next starts"
        );
    }

    // A row's first and last pixels are its own; the block's go to the end of its line.
    click(&mut app, h / 2, 1);
    assert_eq!(cursor(&app.state()), (0, 1), "the middle of l0");
    click(&mut app, 2 * h - 1, 0);
    assert_eq!(cursor(&app.state()), (1, 0), "l1's last pixel");
    click(&mut app, 2 * h, 0);
    assert_eq!(
        cursor(&app.state()),
        (1, 2),
        "the block's first pixel: l1's end"
    );
    click(&mut app, 5 * h - 1, 0);
    assert_eq!(cursor(&app.state()), (1, 2), "the block's last pixel");
    click(&mut app, 5 * h, 1);
    assert_eq!(cursor(&app.state()), (2, 1), "l2's first pixel");

    // From a top past the block, the tops start at 0 again and clicks count from there.
    app.send_keys("M-< C-u 3 C-v");
    let state = app.state();
    assert_eq!(state["text"]["rows"][0], "l2");
    assert_eq!(numbers(&state, "tops")[..2], [0, h]);
    click(&mut app, h + 1, 1);
    assert_eq!(cursor(&app.state()), (3, 1), "the second row, l3");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_click_on_a_wrapped_lines_next_row_lands_on_that_row() {
    let scratch = Scratch::new("row-heights-wrap");
    let text = format!("{}\nnext\n", "word ".repeat(100));
    let file = scratch.write("prose.txt", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.send_keys("C-x x t");
    let h = cell_px(&app.state());
    let set = json!({ "start": 0, "end": 2, "blocks": [[0, 2 * h]] });
    assert_eq!(
        app.call("set-blocks", Some(set)),
        json!({ "changed": true })
    );

    let state = app.state();
    let rows = state["text"]["rows"].as_array().expect("rows").clone();
    let (tops, heights) = (numbers(&state, "tops"), numbers(&state, "heights"));
    assert_eq!(heights[0], h);
    let block = (rows.iter())
        .position(|row| row == &json!({ "block": 2 * h }))
        .expect("the block below the long line");
    assert!(block >= 2, "the long line wraps over rows before its block");
    assert_eq!((tops[block], heights[block]), (block as u64 * h, 2 * h));
    assert_eq!(
        tops[block + 1],
        (block as u64 + 2) * h,
        "the next line after the block"
    );

    // The first row's text ends where the second starts.
    let first = rows[0].as_str().expect("a row of text").len() as u64;
    click(&mut app, h + h / 2, 2);
    assert_eq!(
        cursor(&app.state()),
        (0, first + 2),
        "on the second row, two cells in"
    );
    click(&mut app, tops[block + 1], 0);
    assert_eq!(cursor(&app.state()), (1, 0), "the line after the block");
}
