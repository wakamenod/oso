//! Tests of an outline's text: its rows and nesting, its bounds, each language, and how a name is
//! written.
//!
//! Must not depend on: the file system or the app; each hands over a path and bytes.

use std::path::Path;
use std::time::{Duration, Instant};

use oso_syntax::Queries;

use super::{MAX_DEFINITIONS, NAME_BYTES, NOT_PARSED, TEXT_BYTES, outline};

/// The outline of `text` in a file named `name`, with time enough.
fn of(name: &str, text: &str) -> Result<String, String> {
    let until = Instant::now() + Duration::from_secs(60);
    let file = (Path::new(name), text.as_bytes());
    outline(file, false, &mut Queries::new(), until).unwrap()
}

#[test]
fn definitions_are_rows_with_their_lines_nested_by_what_holds_them() {
    let text = "struct A;\n\nimpl A {\n    fn b(&self) {\n        fn c() {}\n    }\n    \
                fn d() {}\n}\n\nconst E: u8 = 1;\n";
    assert_eq!(
        of("/w/a.rs", text).unwrap(),
        "/w/a.rs: rust, 10 lines, 6 definitions\n\
         1-1 type A\n\
         3-8 impl A\n\
         \x20 4-6 method b\n\
         \x20   5-5 fn c\n\
         \x20 7-7 method d\n\
         10-10 const E\n"
    );
}

#[test]
fn the_first_line_counts_one_and_none_and_says_what_is_unsaved() {
    assert_eq!(
        of("a.rs", "").unwrap(),
        "a.rs: rust, 0 lines, 0 definitions\n"
    );
    assert_eq!(
        of("a.rs", "fn a() {}").unwrap(),
        "a.rs: rust, 1 line, 1 definition\n1-1 fn a\n"
    );
    let until = Instant::now() + Duration::from_secs(60);
    let file = (Path::new("a.rs"), &b"// none\n"[..]);
    let unsaved = outline(file, true, &mut Queries::new(), until);
    assert_eq!(
        unsaved.unwrap().unwrap(),
        "a.rs: rust, 1 line, 0 definitions\n\
         a buffer has unsaved edits of this file, which are not in this outline\n"
    );
}

/// Every language with a definitions query gives one, by its file's name.
#[test]
fn each_language_with_a_query_has_an_outline() {
    for (name, text, row) in [
        ("a.rs", "fn a() {}\n", "1-1 fn a"),
        ("a.go", "package p\n\nfunc a() {}\n", "3-3 fn a"),
        ("a.js", "function a() {}\n", "1-1 fn a"),
        ("a.ts", "function a() {}\n", "1-1 fn a"),
        ("a.tsx", "function a() {}\n", "1-1 fn a"),
        ("a.c", "int a(void) { return 0; }\n", "1-1 fn a"),
        ("a.cpp", "int a() { return 0; }\n", "1-1 fn a"),
        ("a.rb", "class A\nend\n", "1-2 type A"),
        ("a.sh", "a() {\n  :\n}\n", "1-3 fn a"),
        ("a.el", "(defun a () nil)\n", "1-1 fn a"),
        ("a.lua", "function a() end\n", "1-1 fn a"),
        ("a.dart", "class A {}\n", "1-1 type A"),
        ("A.java", "class A {}\n", "1-1 type A"),
        ("A.kt", "class A\n", "1-1 type A"),
        ("a.swift", "class A {}\n", "1-1 type A"),
        ("a.py", "class A:\n    pass\n", "1-2 type A"),
        (
            "Dockerfile",
            "FROM a AS b\nRUN c\n\nFROM d\n",
            "1-2 module b",
        ),
        ("Makefile", "a: b\n\tc\n\n", "1-2 fn a"),
        ("justfile", "a: b\n  c\n\n", "1-2 fn a"),
        ("a.sql", "CREATE TABLE a (\n  b int\n);\n", "1-3 table a"),
        ("b.sql", "CREATE VIEW a AS SELECT 1;\n", "1-1 view a"),
    ] {
        let outline = of(name, text).unwrap();
        assert!(outline.lines().any(|line| line == row), "{name}: {outline}");
    }
}

#[test]
fn a_script_with_no_extension_goes_by_its_first_line() {
    let outline = of("/w/run", "#!/usr/bin/env python3\ndef a():\n    pass\n").unwrap();
    assert!(outline.starts_with("/w/run: python, 3 lines"), "{outline}");
    assert!(outline.ends_with("2-3 fn a\n"), "{outline}");
}

#[test]
fn a_language_with_no_query_is_named_in_the_refusal() {
    assert_eq!(
        of("a.toml", "[a]\n").unwrap_err(),
        "no outline for TOML files: search it with your own tools"
    );
    assert!(
        of("notes", "text\n")
            .unwrap_err()
            .starts_with("no outline for")
    );
}

#[test]
fn past_the_most_definitions_the_rest_is_counted() {
    let text = "fn a() {}\n".repeat(MAX_DEFINITIONS + 7);
    let outline = of("a.rs", &text).unwrap();
    assert_eq!(outline.lines().count(), 1 + MAX_DEFINITIONS + 1);
    assert_eq!(outline.lines().last(), Some("… 7 more definitions"));
}

#[test]
fn long_names_are_cut_and_the_text_keeps_to_its_bound() {
    let name = "a".repeat(NAME_BYTES * 2);
    let text = format!("fn {name}() {{}}\n").repeat(400);
    let outline = of("a.rs", &text).unwrap();
    assert!(outline.len() <= TEXT_BYTES, "{}", outline.len());
    let mut rows = outline.lines().skip(1);
    let row = rows.next().unwrap();
    assert_eq!(row, format!("1-1 fn {}", "a".repeat(NAME_BYTES)));
    let shown = outline.lines().count() - 2;
    let last = outline.lines().last().unwrap();
    assert_eq!(last, format!("… {} more definitions", 400 - shown));
}

/// A name is the file's text: it stays on its row and hides nothing.
#[test]
fn a_name_is_one_line_with_its_hidden_characters_written_out() {
    let outline = of("a.rs", "impl A<\n    B,\n> {}\n").unwrap();
    assert_eq!(outline.lines().nth(1), Some("1-3 impl A< B, >"));
    let outline = of("a.rb", "class A\n  def b; end\nend\n").unwrap();
    assert!(outline.contains("\n  2-2 method b\n"), "{outline}");
    let outline = of("/w/a\u{202e}\nb.rs", "").unwrap();
    assert!(
        outline.starts_with("/w/a\\u{202e}\\u{a}b.rs: rust"),
        "{outline}"
    );
}

#[test]
fn a_text_past_the_parsers_limits_is_refused() {
    let line = format!("fn a() {{ {} }}\n", "b();".repeat(5000));
    assert_eq!(of("a.rs", &line).unwrap_err(), NOT_PARSED);
    // More definitions than oso keeps leaves none, which must not read as a file with none.
    let many = "fn a() {}\n".repeat((1 << 14) + 1);
    assert_eq!(of("a.rs", &many).unwrap_err(), NOT_PARSED);
}

#[test]
fn nothing_is_made_once_nobody_waits() {
    let file = (Path::new("a.rs"), &b"fn a() {}\n"[..]);
    assert!(outline(file, false, &mut Queries::new(), Instant::now()).is_none());
}
