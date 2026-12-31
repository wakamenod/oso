//! Tests of the tests in a buffer (ADR 0361, step 4), from definitions put there by hand.
//!
//! Must not depend on: a grammar.

use std::ops::Range;

use super::{MAX_MODULES, MAX_NAME, MAX_TESTS, tests_of};
use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::rope::Rope;
use crate::syntax::DefunKind::{
    Case, Function, Implementation, Mark, Method, Module, Suite, Test, Type,
};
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
    (tests_of(&Rope::from(text), &defuns(text, found), Mode::Rust).into_iter())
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

/// Swift's extension holds tests as its type does, one of a type in another by both names.
#[test]
fn an_extension_holds_tests_in_swift_alone() {
    let text = "extension A . B { func adds() {} }";
    let adds = "func adds() {}";
    let found = vec![
        part(text, text, "A . B", Implementation),
        part(text, adds, "adds", Method),
        part(text, adds, "adds", Test),
    ];
    assert!(named(text, found.clone()).is_empty());
    let tests = tests_of(&Rope::from(text), &defuns(text, found), Mode::Swift);
    assert_eq!(
        (&tests[0].modules[..], &tests[0].name[..]),
        (&["A".into(), "B".into()][..], "adds")
    );
}

/// JUnit runs a method of a class, and Kotlin's names in backquotes are said with none.
#[test]
fn a_test_of_java_s_and_kotlin_s_is_in_a_class() {
    let text = "class A { class `B c` { fun `adds two`() {} } } fun `top one`() {}";
    let mut found = vec![
        part(
            text,
            "class A { class `B c` { fun `adds two`() {} } }",
            "A",
            Type,
        ),
        part(text, "class `B c` { fun `adds two`() {} }", "`B c`", Type),
    ];
    for (function, name) in [
        ("fun `adds two`() {}", "`adds two`"),
        ("fun `top one`() {}", "`top one`"),
    ] {
        found.extend([Method, Test].map(|kind| part(text, function, name, kind)));
    }
    let tests = |mode| -> Vec<String> {
        (tests_of(&Rope::from(text), &defuns(text, found.clone()), mode).into_iter())
            .map(|test| [test.modules, vec![test.name]].concat().join("|"))
            .collect()
    };
    assert_eq!(tests(Mode::Kotlin), ["A|B c|adds two"]);
    assert_eq!(tests(Mode::Java), ["A|`B c`|`adds two`"]);
    assert_eq!(tests(Mode::Rust), ["A|`B c`|`adds two`", "`top one`"]);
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

#[test]
fn a_method_in_a_class_is_a_test_and_a_call_is_one_by_itself() {
    let text = "class A: def test_a def b";
    let found = vec![
        part(text, text, "A", Type),
        part(text, "def test_a", "test_a", Method),
        part(text, "def test_a", "test_a", Test),
        part(text, "def b", "b", Method),
    ];
    assert_eq!(named(text, found), ["A::test_a"]);

    let text = "d('s', it('a') it(b)) it('c')";
    let nameless = |text: &str, call: &str| {
        let start = text.find(call).unwrap();
        defun(start..start + call.len(), start..start, Case)
    };
    let found = vec![
        part(text, "d('s', it('a') it(b))", "'s'", Suite),
        part(text, "it('a')", "'a'", Case),
        nameless(text, "it(b)"),
        part(text, "it('c')", "'c'", Case),
    ];
    let tests = tests_of(&Rope::from(text), &defuns(text, found.clone()), Mode::Rust);
    assert!(tests.iter().all(|test| test.call));
    assert_eq!(tests[1].range, found[2].range);
    assert_eq!(named(text, found), ["s::a", "s::", "c"]);
}

#[test]
fn what_a_call_says_is_known_only_where_reading_tells_it() {
    let said = |name: &str| {
        let text = Rope::from(name);
        super::said(&text, &(0..name.len()), Mode::Rust)
    };
    for (name, what) in [
        ("'a b'", "a b"),
        (r"'it\'s'", "it's"),
        (r#""a \\ b""#, r"a \ b"),
        ("`a $b #c`", "a $b #c"),
        ("'${a}'", "${a}"),
        ("Shop::Sum", "Shop::Sum"),
        ("r", "r"),
        // Dart's.
        (r"r'a\d+ ${b}$'", r"a\d+ ${b}$"),
        ("\"it's \"\n    'one ' r'\\name'", r"it's one \name"),
        ("'''it's '''", "it's "),
        (r#"r"""a "\" b""""#, r#"a "\" b"#),
        ("'' 'a'", "a"),
    ] {
        assert_eq!(said(name).as_deref(), Some(what), "{name}");
    }
    let long = format!("'{}'", "x".repeat(MAX_NAME));
    for name in [
        "",
        "''",
        "'",
        "`a ${b}`",
        "\"a #{b}\"",
        r"'a\nb'",
        r"'a\'",
        &long,
        "'a' b",
        "'a' /* b */ 'c'",
        r"'a' 'b\n'",
        "'''\na'''",
        "'''a''",
        "r'a",
    ] {
        assert_eq!(said(name), None, "{name}");
    }
}

#[test]
fn a_haskell_name_is_what_its_literal_says() {
    let name = |literal: &str| {
        let text = format!("it {literal} x");
        let found = vec![part(&text, &text, literal, Case)];
        let defuns = defuns(&text, found);
        tests_of(&Rope::from(text.as_str()), &defuns, Mode::Haskell)[0]
            .name
            .clone()
    };
    assert_eq!(name(r#""adds two""#), "adds two");
    assert_eq!(
        name(r#""a \"b\" \\ ${c} #{d} é""#),
        r#"a "b" \ ${c} #{d} é"#
    );
    // Escapes that stand for another sign, for none, or for a gap over lines.
    for literal in [
        r#""a\nb""#,
        r#""a\&b""#,
        r#""a\^Ab""#,
        r#""a\1234""#,
        "\"a\\\n  \\b\"",
        r#""""#,
    ] {
        assert_eq!(name(literal), "", "{literal}");
    }
}

/// `@Test` is of the function right after it, by whatever name; XCTest's have none, and their names start with `test`.
#[test]
fn a_test_of_swift_s_newer_library_says_whether_it_takes_arguments() {
    let text = "class A: B { func testOld() {} }
@Test func adds() {}
struct S { @Test(\"a (1)\", arguments: [1, 2]) func testEach(_ n: Int) {} @Test
  func testNew() {} }
class C: B { func testAfter() {} }";
    let tests = [
        ("func testOld() {}", "testOld", None),
        ("func adds() {}", "adds", Some(false)),
        ("func testEach(_ n: Int) {}", "testEach", Some(true)),
        ("func testNew() {}", "testNew", Some(false)),
        ("func testAfter() {}", "testAfter", None),
    ];
    let found = (tests.iter())
        .flat_map(|(function, name, _)| [Method, Test].map(|kind| part(text, function, name, kind)))
        .collect();
    let told = tests_of(&Rope::from(text), &defuns(text, found), Mode::Swift);
    let told_at: [usize; 5] = std::array::from_fn(|n| told[n].range.start);
    let told: Vec<_> = (told.iter())
        .map(|of| (of.name.as_str(), of.arguments))
        .collect();
    assert_eq!(told, tests.map(|(_, name, arguments)| (name, arguments)));
    // The attribute is a part of the test, so that the cursor on it is in the test.
    let starts = told_at.map(|at| &text[at..at + 5]);
    assert_eq!(starts, ["func ", "@Test", "@Test", "@Test", "func "]);
}
