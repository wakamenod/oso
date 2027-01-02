//! Tests that text another grammar parses inside a host's has the same tree and the same colours wherever it stands in
//! the file.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;
use tree_sitter::{Parser, Point, Range};

use super::super::highlight_tests::{highlighted_with, runs};
use super::super::tests::{LONG, nodes};
use super::super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Code with an error whose repair was another further down the file, in each kind of host.
const BROKEN: [(Language, &str); 5] = [
    (Language::Ocamllex, "{\n%token let brace = \"}\"\n}\n"),
    (
        Language::Menhir,
        "%%\na: B {\n%token let brace = \"}\"\n}\n",
    ),
    (
        Language::Markdown,
        "```ocaml\n%token let brace = \"}\"\n```\n",
    ),
    (
        Language::Org,
        "#+begin_src ocaml\n%token let brace = \"}\"\n#+end_src\n",
    ),
    (Language::Html, "<script>\n% 1 if (\n</script>\n"),
];

/// An edit above moves such code, and paints it no more: so its colours must be those it has at the new place.
#[test]
fn broken_code_has_the_same_colours_wherever_it_stands() {
    let mut queries = Queries::new();
    for (language, text) in BROKEN {
        // Lines between the edit and the code, which the edit would else have painted again.
        let text = &format!("\n\n{text}");
        let at_start = highlighted_with(&mut queries, language, text);
        for lines in [1, 40, 400] {
            let above = "\n".repeat(lines);
            let moved = Rope::from(format!("{above}{text}").as_str());
            let fresh = highlighted_with(&mut queries, language, &moved.to_string());
            assert_eq!(runs(&fresh), runs(&at_start), "{language:?}, {lines} lines");

            let mut edited = highlighted_with(&mut queries, language, text);
            let splice = Splice {
                start: 0,
                old_len: 0,
                new_len: above.len(),
            };
            edited.edit(&[splice], &moved);
            let done = edited.highlight(&mut queries, &[], LONG, wall);
            assert_eq!(done, Highlighted::Done);
            let all = 0..moved.len();
            assert!(
                (edited.highlights().runs(all.clone())).eq(fresh.highlights().runs(all)),
                "{language:?}, {lines} lines"
            );
        }
    }
}

/// Code of each grammar that a host may hold, with no error.
const CLEAN: [(Language, &str); 29] = [
    (Language::Rust, "fn f(a: u32) -> u32 {\n    a + 1\n}\n"),
    (
        Language::MarkdownInline,
        "Some *text*, **strong** and\n`code`.\n",
    ),
    (Language::Toml, "[a]\nb = 1\n"),
    (Language::Go, "package a\n\nfunc f() int {\n\treturn 1\n}\n"),
    (Language::JavaScript, "let a = `b${c}`;\nf(() => a);\n"),
    (Language::TypeScript, "let a: number = 1;\n"),
    (Language::Tsx, "let a = <b>{c}</b>;\n"),
    (Language::Html, "<p class=\"a\">b</p>\n<br>\n"),
    (Language::Css, "a {\n  color: red;\n}\n"),
    (Language::Json, "{\n  \"a\": [1, true]\n}\n"),
    (Language::Yaml, "a: 1\nb:\n  - c\n  - d: e\n"),
    (Language::C, "#define A 1\nint f(void) {\n  return A;\n}\n"),
    (Language::Cpp, "class A {\n  int b = 1;\n};\n"),
    (Language::Ruby, "def f(a)\n  \"#{a}\"\nend\n"),
    (Language::Bash, "if true; then\n  echo \"$a\"\nfi\n"),
    (Language::Elisp, "(defun f (a)\n  (+ a 1))\n"),
    (Language::Lua, "local function f(a)\n  return a\nend\n"),
    (Language::Dart, "int f(int a) {\n  return a;\n}\n"),
    (Language::Swift, "func f(a: Int) -> Int {\n  return a\n}\n"),
    (
        Language::Python,
        "def f(a):\n    if a:\n        return 1\n    return 2\n",
    ),
    (Language::Dockerfile, "FROM a AS b\nRUN c\n"),
    (Language::Make, "a: b\n\techo c\n"),
    (Language::Just, "a b:\n  echo c\n"),
    (
        Language::Java,
        "class A {\n  int f() {\n    return 1;\n  }\n}\n",
    ),
    (
        Language::CSharp,
        "class A {\n  int F() {\n    return 1;\n  }\n}\n",
    ),
    (Language::Kotlin, "fun f(a: Int): Int {\n  return a\n}\n"),
    (Language::PhpOnly, "$a = f(1);\necho \"b $a\";\n"),
    (
        Language::Haskell,
        "f x = case x of\n  A -> 1\n  B -> y\n    where y = 2\n",
    ),
    (Language::Ocaml, "let f x =\n  let y = x in\n  y + 1\n"),
];

/// The repair of an error alone is weighed by the place, so code with none has the tree that reading it where it
/// stands gives, each node there, also with a quote's marks before its lines.
#[test]
fn code_with_no_error_has_the_tree_it_has_where_it_stands() {
    for (language, code) in CLEAN {
        for mark in ["", "> "] {
            let mut text = "One line above.\n".repeat(300);
            let mut ranges = Vec::new();
            for (row, line) in code.split_inclusive('\n').enumerate() {
                text.push_str(mark);
                let start_byte = text.len();
                text.push_str(line);
                ranges.push(Range {
                    start_byte,
                    end_byte: text.len(),
                    start_point: Point::new(300 + row, mark.len()),
                    end_point: Point::new(301 + row, 0),
                });
            }
            let mut document = Document::with_long_lines(language, Rope::from(text.as_str()));
            let deadline = Instant::now() + LONG;
            let tree = document.parse_nested(language, &ranges, deadline).unwrap();

            let mut parser = Parser::new();
            parser.set_language(&language.grammar().unwrap()).unwrap();
            parser.set_included_ranges(&ranges).unwrap();
            text.push_str(language.tail());
            let there = parser.parse(&text, None).unwrap();
            assert!(!there.root_node().has_error(), "{language:?} {mark:?}");
            assert_eq!(nodes(&tree), nodes(&there), "{language:?} {mark:?}");
        }
    }
}
