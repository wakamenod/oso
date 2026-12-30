//! Tests of OCaml (ADR 0378): its captures in both grammars, its fences and edits. Its items are in
//! `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;
use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::highlight_tests::{assert_plain, assert_runs, highlighted, highlighted_with, runs};
use super::tests::{LONG, apply, cases};
use super::vue_tests::{found, splices};
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

#[track_caller]
fn assert_ocaml(language: Language, text: &str, expected: &[(&str, Highlight)]) {
    assert_runs(&runs(&highlighted(language, text)), expected);
}

#[test]
fn ocaml_items() {
    assert_ocaml(
        Language::Ocaml,
        "#!/usr/bin/env ocaml\nopen Base\n(* a (* b *) *)\nlet rec go ?(n = 0) ~x y = go n x\nand stop = fun () -> 1.5\n\
         let z = 'c'\ntype 'a t = A of int | B [@@deriving show]\ntype u = { mutable f : bool }\n\
         exception E\nexternal id : 'a -> 'a = \"%identity\"\nmodule M = struct end\n",
        &[
            ("#!/usr/bin/env ocaml", Comment),
            ("open", Keyword),
            ("(* a (* b *) *)", Comment),
            ("let", Keyword),
            ("rec", Keyword),
            ("go", Function),
            ("0", Constant),
            ("go", Function),
            ("and", Keyword),
            ("stop", Function),
            ("fun", Keyword),
            ("1.5", Constant),
            ("let", Keyword),
            ("'c'", String),
            ("type", Keyword),
            ("t", Type),
            ("A", Type),
            ("of", Keyword),
            ("int", Type),
            ("B", Type),
            ("[@@deriving", Macro),
            ("]", Macro),
            ("type", Keyword),
            ("u", Type),
            ("mutable", Keyword),
            ("f", Property),
            ("bool", Type),
            ("exception", Keyword),
            ("E", Type),
            ("external", Keyword),
            ("id", Function),
            ("\"%identity\"", String),
            ("module", Keyword),
            ("M", Type),
            ("struct", Keyword),
            ("end", Keyword),
        ],
    );
}

/// What a `let` binds without parameters is a value, and plain; a function and what is called are
/// functions, and modules in a path are plain.
#[test]
fn ocaml_expressions() {
    let text =
        "let%test \"a\" =\n  let* b = M.f ~c:1 (`D true) in\n  b |> print @@ {q|e|q} [@g] ; h#i\n";
    assert_ocaml(
        Language::Ocaml,
        text,
        &[
            ("let", Keyword),
            ("test", Macro),
            ("\"a\"", String),
            ("let*", Keyword),
            ("f", Function),
            ("c", Property),
            ("1", Constant),
            ("`D", Type),
            ("true", Constant),
            ("in", Keyword),
            ("print", Function),
            ("{q|e|q}", String),
            ("[@g]", Macro),
            ("i", Function),
        ],
    );
    assert_plain(&runs(&highlighted(Language::Ocaml, text)), "M");
}

/// `include … with type t := t` is an error to the grammar of implementations.
#[test]
fn an_ocaml_interface_has_its_own_grammar() {
    let text = "include S with type t := t\nval f : int -> t (** Doc. *)\n";
    assert_ocaml(
        Language::OcamlInterface,
        text,
        &[
            ("include", Keyword),
            ("S", Type),
            ("with", Keyword),
            ("type", Keyword),
            ("t", Type),
            ("t", Type),
            ("val", Keyword),
            ("f", Function),
            ("int", Type),
            ("t", Type),
            ("(** Doc. *)", Comment),
        ],
    );
    assert!(clean(&highlighted(Language::OcamlInterface, text)));
    assert!(!clean(&highlighted(Language::Ocaml, text)));
}

#[test]
fn ocaml_fences_take_its_grammar() {
    for name in ["ocaml", "ml", "OCaml"] {
        for (host, text) in [
            (
                Language::Markdown,
                format!("```{name}\nlet a = 1 (* b *)\n```\n"),
            ),
            (
                Language::Org,
                format!("#+begin_src {name}\nlet a = 1 (* b *)\n#+end_src\n"),
            ),
        ] {
            let runs = runs(&highlighted(host, &text));
            assert!(
                runs.contains(&("(* b *)".to_owned(), Comment)),
                "{name}: {runs:?}"
            );
        }
    }
}

/// What an edit puts in: items, comments, strings and brackets that open and close, and halves of
/// them.
const PIECES: [&str; 20] = [
    "",
    "",
    "\n",
    " ",
    "(",
    ")",
    "(*",
    "*)",
    "\"",
    "'",
    "{ab|",
    "|ab}",
    "let b = 1\n",
    "and c d = e\n",
    " in ",
    "module N = struct\n",
    "end\n",
    ";;",
    "[@@f]",
    "\u{e9}",
];

const IMPLEMENTATION: &str = "open Base\n\n(* a (* b *) *)\ntype t = A of int | B\nand u = { v : t }\n\n\
     let rec f x =\n  let g = h x and i = {ab|j|ab} in\n  k g i\n\nand l = 'm'\n[@@n]\n\n\
     module O (P : Q) = struct\n  exception R\n  let s = function A _ -> \"t\" | B -> \"\"\nend\n\n\
     class w = object\n  method y = 1\nend\n\nlet () = f (A 2)\n";

const INTERFACE: &str = "open Base\n\ntype t = A of int | B\nand u\n\n(** Doc. *)\nval f : t -> u\n\n\
     module O : sig\n  include Q with type t := t\n  val s : t\nend\n\nmodule type W = sig end\n";

/// Whether the tree of `document` holds no error.
fn clean(document: &Document) -> bool {
    !document.tree().unwrap().root_node().has_error()
}

/// Edited and painted after each batch, or in slices with edits between, a file has the colours
/// and the outline that reading it anew gives, wherever neither tree holds an error.
#[test]
fn edits_give_what_reading_anew_does() {
    // Compiled once for all cases; each case still reads its texts anew.
    let queries = RefCell::new(Queries::new());
    proptest!(cases(256), |(
        is_interface in any::<bool>(),
        batches in prop::collection::vec(
            prop::collection::vec(
                (0usize..=1000, prop::sample::select(vec![0usize, 0, 0, 1, 9, 60]), 0..PIECES.len()),
                1..3,
            ),
            1..6,
        ),
        slices in prop::collection::vec(prop::sample::select(vec![0u64, 60, 1_000_000, 1_000_000]), 6),
    )| {
        let mut queries = queries.borrow_mut();
        let (language, edited) = if is_interface {
            (Language::OcamlInterface, INTERFACE)
        } else {
            (Language::Ocaml, IMPLEMENTATION)
        };
        let mut text = Rope::from(edited);
        let mut document = highlighted_with(&mut queries, language, edited);
        let last = batches.len() - 1;
        for (at, (drawn, micros)) in batches.into_iter().zip(slices).enumerate() {
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &text);
            let slice = if at == last { LONG } else { Duration::from_micros(micros) };
            let done = document.highlight(&mut queries, &[], slice, wall);
            prop_assert_eq!(document.highlights().len(), text.len());
            if done != Highlighted::Done {
                continue;
            }
            let fresh = highlighted_with(&mut queries, language, &text.to_string());
            if clean(&document) && clean(&fresh) {
                prop_assert_eq!(found(&document), found(&fresh), "{}", text);
            }
        }
    });
}

/// In an interface, a value's type says whether it is a function.
#[test]
fn a_value_that_is_no_function_is_plain_in_an_interface() {
    assert_ocaml(
        Language::OcamlInterface,
        "val margin : float\nval next : int -> int\n",
        &[
            ("val", Keyword),
            ("float", Type),
            ("val", Keyword),
            ("next", Function),
            ("int", Type),
            ("int", Type),
        ],
    );
}
