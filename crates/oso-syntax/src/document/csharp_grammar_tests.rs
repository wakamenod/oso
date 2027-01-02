//! Tests of C#'s grammar as oso builds it (ADR 0390, `patches/README.md`): code longer than what its scanner reads ahead
//! reads as it should.
//!
//! Must not depend on: the worker; these call tree-sitter directly.

use tree_sitter::{Parser, Tree};

fn parser() -> Parser {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_c_sharp::LANGUAGE.into())
        .unwrap();
    parser
}

fn parsed(parser: &mut Parser, text: &str) -> Tree {
    let tree = parser.parse(text, None).unwrap();
    assert_eq!(tree.root_node().end_byte(), text.len());
    tree
}

/// A list of types, a lambda's parameters, a comment and a string longer than the scanner reads ahead.
#[test]
fn code_past_the_look_ahead_reads_without_an_error() {
    let mut parser = parser();
    let names = |before: &str| {
        let names = (0..60).map(|at| format!("{before}parameter{at}"));
        names.collect::<Vec<_>>().join(", ")
    };
    let (typed, bare) = (names("string "), names(""));
    let lines = "// a remark\n".repeat(60);
    for (code, kind) in [
        (format!("var f = ({typed}) => 1;"), "lambda_expression"),
        (format!("g(({bare}) => 1, 2);"), "lambda_expression"),
        (format!("List<({typed})> x = null;"), "tuple_type"),
        (format!("Map<{bare}> x = null;"), "type_argument_list"),
        (format!("var x = a < g({bare});"), "binary_expression"),
        (
            format!("var x = a?\n{lines}.b;"),
            "conditional_access_expression",
        ),
        (
            format!("var x = a ?\n{lines}.5 : 1;"),
            "conditional_expression",
        ),
        (
            format!("\n#if A\nvar x = \"\"\"\n{lines}\n\"\"\";\n#endif\n"),
            "raw_string_literal",
        ),
        (
            format!("\n#if A\nvar x = @\"{lines}\";\n#endif\n"),
            "verbatim_string_literal",
        ),
        (
            format!("\n#if A\n/* {lines} */ var x = 1;\n#endif\n"),
            "comment",
        ),
    ] {
        let text = format!("class C {{ void M() {{ {code} }} }}");
        let tree = parsed(&mut parser, &text).root_node().to_sexp();
        assert!(
            !tree.contains("ERROR") && !tree.contains("MISSING"),
            "{code}"
        );
        assert!(tree.contains(&format!("({kind}")), "{kind}: {tree}");
    }
}
