//! Tests of a query that anchors a last child, `.` before the closing bracket, in oso's copy of
//! tree-sitter: none of oso's queries has one, and the copy looks for later named siblings only for
//! such a query (`patches/README.md`).
//!
//! Must not depend on: the worker; these call tree-sitter directly.

use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator, Tree};

use crate::language::Language;

fn parsed(text: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&Language::Rust.grammar().unwrap())
        .unwrap();
    parser.parse(text, None).unwrap()
}

/// The texts `query` captures in `tree`, with `cursor`.
fn captured<'text>(
    cursor: &mut QueryCursor,
    tree: &Tree,
    text: &'text str,
    query: &str,
) -> Vec<&'text str> {
    let query = Query::new(&Language::Rust.grammar().unwrap(), query).unwrap();
    let mut captures = cursor.captures(&query, tree.root_node(), text.as_bytes());
    let mut found = Vec::new();
    while let Some((matched, index)) = captures.next() {
        found.push(&text[matched.captures()[*index].node.byte_range()]);
    }
    found
}

/// Brackets and commas after a node do not count, and named nodes do.
#[test]
fn a_last_child_is_the_last_named_one() {
    for (text, query, expected) in [
        ("fn f() { g(a, b, c); }", "(arguments (_) @a .)", vec!["c"]),
        ("fn f() { g(a, b, c,); }", "(arguments (_) @a .)", vec!["c"]),
        (
            "fn f() { g(a); h(b, 1); }",
            "(arguments (identifier) @a .)",
            vec!["a"],
        ),
        (
            "fn f() { g(a, 1); h(b, c); }",
            "(arguments [(identifier) (integer_literal)] @a .)",
            vec!["1", "c"],
        ),
        (
            "fn f() { g(a, 1); h(b); k(c, d); }",
            "(arguments . (identifier) @a . (integer_literal)? .)",
            vec!["a", "b"],
        ),
        ("fn f() { a; b; c }", "(block (_) @a .)", vec!["c"]),
        (
            "struct A(u8, u16);",
            "(ordered_field_declaration_list (_) @a .)",
            vec!["u16"],
        ),
    ] {
        let found = captured(&mut QueryCursor::new(), &parsed(text), text, query);
        assert_eq!(found, expected, "{query} in {text}");
    }
}

/// One cursor that runs queries of both kinds, in turn, looks for what each needs.
#[test]
fn a_cursor_follows_each_query_it_runs() {
    let text = "fn f() { g(a, b, c); }";
    let tree = parsed(text);
    let mut cursor = QueryCursor::new();
    for _ in 0..2 {
        let every = captured(&mut cursor, &tree, text, "(arguments (_) @a)");
        assert_eq!(every, ["a", "b", "c"]);
        let last = captured(&mut cursor, &tree, text, "(arguments (_) @a .)");
        assert_eq!(last, ["c"]);
    }
}

/// Many later siblings, none of them named: the case the copy's change is for, asked the old way.
#[test]
fn a_last_child_before_many_brackets() {
    let text = format!("macro_rules! m {{ () => {{ a {} }} }}", ", ".repeat(500));
    let tree = parsed(&text);
    let last = "(token_tree (identifier) @a .)";
    assert_eq!(captured(&mut QueryCursor::new(), &tree, &text, last), ["a"]);
    let more = text.replacen("a ,", "a , b ", 1);
    let found = captured(&mut QueryCursor::new(), &parsed(&more), &more, last);
    assert_eq!(found, ["b"]);
}
