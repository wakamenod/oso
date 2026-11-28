//! Tests of the defuns a document's definitions query finds: each language's, their nesting,
//! after edits, and on crafted text (ADR 0190, step 7).
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::{DefunKind, Splice};

use super::super::highlight_tests::highlighted;
use super::super::tests::{LONG, apply};
use super::super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Each defun's kind, name and first bytes, by start.
fn defuns(document: &Document) -> Vec<(DefunKind, String, String)> {
    let text = document.text.to_string();
    document
        .defuns()
        .iter()
        .map(|defun| {
            let head: String = text[defun.range.clone()].chars().take(12).collect();
            (defun.kind, text[defun.name.clone()].to_owned(), head)
        })
        .collect()
}

fn named(document: &Document) -> Vec<(DefunKind, String)> {
    defuns(document)
        .into_iter()
        .map(|(kind, name, _)| (kind, name))
        .collect()
}

fn of(pairs: &[(DefunKind, &str)]) -> Vec<(DefunKind, String)> {
    pairs
        .iter()
        .map(|(kind, name)| (*kind, (*name).to_owned()))
        .collect()
}

use DefunKind::{Constant, Function, Implementation, Interface, Macro, Method, Module, Type};

#[test]
fn rust_items_nest_and_an_impls_functions_are_methods() {
    let text = "struct Point { x: i32 }\n\
                impl Point {\n    fn new() -> Self { todo!() }\n}\n\
                trait Shape {\n    fn area(&self) -> f64;\n}\n\
                mod inner {\n    fn helper() {}\n}\n\
                macro_rules! twice { () => {} }\n\
                const MAX: u32 = 1;\n\
                fn main() {}\n";
    let document = highlighted(Language::Rust, text);
    assert_eq!(
        named(&document),
        of(&[
            (Type, "Point"),
            (Implementation, "Point"),
            (Method, "new"),
            (Interface, "Shape"),
            (Method, "area"),
            (Module, "inner"),
            (Function, "helper"),
            (Macro, "twice"),
            (Constant, "MAX"),
            (Function, "main"),
        ])
    );
    let (_, _, head) = &defuns(&document)[1];
    assert_eq!(head, "impl Point {");
}

#[test]
fn go_declarations() {
    let text = "package p\n\n\
                type Shape interface { Area() float64 }\n\n\
                type Point struct { X int }\n\n\
                func (p Point) Area() float64 { return 0 }\n\n\
                func main() {}\n";
    let document = highlighted(Language::Go, text);
    assert_eq!(
        named(&document),
        of(&[
            (Interface, "Shape"),
            (Type, "Point"),
            (Method, "Area"),
            (Function, "main")
        ])
    );
    assert!(defuns(&document)[0].2.starts_with("type Shape"));
}

#[test]
fn script_classes_methods_and_functions_in_variables() {
    let text = "class A {\n  constructor() {}\n  run() {}\n}\n\
                function f() {}\n\
                const g = () => 1;\n\
                let h = function () {};\n\
                const x = 1;\n";
    for language in [Language::JavaScript, Language::TypeScript, Language::Tsx] {
        let document = highlighted(language, text);
        assert_eq!(
            named(&document),
            of(&[
                (Type, "A"),
                (Method, "constructor"),
                (Method, "run"),
                (Function, "f"),
                (Function, "g"),
                (Function, "h"),
            ]),
            "{language:?}"
        );
        assert!(defuns(&document)[4].2.starts_with("const g"));
    }
}

#[test]
fn typescript_declarations() {
    let text = "interface I { m(): void }\n\
                type T = number;\n\
                enum E { A }\n\
                namespace N { function inside() {} }\n\
                abstract class C { abstract go(): void; }\n\
                declare function d(): void;\n";
    let document = highlighted(Language::TypeScript, text);
    assert_eq!(
        named(&document),
        of(&[
            (Interface, "I"),
            (Method, "m"),
            (Type, "T"),
            (Type, "E"),
            (Module, "N"),
            (Function, "inside"),
            (Type, "C"),
            (Method, "go"),
            (Function, "d"),
        ])
    );
}

#[test]
fn a_language_no_query_finds_defuns_in_has_none() {
    for (language, text) in [
        (Language::Css, "a { color: red }\n"),
        (Language::Markdown, "# Title\n\ntext\n"),
        (Language::Json, "{\"a\": 1}\n"),
    ] {
        assert_eq!(highlighted(language, text).defuns().iter().count(), 0);
    }
}

/// Edits `document` with one splice that puts `new` in place of `old_len` bytes at `start`,
/// and highlights it to the end.
fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
    let splice = Splice {
        start,
        old_len,
        new_len: new.len(),
    };
    let after = apply(&document.text, &[(splice, new.to_owned())]);
    document.edit(&[splice], &after);
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
}

#[test]
fn defuns_follow_edits_and_an_outer_one_takes_its_new_extent() {
    let text = "impl A {\n    fn one() {}\n}\n\nfn two() {}\n";
    let mut document = highlighted(Language::Rust, text);
    assert_eq!(
        named(&document),
        of(&[(Implementation, "A"), (Method, "one"), (Function, "two")])
    );
    // A method put in the impl: the impl grows, and `two` moves.
    let at = text.find("}\n}").unwrap() + 2;
    edit(&mut document, at, 0, "    fn three() {}\n");
    assert_eq!(
        named(&document),
        of(&[
            (Implementation, "A"),
            (Method, "one"),
            (Method, "three"),
            (Function, "two")
        ])
    );
    let text = document.text.to_string();
    let outer = document.defuns().iter().next().unwrap().range.clone();
    assert_eq!(
        &text[outer],
        "impl A {\n    fn one() {}\n    fn three() {}\n}"
    );
    // `fn` made into another word: the function is gone.
    let at = text.find("fn two").unwrap();
    edit(&mut document, at, 2, "xx");
    assert_eq!(
        named(&document),
        of(&[(Implementation, "A"), (Method, "one"), (Method, "three")])
    );
}

#[test]
fn many_defuns_hold_none_and_cost_a_bounded_time() {
    // Under the most they keep, all are found.
    let text = "fn a(){}\n".repeat(5000);
    assert_eq!(
        highlighted(Language::Rust, &text).defuns().iter().count(),
        5000
    );
    // More functions than the defuns keep: the buffer finds them by their lines instead.
    let text = "fn a(){}\n".repeat((1 << 14) + 1);
    let started = Instant::now();
    let mut document = Document::new(Language::Rust, Rope::from(text.as_str()));
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
    let took = started.elapsed();
    assert_eq!(document.defuns().iter().count(), 0);
    assert!(took < Duration::from_secs(20), "{took:?}");
    // Deep nesting: each level found once, in bounded time.
    let depth = 2000;
    let text = format!("{}{}", "mod m {\n".repeat(depth), "}\n".repeat(depth));
    let started = Instant::now();
    let document = highlighted(Language::Rust, &text);
    assert_eq!(document.defuns().iter().count(), depth);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
}
