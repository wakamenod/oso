//! Tests of what the files of ocamllex and menhir are made of (ADR 0378, step 7).
//!
//! Must not depend on: a grammar or the buffer; it is text in and ranges out.

use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::test_time::costs_its_length;

const LEXER: &str = r#"(* A lexer's { comment } "with *) in it" *)
{
open Parser
let brace = '}' and s = "}" and q = {|}|} and r = {ab||a}|ab} (* } *)
}
let digit = ['0'-'9' '"' '\'' '\n']
let word = digit+ as d

rule token = parse
  | digit+ as i { INT (int_of_string i) }
  | '{' { { x = 1 } }
  | "rule" { comment lexbuf } (* the last *)

and comment depth = shortest
    eof { () }

{
  let main () = ()
}
"#;

const PARSER: &str = r#"/* yacc's { */ // menhir's {
%{ open Ast (* %} *)
%}
%token <int -> string> INT "{"
%token EOF
%start <Ast.t> main
%%
main: e = expr EOF { e }

%inline %public pair(a, b):
  x = a; ":" y = b { ($1, $startpos(x)) }
let rest :=
  | ~ = expr; <>
expr:
  | INT { $1 }
  | expr "::" expr { "$2" ^ mk $sloc $3 }
%%
let after = '%'
"#;

fn texts<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
    ranges.iter().map(|range| &text[range.clone()]).collect()
}

fn of<'a>(text: &'a str, read: &Read, token: Token) -> Vec<&'a str> {
    (read.words.iter())
        .filter(|(_, of)| *of == token)
        .map(|(range, _)| &text[range.clone()])
        .collect()
}

fn items<'a>(text: &'a str, read: &Read) -> Vec<(&'a str, &'a str, &'a str, bool)> {
    let line = |text: &'a str| (text.lines().next().unwrap(), text.lines().last().unwrap());
    (read.items.iter())
        .map(|item| {
            let (first, last) = line(&text[item.range.clone()]);
            (&text[item.name.clone()], first, last, item.is_pattern)
        })
        .collect()
}

#[test]
fn a_lexers_ocaml_ends_at_its_own_brace() {
    let found = read(LEXER, File::Lexer);
    let code = texts(LEXER, &found.code);
    assert_eq!(code.len(), 6);
    assert!(code[0].starts_with("\nopen Parser") && code[0].ends_with("(* } *)\n"));
    let rest = [
        " INT (int_of_string i) ",
        " { x = 1 } ",
        " comment lexbuf ",
        " () ",
        "\n  let main () = ()\n",
    ];
    assert_eq!(code[1..], rest);
    let keywords = [
        "let", "let", "as", "rule", "parse", "as", "and", "shortest", "eof",
    ];
    assert_eq!(of(LEXER, &found, Token::Keyword), keywords);
    let strings = ["'0'", "'9'", "'\"'", r"'\''", r"'\n'", "'{'", "\"rule\""];
    assert_eq!(of(LEXER, &found, Token::String), strings);
    assert_eq!(
        items(LEXER, &found),
        [
            (
                "digit",
                "let digit = ['0'-'9' '\"' '\\'' '\\n']",
                "let digit = ['0'-'9' '\"' '\\'' '\\n']",
                true
            ),
            (
                "word",
                "let word = digit+ as d",
                "let word = digit+ as d",
                true
            ),
            (
                "token",
                "rule token = parse",
                "  | \"rule\" { comment lexbuf }",
                false
            ),
            (
                "comment",
                "and comment depth = shortest",
                "    eof { () }",
                false
            ),
        ]
    );
}

#[test]
fn a_parsers_ocaml_is_in_its_sections_and_actions() {
    let found = read(PARSER, File::Parser);
    let code = texts(PARSER, &found.code);
    assert_eq!(code[0], " open Ast (* %} *)\n");
    let rest = [
        " e ",
        " ($1, $startpos(x)) ",
        " $1 ",
        " \"$2\" ^ mk $sloc $3 ",
        "\nlet after = '%'\n",
    ];
    assert_eq!(code[1..], rest);
    let variables = ["$1", "$startpos", "$1", "$sloc", "$3"];
    assert_eq!(of(PARSER, &found, Token::Variable), variables);
    assert_eq!(of(PARSER, &found, Token::Type), ["int -> string", "Ast.t"]);
    let keywords = [
        "%token", "%token", "%start", "%%", "%inline", "%public", "let", "%%",
    ];
    assert_eq!(of(PARSER, &found, Token::Keyword), keywords);
    let names: Vec<_> = (items(PARSER, &found).into_iter())
        .map(|(name, first, last, _)| (name, first, last))
        .collect();
    assert_eq!(
        names,
        [
            (
                "main",
                "main: e = expr EOF { e }",
                "main: e = expr EOF { e }"
            ),
            (
                "pair",
                "%inline %public pair(a, b):",
                "  x = a; \":\" y = b { ($1, $startpos(x)) }"
            ),
            ("rest", "let rest :=", "  | ~ = expr; <>"),
            (
                "expr",
                "expr:",
                "  | expr \"::\" expr { \"$2\" ^ mk $sloc $3 }"
            ),
        ]
    );
}

#[test]
fn what_nothing_closes_holds_the_rest() {
    for (text, code) in [
        ("rule a = parse 'x' { b { c }\nrule d", " b { c }\nrule d"),
        ("{ \"} ", " \"} "),
        ("{ (* } ", " (* } "),
        ("{ {ab| |a} } ", " {ab| |a} } "),
    ] {
        let found = read(text, File::Lexer);
        assert_eq!(texts(text, &found.code), [code], "{text}");
    }
    let found = read("%{ a } %} b", File::Parser);
    assert_eq!(texts("%{ a } %} b", &found.code), [" a } "]);
}

/// The OCaml behind the piece ended the item before it, and the name behind both then began one that starts within that.
#[test]
fn a_piece_of_ocaml_ends_the_wait_for_a_name() {
    let names = |text, file| -> Vec<_> {
        let found = read(text, file);
        (found.items.iter())
            .map(|item| (&text[item.name.clone()], &text[item.range.clone()]))
            .collect()
    };
    let text = "let x%}rule %{\"\"%}{%}a:";
    assert_eq!(
        names(text, File::Lexer),
        [("x", "let x%}rule %{\"\"%}")],
        "{text}"
    );
    for text in [
        "%%\na: B\n%inline { c } d",
        "%%\na: B\n%public %{ c %} d",
        "%%\na: B\nlet { c } d",
    ] {
        let whole = &text["%%\n".len()..];
        assert_eq!(names(text, File::Parser), [("a", whole)], "{text}");
    }
}

/// Each crafted text is one long line, or lines, of what may be looked at more than once.
#[test]
fn a_crafted_text_costs_its_length() {
    let long = "a".repeat(LONGEST_ID);
    let quoted = format!("{{{long}|");
    for part in [
        "{",
        "}",
        "{ ",
        "(*",
        "(* \"",
        "\"",
        "'",
        "'\\",
        "{|",
        &quoted,
        "|a",
        "%",
        "%%",
        "%{",
        "%}",
        "$",
        "$a",
        "<",
        "< -> ",
        "/*",
        "//",
        "a",
        "a:",
        "a (",
        "\na(b",
        "\na(b)\n:",
        "let ",
        "let a",
        "rule ",
        "and a",
        "\n%inline ",
        "\u{e9}",
        "{(*",
        "{ {a|",
    ] {
        for (start, file) in [
            ("", File::Lexer),
            ("{ ", File::Lexer),
            ("rule ", File::Lexer),
            ("", File::Parser),
            ("%%\n", File::Parser),
            ("%%\na: { ", File::Parser),
        ] {
            let text = |by: usize| start.to_owned() + &part.repeat((256 << 10) / part.len() / by);
            costs_its_length(Duration::from_millis(500), (part, start), text, |text| {
                read(text, file).code.len()
            });
        }
    }
}

const PIECES: [&str; 30] = [
    "{", "}", "(*", "*)", "\"", "'", "\\", "'a'", "'{'", "{|", "|}", "{b|", "|b}", "%{", "%}",
    "%%", "%token ", "$1", "$", "<", ">", "/*", "*/", "//", "\n", " ", "rule ", "let x", "a:",
    "\u{e9}",
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever the text: each kind of range is in order, apart, on whole characters, and in the text; and no word of the
    /// file's own language is in its OCaml.
    #[test]
    fn ranges_are_in_order_and_apart(drawn in prop::collection::vec(0..PIECES.len(), 0..60), lexer in any::<bool>()) {
        let text: String = drawn.into_iter().map(|at| PIECES[at]).collect();
        let found = read(&text, if lexer { File::Lexer } else { File::Parser });
        let words: Vec<_> = found.words.iter().map(|(range, _)| range.clone()).collect();
        for all in [&found.code, &words] {
            for pair in all.windows(2) {
                prop_assert!(pair[0].end <= pair[1].start, "{pair:?} in {text:?}");
            }
        }
        for (word, token) in &found.words {
            let meets = found.code.iter().any(|code| code.start < word.end && word.start < code.end);
            prop_assert!(meets == (*token == Token::Variable), "{word:?} in {text:?}");
        }
        for range in found.code.iter().chain(&words).chain(found.items.iter().map(|item| &item.range)) {
            prop_assert!(range.start < range.end && text.get(range.clone()).is_some(), "{range:?} in {text:?}");
        }
        for pair in found.items.windows(2) {
            prop_assert!(pair[0].range.end <= pair[1].range.start, "{pair:?} in {text:?}");
        }
        for item in &found.items {
            prop_assert!(item.range.start <= item.name.start && item.name.end <= item.range.end);
        }
    }
}
