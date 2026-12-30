//! OCaml's keys in the running app (ADR 0378): `C-c C-a` goes from an implementation to its interface and
//! back, and makes no file; `*` makes a comment of an empty pair.
//!
//! Must not depend on: OCaml or its server installed.

use serde_json::json;

use super::harness::{App, Scratch};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_c_c_a_goes_between_an_implementation_and_its_interface() {
    let scratch = Scratch::new("ocaml");
    let tide = scratch.write("tide.ml", b"let up x =\n  begin x end\n\nlet down = 1\n");
    scratch.write("tide.mli", b"val up : int -> int\n");
    let moon = scratch.write("moon.ml", b"let phase = 1\n");
    let mut app = App::start(Some(&tide), scratch.path());
    app.wait_until_ready();

    // Over a `begin` with its `end`, and past an item.
    app.send_keys("C-n C-M-f");
    assert_eq!(app.state()["cursor"]["offset"], 24);
    app.send_keys("M-< C-M-e ( *");
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 4 })))["rows"].clone();
    assert_eq!(
        rows,
        json!(["let up x =", "  begin x end", "(*  *)", "let down = 1"])
    );

    app.send_keys("C-c C-a");
    app.wait_for("the interface", |state| {
        state["buffer"]["name"] == "tide.mli" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("C-c C-a");
    app.wait_for("the implementation again", |state| {
        state["buffer"]["name"] == "tide.ml"
    });

    app.open_file(&moon);
    app.wait_for("another file", |state| {
        state["buffer"]["name"] == "moon.ml" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("C-c C-a");
    app.wait_for("why nothing opens", |state| {
        state["echo"] == "No moon.mli beside this file"
    });
    assert_eq!(app.state()["buffer"]["name"], "moon.ml");
    assert!(!scratch.path().join("moon.mli").exists());
}
