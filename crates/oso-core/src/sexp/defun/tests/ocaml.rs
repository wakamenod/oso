//! Tests of motion by OCaml's defuns (ADR 0378).
//!
//! Must not depend on: `window` or `word`.

use super::*;

const TIDES: &str = "open Base\n\n(** A tide. *)\ntype t =\n  { high : int;\n    low : int }\n[@@deriving show]\n\nlet rec up n =\n  let x = f n in\n  let y =\n    g x\n  in\n  down y\n\nand down n = n\n\nmodule Port = struct\n  let depth = 3\n\n  let draught () =\n    let z = 1 in\n    z\nend\n\nlet () = up 1\n";

fn at(text: &str, needle: &str) -> String {
    let at = text.find(needle).unwrap();
    format!("{}|{}", &text[..at], &text[at..])
}

#[test]
fn items_are_defuns_and_an_expressions_let_is_none() {
    let go = |from: &str, motion, n| go(Table::Ocaml, &at(TIDES, from), motion, n);
    assert_eq!(go("down y", BEGIN, 1), at(TIDES, "let rec"));
    assert_eq!(go("let rec", BEGIN, 1), at(TIDES, "type t"));
    // Past the first item it goes to the start: an `open` is none.
    assert_eq!(go("type t", BEGIN, 1), at(TIDES, "open"));
    assert_eq!(go("open", BEGIN, -1), at(TIDES, "type t"));
    assert_eq!(go("let rec", BEGIN, -1), at(TIDES, "and down"));
    assert_eq!(go("and down", BEGIN, -1), at(TIDES, "module"));
    assert_eq!(go("module", BEGIN, -1), at(TIDES, "let depth"));
    assert_eq!(go("z\nend", BEGIN, 1), at(TIDES, "let draught"));
    assert_eq!(go("let draught", BEGIN, -1), at(TIDES, "let ()"));
    assert_eq!(go("let y", END, 1), at(TIDES, "\nand down"));
    assert_eq!(go("{ high", END, 1), at(TIDES, "\nlet rec"));
    assert_eq!(go("z\nend", END, 1), at(TIDES, "end\n\nlet ()"));
    assert_eq!(go("module", END, 1), at(TIDES, "\nlet ()"));
}

#[test]
fn an_item_is_marked_with_its_documentation_and_attributes() {
    let marked = |start: &str, end: &str| {
        TIDES
            .replacen(end, &format!("]{end}"), 1)
            .replacen(start, &format!("[{start}"), 1)
    };
    for from in ["(** A", "type t", "low", "[@@der"] {
        assert_eq!(
            bounds(Table::Ocaml, &at(TIDES, from)),
            marked("(** A tide", "\nlet rec"),
            "{from}"
        );
    }
    assert_eq!(
        bounds(Table::Ocaml, &at(TIDES, "let z")),
        marked("  let draught", "end\n\nlet ()")
    );
}

#[test]
fn an_item_lasts_to_the_next_or_past_its_semicolons() {
    let end = |case| go(Table::Ocaml, case, END, 1);
    assert_eq!(
        end("|let x = 1;;\nprint x;;\nlet y = 2\n"),
        "let x = 1;;\n|print x;;\nlet y = 2\n"
    );
    assert_eq!(
        end("|let f = function\n| A -> 1\n\n| B -> 2\n\n[@@@warning \"-32\"]\n"),
        "let f = function\n| A -> 1\n\n| B -> 2\n|\n[@@@warning \"-32\"]\n"
    );
    assert_eq!(
        end("|let x = (\n  1\n)\n#use \"a.ml\"\n"),
        "let x = (\n  1\n)\n|#use \"a.ml\"\n"
    );
    assert_eq!(
        end("|let x =\n  1\n\nopen A\n\nlet y = 2\n"),
        "let x =\n  1\n|\nopen A\n\nlet y = 2\n"
    );
    // Nothing but blanks after it, and no last line break.
    assert_eq!(end("|let x =\n  1\n\n"), "let x =\n  1\n|\n");
    assert_eq!(end("|let x =\n  1"), "let x =\n  1|");
}

/// Of the comments around a `val`, the one just below it that a blank line follows is its own.
#[test]
fn a_comment_goes_with_what_it_is_beside() {
    let text = "val a : int\n(** Of a,\n\n    and more. *)\n\n(** Of b,\n    and more. *)\nval b : int\n\nval c : int\n(* d *)\nval d : int\n";
    let marked = |from, start: &str, end: &str| {
        assert_eq!(
            bounds(Table::Ocaml, &at(text, from)),
            text.replacen(end, &format!("]{end}"), 1)
                .replacen(start, &format!("[{start}"), 1),
            "{from}"
        );
    };
    marked("val a", "val a", "\n(** Of b");
    marked("val c", "val c", "(* d *)");
    let end = text.replacen("(* d", "[(* d", 1) + "]";
    assert_eq!(bounds(Table::Ocaml, &at(text, "val d")), end);
}

#[test]
fn what_holds_a_line_tells_whether_it_is_an_item() {
    let starts = |text: &str| {
        let display = display(text);
        let syntax = Syntax::new(&display, None, Table::Ocaml);
        let heads = defun_heads(&syntax, 100, &mut WalkBudget::new());
        (heads.into_iter())
            .map(|at| text[at..].lines().next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        starts(
            "module Make\n    (A : S)\n    (B : sig\n      type u\n    end) = struct\n  module E = struct\n  end\n\n  (* a *)\n  let a =\n    let b =\n      1\n    in\n    b\n\n  include A\nend\n"
        ),
        ["module Make", "type u", "module E = struct", "let a ="]
    );
    assert_eq!(
        starts(
            "class c = object\n  val x = 1\nend\n\nlet f () =\n  let module M = struct\n    let g = 1\n  end in\n  M.g\n"
        ),
        ["class c = object", "let f () =", "let g = 1"]
    );
}

/// Until the highlights tell (ADR 0378, step 2), a comment's or a string's line may look like an item.
#[test]
fn a_comments_text_may_look_like_an_item() {
    let text = "let a = 1\n(*\nlet b = 2\n*)\nlet c = 3\n";
    let from = at(text, "let a");
    assert_eq!(go(Table::Ocaml, &from, BEGIN, -1), at(text, "let b"));
    let comment = text.find("(*").unwrap();
    let highlights = highlights(text, &[(comment, "(*\nlet b = 2\n*)", Highlight::Comment)]);
    assert_eq!(
        go_in(Table::Ocaml, &from, Some(&highlights), BEGIN, -1),
        at(text, "let c")
    );
}

/// A long body of `let`s at two depths is read once for each, both ways.
#[test]
fn a_long_functions_defun_is_found_within_the_budget() {
    let body: String = (0..2000)
        .map(|n| format!("  let a{n} =\n    let b =\n      {n}\n    in\n    b\n  in\n"))
        .collect();
    let text = format!("let z = 1\n\nlet f () =\n{body}  0\n\nlet y = 2\n");
    assert_eq!(
        go(Table::Ocaml, &at(&text, "\nlet y"), BEGIN, 1),
        at(&text, "let f")
    );
    assert_eq!(
        go(Table::Ocaml, &at(&text, "let f"), BEGIN, -1),
        at(&text, "let y")
    );
    assert_eq!(
        go(Table::Ocaml, &at(&text, "let a9 "), END, 1),
        at(&text, "\nlet y")
    );
}
