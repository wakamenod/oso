//! OCaml's keys in the running app (ADR 0378): `C-c C-a` goes from an implementation to its interface and
//! back, and makes no file; `*` makes a comment of an empty pair. The moves by defun, `imenu` and the
//! agent's `outline` have the grammar's items. `RET` and `TAB` go by the mode's rules. A `dune` file has a mode of its own, and so has opam's.
//! The server of a trusted project's own switch finds `dune` beside itself.
//!
//! Must not depend on: OCaml or its server installed; the fake server stands in for it. What each check
//! of a switch refuses is `servers/find/switch.rs`'s own tests'.

use serde_json::json;

use super::agent::let_in;
use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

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

/// A lexer's and a parser's file: `RET` keeps the column, `M-;` writes OCaml's comment, and the rules are listed, with
/// what stands in OCaml's braces taken for none.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_lexer_and_a_parser_have_their_modes() {
    let scratch = Scratch::new("lexyacc");
    scratch.write("made/.git/HEAD", b"");
    let lexer = "let digit = ['0'-'9']\nrule token = parse\n  | digit { \"}\" }\n";
    let lexer = scratch.write("made/lexer.mll", lexer.as_bytes());
    let parser = "%token <int> INT\n%%\nmain:\n  | INT { let rule = $1 in rule }\n";
    let parser = scratch.write("made/parser.mly", parser.as_bytes());
    let coloured = |state: &serde_json::Value| state["buffer"]["highlighted"] == true;
    let mut app = App::start(Some(&lexer), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", coloured);

    app.send_keys("C-n C-n C-e RET | SPC e o f SPC { SPC E SPC }");
    app.send_keys("C-p C-p C-e M-; c");
    let rows = app.call("get-text", Some(json!({ "start_row": 1, "rows": 3 })))["rows"].clone();
    assert_eq!(rows[0], "rule token = parse (* c *)");
    assert_eq!(rows[1], "  | digit { \"}\" }");
    assert_eq!(rows[2], "  | eof { E }");
    app.wait_for("highlights", coloured);
    app.send_keys("M-< M-g i");
    app.send_keys("t o k RET");
    assert_eq!(app.state()["cursor"]["row"], 1);
    app.send_keys("C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);

    let mut agent = let_in(&mut app);
    for (file, expected) in [
        (
            &lexer,
            "ocamllex, 4 lines, 2 definitions\n1-1 const digit\n2-4 fn token\n",
        ),
        (&parser, "menhir, 4 lines, 1 definition\n3-4 fn main\n"),
    ] {
        let outline = agent
            .call("outline", Some(json!({ "path": file })))
            .unwrap();
        assert_eq!(outline["text"], format!("{}: {expected}", file.display()));
    }
}

/// ADR 0378, step 4: the project's own server starts with its directory first in its `PATH`, and again
/// so at a restart. It asks by name for a `dune` that stands beside it and nowhere else. In a directory that
/// dune would pass over from a project above, it is told its root.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_switch_s_server_finds_what_stands_beside_it() {
    let scratch = Scratch::new("ocaml-switch");
    set_mode(scratch.path(), 0o700);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {}, "serverInfo": {"name": "fake"}}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]})
        .to_string()
        .as_bytes(),
    );
    let config = scratch.write("conf/config.toml", b"");
    let fake = super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server"));
    let server = format!(
        "#!/bin/sh\noso-made-up-dune >&2\necho \"dune's root: ${{DUNE_ROOT-its own}}.\" >&2\nexec {fake:?} {:?}\n",
        script.to_str().unwrap()
    );
    for (name, body) in [
        ("ocamllsp", server.as_str()),
        (
            "oso-made-up-dune",
            "#!/bin/sh\necho \"the switch's own dune\"\n",
        ),
    ] {
        let path = scratch.write(&format!("proj-ml/_opam/bin/{name}"), body.as_bytes());
        set_mode(&path, 0o755);
    }
    for directory in ["proj-ml", "proj-ml/_opam", "proj-ml/_opam/bin"] {
        set_mode(&scratch.path().join(directory), 0o755);
    }
    let file = scratch.write("proj-ml/tide.ml", b"let up x = x + 1\n");
    let root = project(&scratch, "proj-ml", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    set_mode(&record, 0o600);

    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    modeline_has(&mut app, "OCaml's server", "proj-ml  lsp  ");
    let log = lsp_log_with(&mut app, "tide.ml", "the switch's own dune", 1);
    let own = root.join("_opam/bin/ocamllsp");
    assert!(log.contains(&format!("started {}", own.display())), "{log}");

    app.send_keys("M-x l s p - r e s t a r t RET");
    lsp_log_with(&mut app, "tide.ml", "the switch's own dune", 2);
    lsp_log_with(&mut app, "tide.ml", "dune's root: its own.", 2);

    // A project above it that would leave this one out: looked at again at each start.
    scratch.write("dune-project", b"");
    let hidden = scratch.path().join(".worktrees/proj-ml");
    std::fs::create_dir(scratch.path().join(".worktrees")).unwrap();
    drop(app);
    std::fs::rename(&root, &hidden).unwrap();
    std::fs::write(hidden.join("dune-project"), "").unwrap();
    std::fs::write(&record, record_line(&hidden)).unwrap();
    let file = hidden.join("tide.ml");
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    let told = format!("dune's root: {}.", hidden.display());
    lsp_log_with(&mut app, "tide.ml", &told, 1);
}

/// ADR 0361, step 10a: the build of a dune project, by the `dune` of its own switch, with that switch
/// first in its `PATH`, and the place of the compiler's error.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_build_by_the_switch_s_dune_leads_to_its_error() {
    let scratch = Scratch::new("ocaml-build");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-ml/bin/tide.ml", b"let a = 1\nlet up : int = a ^ 1\n");
    scratch.write("proj-ml/dune-project", b"(lang dune 3.0)\n");
    // Says the error only if it was started as it should be.
    let script = "#!/bin/sh\n[ \"$*\" = 'build --root .' ] || exit 7\n\
        [ \"${PATH%%:*}\" = \"$(pwd -P)/_opam/bin\" ] || exit 8\n\
        cat <<'END'\nFile \"bin/tide.ml\", line 1, characters 4-5:\n1 | let a = 1\n        ^\n\
        Warning 32 [unused-value-declaration]: unused value a.\n\
        File \"bin/tide.ml\", line 2, characters 15-16:\n2 | let up : int = a ^ 1\n                   ^\n\
        Error: The value a has type int but an expression was expected of type string\nEND\nexit 1\n";
    let dune = scratch.write("proj-ml/_opam/bin/dune", script.as_bytes());
    for directory in ["proj-ml", "proj-ml/_opam", "proj-ml/_opam/bin"] {
        set_mode(&scratch.path().join(directory), 0o755);
    }
    set_mode(&dune, 0o755);
    let root = project(&scratch, "proj-ml", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    let config = scratch.write(
        "conf/config.toml",
        b"[lsp.servers.ocamllsp]\ncommand = [\"/made/up/ocamllsp\"]\n",
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("the file's project", |state| {
        let known = (state["modeline"].as_str()).is_some_and(|line| line.contains("proj-ml"));
        known && state["buffer"]["secret"] == false
    });

    app.send_keys("C-x p c");
    app.wait_for("the two rows", |state| {
        state["prompts"][0]["completion"]["rows"]
            == json!([
                "_opam/bin/dune build --root .",
                "_opam/bin/dune test --root ."
            ])
    });
    app.send_keys("C-n RET");
    // The line that tells the end is withheld, and the state has no modeline beside it until a key.
    app.wait_for("the build's end", |state| state["modeline"].is_null());
    app.send_keys("C-x `");
    let state = app.wait_for("the error, past the warning", |state| {
        state["buffer"]["name"] == "tide.ml" && state["cursor"]["row"] == 1
    });
    assert_eq!(state["cursor"]["column"], 15);
}
