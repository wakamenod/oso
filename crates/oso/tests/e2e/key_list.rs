//! The key list in a running instance (ADR 0117, step 6; ADR 0315): `C-h` after a prefix
//! shows it at once where a completion's float opens, `C-g` closes it with the prefix, a prefix
//! that waits its delay shows it by itself, and a key that runs a command closes it.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. What it lists,
//! in what words, its pages and its place are in the dispatcher's and the draw's tests.

use std::thread;
use std::time::Duration;

use serde_json::json;

use super::harness::{App, Scratch, window_px};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_prefix_lists_its_keys_and_the_next_key_closes_the_list() {
    let scratch = Scratch::new("key-list-flow");
    let file = scratch.write("notes.txt", b"one\ntwo\nthree\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    let state = app.wait_until_ready();
    // The lower half of the window's text, which `C-x`'s list reaches in any window, as it is
    // taller than half of one this small: away from the cursor, on the first row, from the echo
    // row, which shows the keys typed, and from the status row, which says the region's size
    // while one shows (ADR 0300).
    let (_, area) = window_px(&state);
    let cell = state["grid"]["cell"][1].as_f64().expect("a cell's height");
    let text = state["windows"][0]["rows"]
        .as_f64()
        .expect("the window's text rows");
    let end = area.start + (text * cell) as u32;
    let lower = area.start + (end - area.start) / 2..end;
    let before = app.screenshot();

    // `C-h` goes past `send_keys`, whose guard takes a prefix still pending for a key from
    // outside unless the keys sent last left it: the list takes `C-h`, and `C-x` stays.
    app.send_keys("C-x");
    app.call("send-keys", Some(json!({ "keys": "C-h" })));
    assert_eq!(app.state()["keys"]["pending"], "C-x");
    let listed = app.screenshot();
    assert!(
        listed.differs_in(&before, lower.clone()) > 0,
        "C-h shows the list at once"
    );

    app.send_keys("C-g");
    assert_eq!(app.state()["keys"]["pending"], "");
    assert_eq!(
        app.screenshot().differs_in(&before, lower.clone()),
        0,
        "C-g leaves no list"
    );

    // Its delay is 1 s unless `[key-list] delay` says.
    app.send_keys("C-x");
    thread::sleep(Duration::from_millis(1500));
    assert!(
        app.screenshot().differs_in(&before, lower.clone()) > 0,
        "the list shows after its delay"
    );

    // `C-x h` marks the buffer, three lines at the top, and says so on the echo row.
    app.send_keys("h");
    let state = app.state();
    assert_eq!(state["keys"]["pending"], "");
    assert_eq!(state["echo"], "Mark set");
    assert_eq!(
        app.screenshot().differs_in(&before, lower),
        0,
        "the command closed the list"
    );
}
