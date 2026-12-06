//! Folds through a running instance (ADR 0229): `fold` over the socket joins a heading and
//! its body into one row with a placeholder, `C-e`, `C-f` and `C-b` step over it, a fold made
//! over point takes it to the fold's end, a jump into a fold shows it for good, and isearch
//! shows the fold over its match only while it is current.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. How folds move,
//! nest and wrap is in oso-core's tests, and what each command does to them in the
//! dispatcher's.

use serde_json::{Value, json};

use super::cursor;
use super::harness::{App, Scratch};

// `* A` with its body, then `* B`: the body, 3..17, is the fold.
const TEXT: &str = "* A\nbody a\nmore a\n* B\nbody b\n";

fn folds(state: &Value) -> Vec<(u64, u64)> {
    state["folds"]["shown"]
        .as_array()
        .expect("the folds in view")
        .iter()
        .map(|fold| {
            (
                fold["start"].as_u64().expect("a fold's start"),
                fold["end"].as_u64().expect("a fold's end"),
            )
        })
        .collect()
}

fn rows(state: &Value) -> Value {
    state["text"]["rows"].clone()
}

fn offset(state: &Value) -> u64 {
    state["cursor"]["offset"]
        .as_u64()
        .expect("the cursor's offset")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_fold_shows_as_its_placeholder_and_jumps_and_searches_show_it() {
    let scratch = Scratch::new("folds");
    let file = scratch.write("notes.txt", TEXT.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();

    let folded = app.call("fold", Some(json!({ "start": 3, "end": 17 })));
    assert_eq!(folded, json!({ "folded": 1 }));
    let state = app.state();
    assert_eq!(folds(&state), [(3, 17)]);
    assert_eq!(state["folds"]["shown"][0]["lines"], json!([0, 2]));
    assert_eq!(rows(&state), json!(["* A...", "* B", "body b", ""]));
    assert_eq!(offset(&state), 0, "point before the fold stays");

    // `C-e` goes to the fold's start, as Emacs's `end-of-line` reads the hidden text and point
    // adjustment takes it back out; `C-f` over the placeholder to the fold's end, and again past
    // the line break: the next heading.
    app.send_keys("C-e");
    assert_eq!(offset(&app.state()), 3);
    app.send_keys("C-f");
    assert_eq!(offset(&app.state()), 17);
    app.send_keys("C-f");
    let state = app.state();
    assert_eq!(offset(&state), 18);
    assert_eq!(
        cursor(&state),
        (3, 0),
        "buffer lines, the hidden ones counted"
    );

    // A jump into the fold shows it for good.
    app.send_keys("M-g g 2 RET");
    let state = app.state();
    assert_eq!(offset(&state), 4);
    assert!(folds(&state).is_empty());
    assert_eq!(
        rows(&state),
        json!(["* A", "body a", "more a", "* B", "body b", ""])
    );

    // Folding over point takes it to the fold's end, so that the next key does not show it.
    app.call(
        "fold",
        Some(json!({ "start": 3, "end": 17, "placeholder": " ▼" })),
    );
    let state = app.state();
    assert_eq!(offset(&state), 17);
    app.send_keys("C-b");
    let state = app.state();
    assert_eq!(offset(&state), 3, "C-b from the end goes to the start");
    assert_eq!(folds(&state), [(3, 17)]);
    assert_eq!(rows(&state)[0], "* A ▼");

    // isearch shows the fold over its match while it is current, and `C-g` folds it again
    // and goes back.
    app.send_keys("M-<");
    app.send_keys("C-s m o r e");
    let state = app.wait_for("the match", |state| offset(state) == 15);
    assert!(folds(&state).is_empty(), "the match's fold shows");
    app.send_keys("C-g");
    let state = app.wait_for("isearch quit", |state| state["isearch"].is_null());
    assert_eq!(offset(&state), 0);
    assert_eq!(folds(&state), [(3, 17)]);

    let shown = app.call("unfold", Some(json!({ "start": 0, "end": 30 })));
    assert_eq!(shown, json!({ "unfolded": true }));
    assert!(folds(&app.state()).is_empty());
}
