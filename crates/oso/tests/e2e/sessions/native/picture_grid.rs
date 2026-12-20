//! Several pictures of a native session's transcript as a grid (ADR 0325), with the fake
//! `claude -p`: a tool's result brings three synthetic PNGs, which show under one label line as
//! tiles of one block. `C-f` and `C-b` on the label go from one to the next, its name on the
//! label and a line around its tile, and on from the last; a press on a tile opens its file in
//! image-mode, as `RET` does. Once the turn ends and folds, the grid stays under its line. Where
//! the helper reads no pictures, the label stands alone and keeps its keys as any line's.
//!
//! Must not depend on: the app's internals, or what the unit tests cover: where the tiles go,
//! the rows `C-n` goes by, counts and groups.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::png::{PICTURE_LEVELS, Png, near};
use super::pictures::{FOLD, after, base64, blocks, folding_fake, png, started};
use super::{Flow, MESSAGE, text, untimed};

/// The pictures' size, and the colour of each.
const SIZE: (u32, u32) = (90, 60);
const COLOURS: [[u8; 3]; 3] = [[200, 40, 40], [40, 160, 60], [50, 70, 210]];

/// The id of the call that brings them.
const CALL: &str = "toolu_e2egrid";

/// What the fake prints: the person's message replayed, then a tool's call and its result, the
/// pictures. The turn stays open, its rows in sight.
fn stream() -> String {
    let images: Vec<Value> = (COLOURS.iter())
        .map(|colour| {
            json!({"type": "image", "source": {
                "type": "base64", "media_type": "image/png", "data": base64(&png(SIZE, *colour))
            }})
        })
        .collect();
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": CALL, "name": "mcp__shots__take", "input": {}},
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": CALL, "content": images},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// What the label says with picture `n` at point.
fn label(n: usize) -> String {
    format!("3 images · {CALL}-{n}.png · ")
}

/// The left, top, right and bottom of `shot`'s pixels of `colour`.
fn bounds(shot: &Png, colour: [u8; 3]) -> Option<[usize; 4]> {
    (shot.rgba.chunks_exact(4).enumerate())
        .filter(|(_, pixel)| near(pixel, colour, PICTURE_LEVELS))
        .map(|(at, _)| (at % shot.width as usize, at / shot.width as usize))
        .fold(None, |found, (x, y)| {
            let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
            Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
        })
}

/// A screenshot once each picture's pixels show in it, and where each does.
fn all_drawn(app: &mut App) -> (Png, [[usize; 4]; 3]) {
    for _ in 0..100 {
        let shot = app.screenshot();
        if let [Some(a), Some(b), Some(c)] = COLOURS.map(|colour| bounds(&shot, colour)) {
            return (shot, [a, b, c]);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("the pictures never showed");
}

/// The pixel of `shot` in the middle of the line around a tile at point, left of its picture at
/// `place`.
fn mark([left, top, _, bottom]: [usize; 4], shot: &Png, scale: f64) -> [u8; 3] {
    let beside = if scale > 1.5 { 4 } else { 2 };
    let at = (top + bottom) / 2 * shot.width as usize + left - beside;
    shot.rgba[at * 4..at * 4 + 3].try_into().unwrap()
}

/// `C-f` and `C-b` on the label, the line around the tile with them, and a press on the third.
fn keys_and_a_press_go_among_the_tiles(app: &mut App, line: usize) {
    let state = app.wait_for("the grid's block", |state| blocks(state).len() == 1);
    let scale = state["scale"].as_f64().expect("the window's scale");
    let (shot, places) = all_drawn(app);
    let [first, second, _] = places;
    assert!(first[2] < second[0], "side by side: {places:?}");
    let marks = |shot: &Png| [first, second].map(|place| mark(place, shot, scale));
    let none = marks(&shot);

    app.send_keys("M-<");
    app.run_command("next-line", Some(i64::try_from(line).unwrap()))
        .unwrap();
    app.send_keys("C-f");
    app.wait_for("the second's name", |state| text(state).contains(&label(1)));
    let on_second = marks(&app.screenshot());
    assert_eq!(on_second[0], none[0], "no line around the first");
    assert_ne!(on_second[1], none[1], "a line around the second");
    app.send_keys("C-b");
    app.wait_for("the first's name", |state| text(state).contains(&label(0)));
    let on_first = marks(&app.screenshot());
    assert_eq!(
        on_first,
        [on_second[1], none[1]],
        "and then around the first"
    );

    // Past the last, on from the label line's end, as on any line.
    app.run_command("forward-char", Some(3)).unwrap();
    let state = app.wait_for("the third's name", |state| text(state).contains(&label(2)));
    assert_eq!(state["cursor"]["row"], json!(line + 1), "{state}");

    let at = json!({"x": (first[0] + first[2]) / 2, "y": (first[1] + first[3]) / 2});
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
    let opened = format!("{CALL}-0.png");
    app.wait_for("the pressed picture in image-mode", |state| {
        state["buffer"]["name"] == opened.as_str()
            && (state["buffers"].as_array().into_iter().flatten())
                .any(|buffer| buffer["name"] == opened.as_str() && buffer["kind"] == "image")
    });
    app.send_keys("C-x o");
    let state = app.wait_for("the session again", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(
        text(&state).contains(&label(0)),
        "the press put it at point"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn several_pictures_show_as_tiles_under_one_label_and_keys_and_a_press_go_among_them() {
    let flow = Flow::with("native-picture-grid", &folding_fake(), &stream());
    let mut app = started(&flow);
    let state = app.wait_for("the label", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains(&label(0))
    });
    let shown = text(&state);
    assert_eq!(shown.matches(&format!("{CALL}-")).count(), 1, "{shown}");
    let line = (shown.lines())
        .position(|line| line.starts_with("    3 images · "))
        .unwrap();
    if crate::images::PICTURES {
        keys_and_a_press_go_among_the_tiles(&mut app, line);
    }

    flow.scratch.write("after.jsonl", after().as_bytes());
    flow.scratch.write(FOLD, b"");
    let folded = format!("▸ Worked 1.0 s · 1 tool (take 1)\n  {}", label(0));
    let state = app.wait_for("the folded turn", |state| {
        let shown = text(state);
        shown.contains("Here it is.") && shown.contains("▸ Worked")
    });
    assert!(untimed(&text(&state)).contains(&folded), "{state}");
    if crate::images::PICTURES {
        app.wait_for("the folded turn's block", |state| blocks(state).len() == 1);
    }

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
