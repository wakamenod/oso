//! Tests of C and C++ (ADR 0192): each one's captures, the part they share, comments as one run,
//! line breaks plain, their fences, and C++'s queries compiled in two slices. Definitions are
//! `defuns`'s, crafted nesting `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use std::time::Duration;

use oso_core::rope::Rope;

use super::highlight_tests::{assert_runs, has, highlighted, runs};
use super::tests::LONG;
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::{Defined, Kind, Queries};

/// No run is `part` itself, whatever it is: `part` may be inside a longer one.
#[track_caller]
fn assert_no_run(runs: &[(std::string::String, Highlight)], part: &str) {
    assert!(
        runs.iter().all(|(run, _)| run != part),
        "{part:?} in {runs:?}"
    );
}

/// C source that both grammars read alike.
const C: &str = "#include <stdio.h>\n#include \"local.h\"\n\
                 #define MAX(a, b) ((a) > (b) ? (a) : (b))\n#define LIMIT 10\n\
                 #ifdef DEBUG\n#endif\n#pragma once\n\
                 // note\n\
                 typedef struct Point { int x; unsigned long y; int ID; } Point;\n\
                 enum Color { RED, GREEN };\n\
                 static const char *name(struct Point *p) {\n\
                 \x20   char c = 'c';\n\
                 \x20   p->x = sizeof(int);\n\
                 \x20   printf(\"%d\\n\", MAX(p->x, LIMIT), true, NULL, 2.5f);\n\
                 \x20   p->move(1);\n\
                 \x20   if (c) { goto done; }\n\
                 done:\n\
                 \x20   return c ? \"s\" : 0;\n\
                 }\n\
                 __attribute__((unused)) static int counter;\n";

/// What [`C`] is, in either grammar.
const C_EXPECTED: [(&str, Highlight); 41] = [
    ("#include", Macro),
    ("<stdio.h>", String),
    ("\"local.h\"", String),
    ("#define", Macro),
    ("MAX", Macro),
    ("LIMIT", Macro),
    ("#ifdef", Macro),
    ("DEBUG", Macro),
    ("#endif", Macro),
    ("#pragma", Macro),
    ("// note", Comment),
    ("typedef", Keyword),
    ("struct", Keyword),
    ("Point", Type),
    ("int", Type),
    ("x", Property),
    ("unsigned long", Type),
    ("ID", Constant),
    ("enum", Keyword),
    ("Color", Type),
    ("RED", Constant),
    ("GREEN", Constant),
    ("static", Keyword),
    ("const", Keyword),
    ("char", Type),
    ("name", Function),
    ("'c'", String),
    ("sizeof", Keyword),
    ("printf", Function),
    ("\"%d\\n\"", String),
    ("MAX", Function),
    ("LIMIT", Constant),
    ("true", Constant),
    ("NULL", Constant),
    ("2.5f", Constant),
    ("move", Function),
    ("if", Keyword),
    ("goto", Keyword),
    ("return", Keyword),
    ("\"s\"", String),
    ("__attribute__((unused))", Macro),
];

#[test]
fn c_captures() {
    let runs = runs(&highlighted(Language::C, C));
    assert_runs(&runs, &C_EXPECTED);
    assert_runs(&runs, &[("0", Constant)]);
    // A label, a macro's body and its parameters stay plain.
    assert_no_run(&runs, "done");
    assert_no_run(&runs, "a");
    assert_no_run(&runs, "((a) > (b) ? (a) : (b))");
}

/// C++'s query is its own part, then C's (ADR 0192): C reads the same in it.
#[test]
fn c_reads_the_same_in_cpp() {
    let c = runs(&highlighted(Language::C, C));
    let cpp = runs(&highlighted(Language::Cpp, C));
    assert_runs(&cpp, &C_EXPECTED);
    assert_eq!(c, cpp);
}

#[test]
fn cpp_captures() {
    let text = "#include <vector>\n\
                using std::string;\n\
                namespace app {\n\
                template <typename T>\n\
                class Box final : public Base {\n\
                public:\n\
                \x20   [[nodiscard]] auto get() const noexcept -> T { return this->value; }\n\
                \x20   ~Box() override;\n\
                \x20   bool operator==(const Box &other) const;\n\
                private:\n\
                \x20   T value = nullptr;\n\
                \x20   static constexpr int SIZE = 4;\n\
                };\n\
                }\n\
                void app::Box::run() {\n\
                \x20   auto v = std::make_unique<int>(1);\n\
                \x20   std::vector<int> xs{1, 2};\n\
                \x20   xs.push_back(R\"(raw \"text\")\");\n\
                \x20   v->get<int>();\n\
                \x20   try { throw std::runtime_error(\"e\"); } catch (...) {}\n\
                \x20   delete new int(2);\n\
                \x20   bool ok = true && false;\n\
                }\n";
    let runs = runs(&highlighted(Language::Cpp, text));
    assert_runs(
        &runs,
        &[
            ("#include", Macro),
            ("<vector>", String),
            ("using", Keyword),
            ("namespace", Keyword),
            ("template", Keyword),
            ("typename", Keyword),
            ("T", Type),
            ("class", Keyword),
            ("Box", Type),
            ("final", Keyword),
            ("public", Keyword),
            ("Base", Type),
            ("[[nodiscard]]", Macro),
            ("auto", Type),
            ("get", Function),
            ("const", Keyword),
            ("noexcept", Keyword),
            ("this", Keyword),
            ("value", Property),
            ("~Box", Function),
            ("override", Keyword),
            ("operator==", Function),
            ("private", Keyword),
            ("nullptr", Constant),
            ("static", Keyword),
            ("constexpr", Keyword),
            ("SIZE", Constant),
            ("4", Constant),
            ("run", Function),
            ("make_unique", Function),
            ("vector", Type),
            ("push_back", Function),
            ("R\"(raw \"text\")\"", String),
            ("try", Keyword),
            ("throw", Keyword),
            ("runtime_error", Function),
            ("\"e\"", String),
            ("catch", Keyword),
            ("delete", Keyword),
            ("new", Keyword),
            ("bool", Type),
            ("true", Constant),
            ("false", Constant),
        ],
    );
    // Namespaces stay plain, as Go's packages do (ADR 0192).
    assert_no_run(&runs, "std");
    assert_no_run(&runs, "app");
}

/// `C-e` takes a comment's run for the whole comment (ADR 0111, step 6), so no capture may
/// paint inside one: a trailing comment is one run, whatever it holds, after a directive too.
/// A `//` comment after a `#define`'s value is part of the value to both grammars, so it stays
/// plain, as the value does.
#[test]
fn a_comment_is_one_run() {
    let text = "f(1); // TODO: \"s\" 2 NULL f() 'c' this\n\
                int x; /* <a.h> #define R\"(x)\" */\n\
                #define X 1 /* c MAX */\n\
                #include <a.h> // d \"s\"\n\
                #define Y 2 // e MAX\n";
    for language in [Language::C, Language::Cpp] {
        let runs = runs(&highlighted(language, text));
        assert_runs(
            &runs,
            &[
                ("// TODO: \"s\" 2 NULL f() 'c' this", Comment),
                ("/* <a.h> #define R\"(x)\" */", Comment),
                ("/* c MAX */", Comment),
                ("// d \"s\"", Comment),
                ("Y", Macro),
            ],
        );
        assert!(
            runs.iter()
                .all(|(run, _)| !run.contains("MAX") || run.starts_with("/*")),
            "{language:?}: {runs:?}"
        );
    }
}

#[test]
fn line_breaks_are_never_highlighted() {
    let c = "/* a\nb */\nconst char *s = \"a\\\nb\";\n#define A \\\n  1\n// c \\\nd\n";
    let cpp = "auto s = R\"x(a\n\nb)x\";\n/* a\nb */\n";
    for (language, text) in [(Language::C, c), (Language::Cpp, c), (Language::Cpp, cpp)] {
        let document = highlighted(language, text);
        let highlights = document.highlights();
        for (at, _) in text.match_indices('\n') {
            assert_eq!(highlights.at(at), None, "{language:?} at {at} in {text:?}");
        }
        assert!(!runs(&document).is_empty(), "{language:?}");
    }
}

#[test]
fn fences_of_c_and_cpp() {
    // C's names read `namespace` as a name, C++'s as a keyword.
    for name in ["c", "h", "C"] {
        let text = format!("```{name}\nint a = 1;\nnamespace n {{}}\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(&runs, &[("int", Type), ("1", Constant)]);
        assert!(!has(&runs, "namespace", Keyword), "{name}: {runs:?}");
    }
    for name in ["cpp", "c++", "cc", "cxx", "hpp", "CPP"] {
        let text = format!("```{name}\nint a = 1;\nnamespace n {{}}\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("int", Type), ("1", Constant), ("namespace", Keyword)],
        );
    }
    // Not these: `hh`, `objc` and `cs` name no grammar here.
    for name in ["hh", "objc", "cs", "c#"] {
        let text = format!("```{name}\nint a = 1;\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert!(!has(&runs, "int", Type), "{name}: {runs:?}");
    }
}

/// A document's queries are compiled one after another while the slice lasts, so C++'s two,
/// about 20 and 25 ms, fall in two slices, not one (ADR 0192, step 2a); what comes of it is
/// what one call gives.
///
/// Only the compiling is in slices of 1 µs: each call compiles one query at least, but a
/// piece need not fit one, as tree-sitter may stop a query at its first progress check, and a
/// slow machine does so at every call. The rest is done in one long slice.
#[test]
fn a_slice_that_compiles_a_query_leaves_the_next_to_the_next_slice() {
    let text = "class A { int f() { return 1; } };\n";
    let mut queries = Queries::new();
    let mut document = Document::new(Language::Cpp, Rope::from(text));
    let slice = Duration::from_micros(1);
    assert_eq!(
        document.highlight(&mut queries, &[], slice, wall),
        Highlighted::Paused
    );
    assert!(queries.get(Kind::Highlights(Language::Cpp)).is_some());
    assert!(!queries.tried(Kind::Definitions(Defined::Cpp)));
    // The next compiles the other, though nothing is left of its slice to wait for.
    assert_eq!(
        document.highlight(&mut queries, &[], slice, wall),
        Highlighted::Paused
    );
    assert!(queries.get(Kind::Definitions(Defined::Cpp)).is_some());
    assert_eq!(
        document.highlight(&mut queries, &[], LONG, wall),
        Highlighted::Done
    );
    let whole = highlighted(Language::Cpp, text);
    assert_eq!(runs(&document), runs(&whole));
    assert_eq!(document.defuns().iter().count(), 2);
}
