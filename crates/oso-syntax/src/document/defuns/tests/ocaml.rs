//! Tests of the items found in OCaml (ADR 0378).
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::{Duration, Instant};

use oso_core::syntax::Defun;
use oso_core::syntax::DefunKind::{Constant, Function, Interface, Method, Module, Type};

use super::{highlighted, named, of};
use crate::document::Document;
use crate::document::defuns::ocaml::find;
use crate::language::Language;

/// Each item's text, by start.
fn texts(document: &Document) -> Vec<String> {
    let text = document.text.to_string();
    (document.defuns().iter())
        .map(|defun| text[defun.range.clone()].to_owned())
        .collect()
}

/// Not an `open` or an `include`, what a `let … in` defines, nor an object's `val`; in a structure in an expression, its items.
#[test]
fn ocaml_items_in_their_modules() {
    let text = "open Base\nlet f x = let a = 1 in a\nlet ( + ) = fun a b -> a\nlet () = f 1\nlet x, y = z\n\
                type 'a t = A and u = B\ntype t += C\nexception E of int\nexternal g : int -> int = \"g\"\n\
                module M (N : S) : T = struct\n  let h = 1\n  module type U = sig\n    val i : int -> int\n    \
                val j : int\n  end\nend\n\
                class c = object\n  val k = 1\n  method l = let open M in 1\nend\n\
                class type d = object method m : int end\nlet n = let module O = struct let p = 1 end in 1\n\
                include Q\n";
    assert_eq!(
        named(&highlighted(Language::Ocaml, text)),
        of(&[
            (Function, "f"),
            (Function, "( + )"),
            (Constant, "()"),
            (Constant, "x, y"),
            (Type, "t"),
            (Type, "u"),
            (Type, "t"),
            (Type, "E"),
            (Function, "g"),
            (Module, "M"),
            (Constant, "h"),
            (Interface, "U"),
            (Function, "i"),
            (Constant, "j"),
            (Type, "c"),
            (Method, "l"),
            (Interface, "d"),
            (Method, "m"),
            (Constant, "n"),
            (Constant, "p"),
        ])
    );
}

/// From its own word to its attributes.
#[test]
fn each_and_is_an_item_of_its_own() {
    let text =
        "let rec a = 1 [@@x]\n(* b *)\nand[@y] c d = 2\n\nmodule rec E : F = G\nand H : I = J\n";
    assert_eq!(
        texts(&highlighted(Language::Ocaml, text)),
        [
            "let rec a = 1 [@@x]",
            "and[@y] c d = 2",
            "module rec E : F = G",
            "and H : I = J",
        ]
    );
}

/// Whatever the piece, it gives the items and the tests that meet it, and all of each.
#[test]
fn a_piece_gives_each_item_it_meets_whole() {
    let items = "let a = let b = 1 and c = 2 in b\nand (* d *) e = 3 [@@f]\n;;\nmodule G = struct\n  \
                 type h = I and j = K\n  let l = 4\nend and M = N\nclass o = object method p = 5 end\n";
    let tests = "let t = [ \"a\", [ test_case \"b\" `Quick f ] ] and u = \"c\" >::: [ \"d\" >:: g ]\n\
                 let%test \"e\" = true\n";
    for (text, count) in [(items, 9), (tests, 8)] {
        let document = highlighted(Language::Ocaml, text);
        let (tree, rope) = (document.tree().unwrap(), &document.text);
        let until = Instant::now() + Duration::from_secs(60);
        let all = find(tree, rope, &(0..text.len()), until).unwrap();
        assert_eq!(all.len(), count, "{all:?}");
        for start in 0..text.len() {
            for end in start + 1..=text.len() {
                let meets = |defun: &&Defun| defun.range.start < end && start < defun.range.end;
                let expected: Vec<Defun> = all.iter().filter(meets).cloned().collect();
                assert_eq!(
                    find(tree, rope, &(start..end), until),
                    Some(expected),
                    "{start}..{end}"
                );
            }
        }
    }
}
