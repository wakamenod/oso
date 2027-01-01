//! Tests of Swift (ADR 0346): its captures, strings with code in them, comments, its fences, and
//! what oso's copy of tree-sitter-swift changes. Its definitions are in `defuns`' tests, and the
//! crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use tree_sitter::Parser;

use super::Document;
use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::{assert_runs, highlighted, highlighted_with, runs};
use super::lisp_lua_tests::bytes_read;
use crate::language::Language;
use crate::queries::Queries;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
fn assert_all(document: &Document, text: &str, part: &str, highlight: Option<Highlight>) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(
        classes.iter().all(|class| *class == highlight),
        "{part:?} as {highlight:?}: {classes:?}"
    );
}

/// The tree of `text`, which has no error.
#[track_caller]
fn valid(text: &str) -> std::string::String {
    let mut parser = Parser::new();
    parser
        .set_language(&Language::Swift.grammar().unwrap())
        .unwrap();
    let tree = parser.parse(text, None).unwrap();
    let sexp = tree.root_node().to_sexp();
    assert!(!tree.root_node().has_error(), "{text:?}: {sexp}");
    sexp
}

const SWIFT: &str = "#!/usr/bin/env swift\n\
    /// A doc comment.\n\
    import SwiftUI\n\
    @available(iOS 17, *) @MainActor\n\
    public final class Store<T: Codable>: ObservableObject where T: Equatable {\n  \
      @Published private(set) var count: Int = 0\n  \
      static let MAX_SIZE = 0xFF\n  \
      weak var delegate: (any Delegate)?\n  \
      init?(count: Int, _ other: borrowing T) async throws { self.count = count; super.init() }\n  \
      subscript(index i: Int) -> T { get { items[i] } set { } }\n  \
      func load(from url: URL) async throws -> some View {\n    \
        guard let data = try? await fetch(url: url) else { return nil }\n    \
        if #available(macOS 14, *) { data.go() } else if x is Foo { }\n    \
        for item in list where item.first > 1.5 { continue }\n    \
        switch kind { case .red: fallthrough; default: throw Err.bad }\n    \
        do { } catch { }\n    \
        defer { done() }\n    \
        VStack(spacing: 8) { Text(title).font(.body) }\n  \
      }\n\
    }\n\
    enum Color { case green, blue(Int) }\n\
    protocol Shape { associatedtype Item; mutating func area(_ v: inout Int) }\n\
    extension Shape { }\n\
    #if DEBUG\n\
    let r = /ab+c/\n\
    #endif\n\
    #Preview { Limits.MAX }\n";

/// What the grammar and the query make of [`SWIFT`].
const SWIFT_RUNS: [(&str, Highlight); 70] = [
    ("#!/usr/bin/env swift", Comment),
    ("/// A doc comment.", Comment),
    ("import", Keyword),
    ("@available", Macro),
    ("17", Constant),
    ("@MainActor", Macro),
    ("public", Keyword),
    ("final", Keyword),
    ("class", Keyword),
    ("Store", Type),
    ("Codable", Type),
    ("ObservableObject", Type),
    ("where", Keyword),
    ("Equatable", Type),
    ("@Published", Macro),
    ("private(set)", Keyword),
    ("var", Keyword),
    ("count", Property),
    ("Int", Type),
    ("0", Constant),
    ("static", Keyword),
    ("let", Keyword),
    ("MAX_SIZE", Property),
    ("0xFF", Constant),
    ("weak", Keyword),
    ("delegate", Property),
    ("any", Keyword),
    ("Delegate", Type),
    ("init", Keyword),
    ("borrowing", Keyword),
    ("async", Keyword),
    ("throws", Keyword),
    ("self", Keyword),
    ("super", Keyword),
    ("subscript", Keyword),
    ("get", Keyword),
    ("set", Keyword),
    ("func", Keyword),
    ("load", Function),
    ("some", Keyword),
    ("guard", Keyword),
    ("try?", Keyword),
    ("await", Keyword),
    ("fetch", Function),
    ("url", Property),
    ("return", Keyword),
    ("nil", Constant),
    ("#available", Macro),
    ("go", Function),
    ("is", Keyword),
    ("Foo", Type),
    ("first", Property),
    ("1.5", Constant),
    ("switch", Keyword),
    ("fallthrough", Keyword),
    ("default", Keyword),
    ("throw", Keyword),
    ("Err", Type),
    ("catch", Keyword),
    ("defer", Keyword),
    ("VStack", Type),
    ("spacing", Property),
    ("font", Function),
    ("green", Constant),
    ("area", Function),
    ("inout", Keyword),
    ("#if", Macro),
    ("DEBUG", Constant),
    ("/ab+c/", String),
    ("#Preview", Macro),
];

#[test]
fn swift_captures() {
    let document = highlighted(Language::Swift, SWIFT);
    assert_runs(&runs(&document), &SWIFT_RUNS);
    // Parameters, variables, operators and punctuation are plain.
    for part in ["other", "data", "title", "-> "] {
        assert_all(&document, SWIFT, part.trim(), None);
    }
}

#[test]
fn a_keyword_in_backquotes_is_a_name() {
    let text = "let `class` = 1\nlet `defer` = 2\n";
    let document = highlighted(Language::Swift, text);
    assert_all(&document, text, "`class`", None);
    assert_all(&document, text, "`defer`", None);
}

/// In `a + f(1)` the grammar takes the sum as called, and `a[0]` as a call.
#[test]
fn a_call_is_a_function_and_a_subscript_is_none() {
    let text = "let a = x + ff(1)\nlet b = 1 + c.gg(2)\nlet d = !e.hh(3)\nlet i = 1 + Kk(2)\n\
                let l = mm[0] + n.oo[1]\n";
    let document = highlighted(Language::Swift, text);
    for name in ["ff", "gg", "hh"] {
        assert_all(&document, text, name, Some(Function));
    }
    assert_all(&document, text, "Kk", Some(Type));
    assert_all(&document, text, "mm", None);
    assert_all(&document, text, "oo", Some(Property));
}

#[test]
fn the_code_in_a_string_is_code() {
    let text = "let a = \"x \\(name) y \\(m[\"k\"] + f(1)) \\n z\"\n\
                let b = \"\"\"\n  one \\(n)\n  \"two\"\n  \"\"\"\n\
                let c = #\"p \\(q) \\#(g(2)) \"r\"\"#\n";
    let document = highlighted(Language::Swift, text);
    assert_runs(
        &runs(&document),
        &[
            ("\"x ", String),
            (" y ", String),
            ("\"k\"", String),
            ("f", Function),
            ("1", Constant),
            (" \\n z\"", String),
            ("#\"p \\(q) ", String),
            ("g", Function),
            ("2", Constant),
            ("\"r\"\"#", String),
        ],
    );
    assert_all(&document, text, "  \"two\"", Some(String));
    assert_all(&document, text, "name", None);
    assert_all(&document, text, "n)\n", None);
}

#[test]
fn block_comments_nest_and_hold_no_code() {
    let text = "/* a /* \"b\" */ class C */ var x = 1 // var \"y\" 2\n/** doc /* [Z] */ */\nf()\n";
    let document = highlighted(Language::Swift, text);
    assert_runs(
        &runs(&document),
        &[
            ("/* a /* \"b\" */ class C */", Comment),
            ("var", Keyword),
            ("// var \"y\" 2", Comment),
            ("/** doc /* [Z] */ */", Comment),
            ("f", Function),
        ],
    );
}

#[test]
fn swift_fences_take_its_grammar() {
    for tag in ["swift", "Swift"] {
        let text = format!("Text.\n\n```{tag}\nlet a = f(\"\\(b)\") // c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("let", Keyword), ("f", Function), ("// c", Comment)],
        );
    }
    let line = "let a = 1\n";
    let body = line.repeat(MAX_FENCE_BYTES / line.len() + 1);
    let text = format!("```swift\n{body}```\n");
    let document = highlighted(Language::Markdown, &text);
    assert_all(&document, &text, line.trim_end(), None);
}

/// The crafted texts that made tree-sitter-swift 0.7.4's scanner search to the text's end from
/// every place, 16 KiB each, a fence's cap (ADR 0346): oso's copy reads each a bounded number of
/// times.
#[test]
fn crafted_swift_is_read_a_bounded_number_of_times() {
    for atom in [
        "/*",
        "\n/*",
        "a /*\n",
        "\"/*\" ",
        "\" /*\" ",
        "\"\n/*",
        "#\"",
        "\n#\"",
        "\n#\"a",
        "#\"\"\"\n",
        "##",
        "#",
        "#if ",
        "#\"\\#(",
    ] {
        let text = atom.repeat(MAX_FENCE_BYTES / atom.len());
        let read = bytes_read(Language::Swift, &text);
        // A run of `#` is counted again from each of its characters, up to 255 of them.
        let times = if atom.starts_with("##") || atom == "#" {
            400
        } else {
            8
        };
        assert!(
            read <= times * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
}

/// Text that ends in a directive, which 0.7.4 as published read past the end of a string constant.
#[test]
fn text_may_end_in_a_directive() {
    let mut queries = Queries::new();
    for end in ["#if", "#elseif", "#else", "#endif", "#", "#i"] {
        highlighted_with(&mut queries, Language::Swift, &format!("let a = 1\n{end}"));
    }
}

/// An unclosed comment runs to the end of the text, as Swift reads it (oso's copy).
#[test]
fn an_unclosed_block_comment_runs_to_the_end() {
    for open in ["/*", "/**", "/* /* */"] {
        let text = format!("var a = 1\n{open} class B {{\n  let b = \"c\"\n}}\n");
        let document = highlighted(Language::Swift, &text);
        assert_all(&document, &text, "var", Some(Keyword));
        for part in [open, "class B {", "let b = \"c\"", "}"] {
            assert_all(&document, &text, part, Some(Comment));
        }
    }
}

/// A `/*` that starts a string's text opens no comment (oso's copy; 0.7.4 as published took in the
/// code up to the next `*/`).
#[test]
fn a_comments_opener_in_a_string_is_text() {
    let text = "let a = \"/*\"\nlet b = \"*/\"\nlet c = \"\\(d)/*\"\nlet e = \"/* x */\"\n";
    let document = highlighted(Language::Swift, text);
    for part in ["\"/*\"", "\"*/\"", "\"/* x */\""] {
        assert_all(&document, text, part, Some(String));
    }
    for part in ["let b", "let c", "let e"] {
        assert_all(&document, text, &part[..3], Some(Keyword));
    }
    assert!(!valid(text).contains("comment"));
}

/// A raw string ends at its own closer (oso's copy): not at a character whose low byte is a
/// quote's, and with 128 `#` or more too.
#[test]
fn a_raw_string_ends_at_its_closer() {
    valid("let a = #\"\u{122}#\"#\nlet b = 1\n");
    let hashes = "#".repeat(200);
    valid(&format!(
        "let a = {hashes}\"x \"# \\#(y) z\"{hashes}\nlet b = 1\n"
    ));
}

/// oso's changes to the scanner leave valid code's tree as it was.
#[test]
fn valid_swift_parses_as_before() {
    let text = "/* a /* b */ c */\n\
                func /* d */ f() -> Int { 1 }\n\
                let s = \"x \\(a) /* y */\" + #\"p \\#(q)\"# + \"\"\"\n  r\n  \"\"\"\n\
                #if DEBUG\nlet t = a ? b : c\n#endif\n";
    assert_eq!(valid(text), VALID_SWIFT_TREE);
}

/// The tree tree-sitter-swift 0.7.4 as published gives the text above.
const VALID_SWIFT_TREE: &str = concat!(
    "(source_file (multiline_comment) (function_declaration (multiline_comment) name: ",
    "(simple_identifier) name: (user_type (type_identifier)) body: (function_body ",
    "(statements (integer_literal)))) (property_declaration (value_binding_pattern) name: ",
    "(pattern bound_identifier: (simple_identifier)) value: (additive_expression lhs: ",
    "(additive_expression lhs: (line_string_literal text: (line_str_text) interpolation: ",
    "(interpolated_expression value: (simple_identifier)) (multiline_comment)) rhs: ",
    "(raw_string_literal text: (raw_str_part) interpolation: (raw_str_interpolation ",
    "(raw_str_interpolation_start) interpolation: (interpolated_expression value: ",
    "(simple_identifier))) text: (raw_str_end_part))) rhs: (multi_line_string_literal ",
    "text: (multi_line_str_text)))) (directive (simple_identifier)) (property_declaration ",
    "(value_binding_pattern) name: (pattern bound_identifier: (simple_identifier)) value: ",
    "(ternary_expression condition: (simple_identifier) if_true: (simple_identifier) ",
    "if_false: (simple_identifier))) (directive))",
);
