//! Tests of the tests in a buffer (ADR 0361, step 4), from definitions put there by hand.
//!
//! Must not depend on: a grammar.

use std::ops::Range;

use super::{MAX_MODULES, MAX_NAME, MAX_TESTS, tests_of};
use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::rope::Rope;
use crate::syntax::DefunKind::{Function, Implementation, Mark, Module, Test};
use crate::syntax::{Defun, DefunKind, Defuns, Highlights};

fn defun(range: Range<usize>, name: Range<usize>, kind: DefunKind) -> Defun {
    Defun { range, name, kind }
}

/// The part `part` of `text`, named by the word in it, of `kind`.
fn part(text: &str, part: &str, name: &str, kind: DefunKind) -> Defun {
    let start = text.find(part).unwrap();
    let at = start + part.find(name).unwrap();
    defun(start..start + part.len(), at..at + name.len(), kind)
}

fn defuns(text: &str, found: Vec<Defun>) -> Defuns {
    let mut defuns = Defuns::new();
    defuns.replace(0..text.len(), found);
    defuns
}

/// Each test's modules and name, as one text.
fn named(text: &str, found: Vec<Defun>) -> Vec<String> {
    (tests_of(&Rope::from(text), &defuns(text, found)).into_iter())
        .map(|test| [test.modules, vec![test.name]].concat().join("::"))
        .collect()
}

const CODE: &str = "\
#[test] fn top() {}
mod a { mod b { #[test] #[test] fn deep() {} } #[test] fn less() {} }
impl T { #[test] fn no() {} }
fn f() { #[test] fn never() {} }
#[test] fn end() {}
";

#[test]
fn a_test_has_the_modules_around_it_and_is_in_nothing_else() {
    let b = "mod b { #[test] #[test] fn deep() {} }";
    let a = format!("mod a {{ {b} #[test] fn less() {{}} }}");
    let mut found = vec![
        part(CODE, &a, "a", Module),
        part(CODE, b, "b", Module),
        part(CODE, "#[test] fn deep", "[", Test),
        part(CODE, "impl T { #[test] fn no() {} }", "T", Implementation),
        part(CODE, "fn f() { #[test] fn never() {} }", "f", Function),
        part(CODE, "#[test] fn top", "[", Mark),
    ];
    for name in ["top", "deep", "less", "no", "never", "end"] {
        let function = format!("fn {name}() {{}}");
        found.push(part(CODE, &function, name, Function));
        let mut mark = part(CODE, &format!("#[test] {function}"), name, Test);
        mark.range.end = mark.range.start + "#[test]".len();
        mark.name = mark.range.start..mark.range.start;
        found.push(mark);
    }
    // The module's own name, not the first letter of `mod a`.
    let at = CODE.find("a { mod b").unwrap();
    found[0].name = at..at + 1;
    let at = CODE.find("b { #").unwrap();
    found[1].name = at..at + 1;
    assert_eq!(named(CODE, found), ["top", "a::b::deep", "a::less", "end"]);
}

#[test]
fn a_mark_with_no_function_of_its_own_and_a_name_too_long_are_no_tests() {
    // Nothing after it; what comes next is no function; and the next is outside its module.
    let text = "#[test] mod a { #[test] } fn one() {}";
    let marks = [text.find("#[test] m"), text.find("#[test] }")].map(|at| {
        let at = at.unwrap();
        defun(at..at + 7, at..at, Test)
    });
    let module = part(text, "mod a { #[test] }", "a", Module);
    let function = part(text, "fn one() {}", "one", Function);
    assert!(named(text, marks.to_vec()).is_empty());
    let found = [marks.to_vec(), vec![module, function]].concat();
    assert!(named(text, found).is_empty());
    let long = "x".repeat(MAX_NAME + 1);
    let text = format!("fn {long}() {{}} fn {}() {{}}", &long[1..]);
    let both = [&long[..], &long[1..]].map(|name| format!("fn {name}() {{}}"));
    let start = both[0].len() + 1;
    let found = |kind| {
        [
            defun(0..both[0].len(), 3..3 + long.len(), kind),
            defun(start..text.len(), start + 3..start + 2 + long.len(), kind),
        ]
    };
    let found = [found(Function), found(Test)].concat();
    assert_eq!(named(&text, found), [&long[1..]]);
}

#[test]
fn what_is_kept_and_read_is_bounded() {
    let nested = |depth: usize| {
        let text = "m".repeat(depth) + "t" + &" ".repeat(depth);
        let mut found: Vec<Defun> = (0..depth)
            .map(|at| defun(at..text.len() - at, at..at + 1, Module))
            .collect();
        found.push(defun(depth..depth + 1, depth..depth + 1, Function));
        found.push(defun(depth..depth + 1, depth..depth + 1, Test));
        named(&text, found).len()
    };
    assert_eq!((nested(MAX_MODULES), nested(MAX_MODULES + 1)), (1, 0));
    let text = "t ".repeat(MAX_TESTS + 5);
    let found = (0..MAX_TESTS + 5)
        .flat_map(|at| {
            [Function, Test].map(|kind| defun(at * 2..at * 2 + 1, at * 2..at * 2 + 1, kind))
        })
        .collect();
    assert_eq!(named(&text, found).len(), MAX_TESTS);
}

#[test]
fn a_buffer_has_them_once_its_definitions_are_known() {
    let text = "#[test] fn one() {}";
    let mut buffer = Buffer::from_text("a.rs", text);
    buffer.set_mode(Mode::Rust);
    let revision = buffer.revision();
    let id = |editor: &Editor| editor.window().buffer();
    let before = Editor::with_buffer(Buffer::from_text("a.rs", text));
    assert_eq!(before.named_tests(id(&before)), None);
    assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
    let found = vec![
        part(text, "fn one() {}", "one", Function),
        defun(0..7, 0..0, Test),
    ];
    assert!(buffer.take_defuns(revision, defuns(text, found)));
    let editor = Editor::with_buffer(buffer);
    let tests = editor.named_tests(id(&editor)).unwrap();
    assert_eq!((tests.len(), tests[0].range.clone()), (1, 0..text.len()));
}
