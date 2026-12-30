//! OCaml's keys in the running app (ADR 0378): `C-c C-a` goes from an implementation to its interface and
//! back, and makes no file; `*` makes a comment of an empty pair. The moves by defun, `imenu` and the
//! agent's `outline` have the grammar's items. `RET` and `TAB` go by the mode's rules. A `dune` file has a mode of its own, and so has opam's.
//!
//! Must not depend on: OCaml or its server installed.

use serde_json::json;

use super::agent::let_in;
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

/// Two items on one line, which the lines do not tell apart: the grammar's items reach the app.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_grammars_items_are_moved_by_and_listed() {
    const TEXT: &str = "open Base\n\nmodule Tide = struct let depth = 3 let up x = x + depth end\n";
    let scratch = Scratch::new("ocaml-items");
    // An agent reads the files of a project alone.
    scratch.write("made/.git/HEAD", b"");
    let file = scratch.write("made/tide.ml", TEXT.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);
    let at = |needle: &str| TEXT.find(needle).unwrap();

    app.send_keys("M-> C-M-a");
    assert_eq!(app.state()["cursor"]["offset"], at("let up"));
    app.send_keys("M-g i");
    app.send_keys("c o n s t SPC d e p t h RET");
    assert_eq!(app.state()["cursor"]["offset"], at("let depth"));

    let mut agent = let_in(&mut app);
    let outline = agent
        .call("outline", Some(json!({ "path": file })))
        .unwrap();
    assert_eq!(
        outline["text"],
        format!(
            "{}: ocaml, 3 lines, 3 definitions\n3-3 module Tide\n  3-3 const depth\n  3-3 fn up\n",
            file.display()
        )
    );
}

/// A `match` typed with `RET` alone, then a line put right with `TAB`.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_match_typed_with_ret_stands_where_it_should() {
    let scratch = Scratch::new("ocaml-indent");
    let file = scratch.write("tide.ml", b"let up x =\n  match x with");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();

    app.send_keys("M-> RET | SPC 0 SPC - > RET 1 RET");
    // The bar goes back below the one before when `RET` leaves its line.
    app.send_keys("| SPC _ SPC - > RET 2 C-a TAB");
    let state = app.state();
    assert_eq!(state["cursor"]["row"], 5);
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 6 })))["rows"].clone();
    assert_eq!(
        rows,
        json!([
            "let up x =",
            "  match x with",
            "  | 0 ->",
            "      1",
            "  | _ ->",
            "      2"
        ])
    );
}

/// A stanza typed with `RET` alone, then found by the reader's stanzas, and a comment.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dune_file_has_its_indentation_stanzas_and_comments() {
    let scratch = Scratch::new("dune");
    // An agent reads the files of a project alone.
    scratch.write("made/.git/HEAD", b"");
    let file = scratch.write("made/dune", b"(library\n (name tide))\n\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);

    app.send_keys("M-> ( r u l e RET ( a l i a s SPC a RET b");
    app.send_keys("M-< C-e M-; c");
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 6 })))["rows"].clone();
    assert_eq!(
        rows,
        json!([
            "(library ; c",
            " (name tide))",
            "",
            "(rule",
            " (alias a",
            "  b))"
        ])
    );

    // The rows are the worker's once it has read the last key.
    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);
    app.send_keys("M-g i");
    app.send_keys("r u l e RET");
    assert_eq!(app.state()["cursor"]["row"], 3);

    app.send_keys("C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    let mut agent = let_in(&mut app);
    let outline = agent
        .call("outline", Some(json!({ "path": file })))
        .unwrap();
    assert_eq!(
        outline["text"],
        format!(
            "{}: dune, 6 lines, 2 definitions\n1-2 block library (name tide)\n4-6 block rule (alias a b)\n",
            file.display()
        )
    );
}

/// An opam file's list, opened between its brackets by `RET`, a comment, and its fields and sections.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_opam_file_has_its_indentation_fields_and_comments() {
    let scratch = Scratch::new("opam");
    scratch.write("made/.git/HEAD", b"");
    let text = b"name: \"tide\"\nurl {\n  src: \"a\"\n}\n";
    let file = scratch.write("made/tide.opam", text);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);

    app.send_keys("C-e M-; c");
    app.send_keys("M-> d e p e n d s : SPC [ RET \" a \" RET \" b");
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 8 })))["rows"].clone();
    assert_eq!(
        rows,
        json!([
            "name: \"tide\" # c",
            "url {",
            "  src: \"a\"",
            "}",
            "depends: [",
            "  \"a\"",
            "  \"b\"",
            "]"
        ])
    );

    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);
    app.send_keys("M-g i");
    app.send_keys("d e p RET");
    assert_eq!(app.state()["cursor"]["row"], 4);

    app.send_keys("C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    let mut agent = let_in(&mut app);
    let outline = agent
        .call("outline", Some(json!({ "path": file })))
        .unwrap();
    assert_eq!(
        outline["text"],
        format!(
            "{}: opam, 8 lines, 3 definitions\n1-1 field name\n2-4 block url\n5-8 field depends\n",
            file.display()
        )
    );
}
