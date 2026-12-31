//! Tests of the colours and the outline of ocamllex's and menhir's files (ADR 0378, step 7).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, String as Str, Type,
};
use oso_core::syntax::{DefunKind, Splice};
use proptest::prelude::*;

use super::super::highlight_tests::{
    assert_plain, assert_runs, highlighted, highlighted_with, runs,
};
use super::super::tests::{LONG, apply, cases};
use super::super::vue_tests::{found, splices};
use super::super::{Document, Highlighted, wall};
use super::{MOST_BYTES, MOST_RANGES};
use crate::language::Language;
use crate::queries::Queries;

const LEXER: &str = r#"(* A { comment *)
{
let brace = "}"
}
let digit = ['0'-'9']
rule token = parse
  | digit+ as i { INT (f i) }
  | eof { if true then EOF else skip lexbuf }
and skip = parse _ { () }
"#;

const PARSER: &str = r#"%{ let mk x = x %}
%token <int> INT /* one */
%start main
%%
main: e = expr EOF { mk e }
%inline expr:
  | INT { let a = $1 in
      mk a $startpos }
  | "(" expr ")" { "$2" }
%%
let after = 1
"#;

fn names(document: &Document) -> Vec<(String, DefunKind)> {
    let text = document.text.to_string();
    (document.defuns().iter())
        .map(|one| (text[one.name.clone()].to_owned(), one.kind))
        .collect()
}

#[test]
fn a_lexer_has_its_own_colours_and_ocamls() {
    let document = highlighted(Language::Ocamllex, LEXER);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("(* A { comment *)", Comment),
            ("\"}\"", Str),
            ("'0'", Str),
            ("digit", Function),
            ("rule", Keyword),
            ("token", Function),
            ("parse", Keyword),
            ("INT", Type),
            ("eof", Keyword),
            ("if", Keyword),
            ("true", Constant),
            ("and", Keyword),
            ("skip", Function),
        ],
    );
    assert_plain(&found, "lexbuf");
    let expected = [
        ("digit".to_owned(), DefunKind::Constant),
        ("token".to_owned(), DefunKind::Function),
        ("skip".to_owned(), DefunKind::Function),
    ];
    assert_eq!(names(&document), expected);
}

/// `$1` is one word, and what stands around it has the colours it has around a name.
#[test]
fn a_parser_has_its_own_colours_and_ocamls() {
    let document = highlighted(Language::Menhir, PARSER);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("%token", Keyword),
            ("int", Type),
            ("/* one */", Comment),
            ("%%", Keyword),
            ("main", Function),
            ("%inline", Keyword),
            ("$1", Macro),
            ("in", Keyword),
            ("$startpos", Macro),
            ("\"(\"", Str),
            ("\"$2\"", Str),
            ("1", Constant),
        ],
    );
    let expected = ["main", "expr"].map(|name| (name.to_owned(), DefunKind::Function));
    assert_eq!(names(&document), expected);
}

/// Each piece is a text of its own: one that is not closed yet spoils no other.
#[test]
fn a_piece_that_is_an_error_leaves_the_others() {
    let text = "%%\na: B { let x = ( } | C { if true then () }\n";
    let found = runs(&highlighted(Language::Menhir, text));
    let expected = [
        ("let", Keyword),
        ("if", Keyword),
        ("true", Constant),
        ("then", Keyword),
    ];
    assert_runs(&found, &expected);
}

/// What would cost too much stays plain, and all around it keeps its colours.
#[test]
fn a_piece_too_long_stays_plain() {
    let long = format!("{{ {} }}", "f true;\n".repeat(MOST_BYTES / 8));
    let many = format!("{{ true {} }}", "$1 ".repeat(MOST_RANGES + 1));
    for piece in [long, many] {
        let text = format!("%%\na: B {piece} | C {{ if x then y }}\n");
        let found = runs(&highlighted(Language::Menhir, &text));
        assert_plain(&found, "true");
        assert_runs(&found, &[("a", Function), ("if", Keyword)]);
    }
}

const PIECES: [&str; 34] = [
    "",
    "",
    "{",
    "}",
    "{ ",
    " }",
    "(*",
    "*)",
    "\"",
    "'",
    "\\",
    "%{",
    "%}",
    "%%\n",
    "$1",
    "$",
    "\n",
    " ",
    "/*",
    "*/",
    "//",
    "<",
    ">",
    "{|",
    "|}",
    "let a = 1 in ",
    "true",
    "if ",
    "rule b = parse\n",
    "and c = parse",
    "\nd: E { f $1 }\n",
    "%token ",
    "é",
    ":",
];

proptest! {
    #![proptest_config(cases(128))]

    /// After any edits, one after another or many at once, the highlights and the outline are what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        lexer in any::<bool>(),
        batches in prop::collection::vec(
            (prop::collection::vec((0..1000usize, 0..30usize, 0..PIECES.len()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let (language, text) = if lexer {
            (Language::Ocamllex, LEXER)
        } else {
            (Language::Menhir, PARSER)
        };
        let mut queries = Queries::new();
        let mut document = highlighted_with(&mut queries, language, &text.repeat(3));
        for (drawn, settled) in batches {
            let text = document.text.clone();
            let batch = splices(&text.to_string(), &PIECES, drawn);
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            if settled {
                prop_assert_eq!(document.highlight(&mut queries, &[], LONG, wall), Highlighted::Done);
            }
        }
        prop_assert_eq!(document.highlight(&mut queries, &[], LONG, wall), Highlighted::Done);
        let text = document.text.to_string();
        let fresh = highlighted_with(&mut queries, language, &text);
        prop_assert_eq!(found(&document), found(&fresh), "{:?}", text);
    }
}
