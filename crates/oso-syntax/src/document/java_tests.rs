//! Tests of Java (ADR 0356): its captures, words that are keywords in some places only, text
//! blocks, comments, its fences, crafted text, and the code the grammar does not know. Its
//! definitions are in `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use tree_sitter::Parser;

use super::Document;
use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use crate::language::Language;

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

fn has_error(text: &str) -> bool {
    let mut parser = Parser::new();
    parser
        .set_language(&Language::Java.grammar().unwrap())
        .unwrap();
    parser.parse(text, None).unwrap().root_node().has_error()
}

const JAVA: &str = "/** A doc comment. */\n\
    package my.app;\n\
    import static java.util.Map.Entry;\n\
    @Deprecated(since = \"1\")\n\
    public sealed class Shape<T extends Number> extends Base<T> implements a.Drawn permits Circle {\n  \
      static final int MAX_SIZE = 0x1F;\n  \
      private double width = 1.5e3;\n  \
      Shape(double width) { super(); this.width = width; }\n  \
      @Override\n  \
      public String toString() throws IOException { return String.format(\"%s\\n\", width); }\n\
    }\n\
    record Point(int x, int y) { Point { check(x); } }\n\
    enum Color { RED, Green }\n\
    @interface Marked { String value() default \"\"; }\n\
    non-sealed interface Drawn {}\n";

#[test]
fn java_captures() {
    let document = highlighted(Language::Java, JAVA);
    assert_runs(
        &runs(&document),
        &[
            ("/** A doc comment. */", Comment),
            ("package", Keyword),
            ("import", Keyword),
            ("static", Keyword),
            ("Map", Type),
            ("Entry", Type),
            ("@Deprecated", Macro),
            ("since", Property),
            ("\"1\"", String),
            ("public", Keyword),
            ("sealed", Keyword),
            ("class", Keyword),
            ("Shape", Type),
            ("T", Type),
            ("extends", Keyword),
            ("Number", Type),
            ("extends", Keyword),
            ("Base", Type),
            ("T", Type),
            ("implements", Keyword),
            ("Drawn", Type),
            ("permits", Keyword),
            ("Circle", Type),
            ("static", Keyword),
            ("final", Keyword),
            ("int", Type),
            ("MAX_SIZE", Constant),
            ("0x1F", Constant),
            ("private", Keyword),
            ("double", Type),
            ("width", Property),
            ("1.5e3", Constant),
            ("Shape", Type),
            ("double", Type),
            ("super", Keyword),
            ("this", Keyword),
            ("width", Property),
            ("@Override", Macro),
            ("public", Keyword),
            ("String", Type),
            ("toString", Function),
            ("throws", Keyword),
            ("IOException", Type),
            ("return", Keyword),
            ("String", Type),
            ("format", Function),
            ("\"%s\\n\"", String),
            ("record", Keyword),
            ("Point", Type),
            ("int", Type),
            ("x", Property),
            ("int", Type),
            ("y", Property),
            ("Point", Type),
            ("check", Function),
            ("enum", Keyword),
            ("Color", Type),
            ("RED", Constant),
            ("Green", Constant),
            ("@interface", Keyword),
            ("Marked", Type),
            ("String", Type),
            ("value", Function),
            ("default", Keyword),
            ("\"\"", String),
            ("non-sealed", Keyword),
            ("interface", Keyword),
            ("Drawn", Type),
        ],
    );
}

#[test]
fn java_statements() {
    let text = "void main() {\n  \
                  outer: for (var a : list) { if (a == null) continue outer; }\n  \
                  int r = switch (o) {\n    \
                    case Point(int x, var y) when x > 0 -> x;\n    \
                    case String s -> s.length();\n    \
                    default -> { yield 'c'; }\n  };\n  \
                  names.stream().map(String::trim).toArray(String[]::new);\n  \
                  try (var in = open()) {} catch (A | b.C e) { throw new D<>(Limits.MAX, box.size); }\n\
                }\n";
    assert!(!has_error(text));
    let document = highlighted(Language::Java, text);
    assert_runs(
        &runs(&document),
        &[
            ("void", Type),
            ("main", Function),
            ("outer", Property),
            ("for", Keyword),
            ("var", Keyword),
            ("if", Keyword),
            ("null", Constant),
            ("continue", Keyword),
            ("outer", Property),
            ("int", Type),
            ("switch", Keyword),
            ("case", Keyword),
            ("Point", Type),
            ("int", Type),
            ("var", Keyword),
            ("when", Keyword),
            ("0", Constant),
            ("case", Keyword),
            ("String", Type),
            ("length", Function),
            ("default", Keyword),
            ("yield", Keyword),
            ("'c'", String),
            ("stream", Function),
            ("map", Function),
            ("String", Type),
            ("trim", Function),
            ("toArray", Function),
            ("String", Type),
            ("new", Keyword),
            ("try", Keyword),
            ("var", Keyword),
            ("open", Function),
            ("catch", Keyword),
            ("A", Type),
            ("C", Type),
            ("throw", Keyword),
            ("new", Keyword),
            ("D", Type),
            ("Limits", Type),
            ("MAX", Constant),
            ("size", Property),
        ],
    );
}

#[test]
fn a_module_s_words_are_keywords_there() {
    let text = "@Deprecated\nopen module my.app {\n  requires transitive java.sql;\n  \
                exports my.api to a.b, c;\n  opens d;\n  uses e.F;\n  provides e.F with g.H;\n}\n";
    assert!(!has_error(text));
    let found = runs(&highlighted(Language::Java, text));
    let keywords: Vec<&str> = found
        .iter()
        .filter(|(_, highlight)| *highlight == Keyword)
        .map(|(run, _)| run.as_str())
        .collect();
    assert_eq!(
        keywords,
        [
            "open",
            "module",
            "requires",
            "transitive",
            "exports",
            "to",
            "opens",
            "uses",
            "provides",
            "with"
        ]
    );
}

/// The grammar reads these as names where no declaration has them.
#[test]
fn a_name_that_is_a_keyword_elsewhere_is_no_keyword() {
    for word in [
        "exports",
        "module",
        "open",
        "opens",
        "permits",
        "provides",
        "record",
        "requires",
        "sealed",
        "to",
        "transitive",
        "uses",
        "when",
        "with",
    ] {
        let text =
            format!("class A {{\n  void f(int {word}) {{ g({word}, a.{word}, {word}()); }}\n}}\n");
        let runs = runs(&highlighted(Language::Java, &text));
        assert!(
            runs.iter()
                .filter(|(run, _)| run == word)
                .all(|(_, highlight)| matches!(highlight, Property | Function)),
            "{word}: {runs:?}"
        );
        assert!(
            runs.contains(&(word.to_owned(), Property)),
            "{word}: {runs:?}"
        );
    }
}

#[test]
fn a_text_block_is_a_string_throughout() {
    let text = "class A {\n  String a = \"\"\"\n    if (b) \"c\" \\\"\"\" // d\n    \\t \\\n    e\"\"\";\n  int f;\n}\n";
    assert!(!has_error(text));
    let document = highlighted(Language::Java, text);
    for part in ["\"\"\"", "if (b) \"c\" \\\"\"\" // d", "\\t \\", "e\"\"\""] {
        assert_all(&document, text, part, Some(String));
    }
    assert_all(&document, text, "int", Some(Type));
}

/// Where a text block's text starts, or goes on after an escape, the grammar takes a `/*` or `//`
/// for a comment if that reaches further than the text up to the next `"` or `\` (ADR 0356). The
/// comment's colour then runs on past the string, to the next `*/` or the line's end. A release
/// that reads these as text makes this fail: take it out then, and out of the ADR.
#[test]
fn a_comment_s_start_can_end_a_text_block_early() {
    let block = |inside: &str| {
        format!(
            "class A {{\n  String a = \"\"\"\n    {inside}\"\"\";\n  int f;\n  /* b */ int g;\n}}\n"
        )
    };
    for inside in ["/* c", "\\t/* c", "\\t /* c", "\\\n    /* c\n    d"] {
        let text = block(inside);
        assert!(has_error(&text), "{inside}");
        let document = highlighted(Language::Java, &text);
        assert_all(&document, &text, "  int f;", Some(Comment));
        assert_all(&document, &text, "int g", None);
    }
    for inside in ["// c", "\\t // c"] {
        let text = block(inside);
        assert!(has_error(&text), "{inside}");
        let document = highlighted(Language::Java, &text);
        assert_all(&document, &text, "// c\"\"\";", Some(Comment));
    }
    for inside in [
        "c /* d",
        "\\tc // d",
        "\\t c /* d",
        "/* c */ d",
        "\\t/* c */ d",
        "// c\n    d",
        "\\t// c\n    d",
    ] {
        let text = block(inside);
        assert!(!has_error(&text), "{inside}");
        let document = highlighted(Language::Java, &text);
        assert_all(
            &document,
            &text,
            inside.trim_end_matches("\n    d"),
            Some(String),
        );
        assert_all(&document, &text, "int", Some(Type));
    }
}

#[test]
fn default_after_null_in_a_case_is_a_keyword() {
    let text = "class A { void a() { switch (o) { case null, default -> f(); } } }\n";
    assert_all(
        &highlighted(Language::Java, text),
        text,
        "default",
        Some(Keyword),
    );
}

#[test]
fn comments_do_not_nest_and_hold_no_code() {
    let text = "/* a /* 'b' class C */ int x = 1; // int 'y' 2\n/** {@link Z} */ int z;\n";
    assert_runs(
        &runs(&highlighted(Language::Java, text)),
        &[
            ("/* a /* 'b' class C */", Comment),
            ("int", Type),
            ("1", Constant),
            ("// int 'y' 2", Comment),
            ("/** {@link Z} */", Comment),
            ("int", Type),
        ],
    );
}

#[test]
fn java_fences_take_its_grammar() {
    for tag in ["java", "Java"] {
        let text = format!("Text.\n\n```{tag}\nfinal var a = f(\"b\"); // c\n```\n");
        assert_runs(
            &runs(&highlighted(Language::Markdown, &text)),
            &[
                ("final", Keyword),
                ("var", Keyword),
                ("f", Function),
                ("\"b\"", String),
                ("// c", Comment),
            ],
        );
    }
}

/// Crafted text of a fence's cap is read a bounded number of times, but for an unclosed comment on
/// each line: looking for its end reads the text from each, as in Go's, C's and JavaScript's
/// grammars, which read it more often still. The parser's time limit is what bounds those.
#[test]
fn crafted_java_is_read_a_bounded_number_of_times() {
    for atom in [
        "@", "@A(", "/*", "/**", "\"", "\"\"\"", "\"\"\"x ", "\"\"\"\\", "'", "'\\", "a<",
        "(a) ->", "case A(", "{", "a.", "new A(",
    ] {
        let text = atom.repeat(MAX_FENCE_BYTES / atom.len());
        let read = bytes_read(Language::Java, &text);
        assert!(
            read <= 8 * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
    let open = "/*\n".repeat(MAX_FENCE_BYTES / 3);
    assert!(bytes_read(Language::Java, &open) < bytes_read(Language::Go, &open));
}

/// What tree-sitter-java 0.23.5 does not know (ADR 0356, Q3). Each costs colour near it alone: the
/// method after it is read as ever. A release that reads one makes this fail: take it out then,
/// and out of the ADR.
#[test]
fn newer_syntax_the_grammar_does_not_know_costs_only_what_is_near() {
    for unknown in [
        "void a() { switch (o) { case A _, B _ -> f(); } }",
        "A(int b) { check(b); super(b); }",
        "void a() { if (o instanceof P(final int x)) f(); }",
        "void a() { if (o instanceof b.P(int x)) f(); }",
        "void a() { switch (o) { case final A x -> f(); } }",
    ] {
        let text = format!("class A {{\n  {unknown}\n  public int after() {{ return 1; }}\n}}\n");
        assert!(has_error(&text), "{unknown}");
        let runs = runs(&highlighted(Language::Java, &text));
        for run in [
            ("public", Keyword),
            ("after", Function),
            ("return", Keyword),
        ] {
            assert!(
                runs.contains(&(run.0.to_owned(), run.1)),
                "{unknown}: {runs:?}"
            );
        }
    }
    let text = "import module java.base;\nclass A { public int after() { return 1; } }\n";
    assert!(has_error(text));
    assert_all(
        &highlighted(Language::Java, text),
        text,
        "after",
        Some(Function),
    );
}
