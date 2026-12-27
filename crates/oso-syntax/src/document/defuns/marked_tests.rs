//! Tests of the tests that Rust's and Go's definitions queries mark (ADR 0361).
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Instant;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::syntax::{DefunKind, Highlights};

use super::tests::edit;
use crate::document::Document;
use crate::document::highlight_tests::highlighted;
use crate::language::Language;

/// The tests in `document`, as the editor reads them from its definitions and marks.
fn tests(document: &Document) -> Vec<String> {
    let text = document.text.to_string();
    let defuns = document.defuns();
    assert!((defuns.iter()).all(|defun| defun.kind != DefunKind::Test));
    let mut buffer = Buffer::from_text("a", &text);
    // A mode whose text is parsed; which one it is does not matter here.
    buffer.set_mode(Mode::Rust);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
    assert!(buffer.take_defuns(revision, defuns.clone()));
    let editor = Editor::with_buffer(buffer);
    let tests = editor.named_tests(editor.window().buffer()).unwrap();
    (tests.into_iter())
        .map(|test| [test.modules, vec![test.name]].concat().join("::"))
        .collect()
}

#[test]
fn a_rust_test_is_a_function_that_an_attribute_says_is_one() {
    let text = "#[test]\nfn plain() {}\n\
                #[tokio::test(flavor = \"multi_thread\")]\nasync fn scoped() {}\n\
                /// Says.\n#[should_panic]\n#[test]\n/// More.\n// And.\n#[ignore = \"slow\"]\npub fn between() {}\n\
                #[cfg(all(test, unix))]\nmod tests {\n    #[test] fn inside() {}\n    fn helper() {}\n}\n\
                #[cfg(windows)]\n#[test]\nfn elsewhere() {}\n\
                #[test_case(1)]\nfn a_case() {}\n#[rstest]\nfn another() {}\n#[cfg(test)]\nfn for_tests() {}\n\
                #[test]\nstruct No;\nfn after() {}\n\
                // #[test]\nfn commented() {}\nconst S: &str = \"#[test] fn no() {}\";\n\
                made! { #[test] fn by_a_macro() {} }\n";
    let document = highlighted(Language::Rust, text);
    let found = ["plain", "scoped", "between", "tests::inside", "elsewhere"];
    assert_eq!(tests(&document), found);
    // The definitions are what they were, a test's too.
    let kinds: Vec<_> = (document.defuns().iter())
        .filter(|defun| text[defun.name.clone()] == *"plain")
        .map(|defun| (defun.kind, &text[defun.range.clone()]))
        .collect();
    assert_eq!(kinds, [(DefunKind::Function, "fn plain() {}")]);
}

#[test]
fn a_go_test_is_one_by_the_rule_of_its_testing_package() {
    let text = "package a\n\
                func TestAdd(t *testing.T) {}\nfunc Test(t *testing.T) {}\nfunc Test_x(t *testing.T) {}\n\
                func TestÄ(t *testing.T) {}\nfunc FuzzIt(f *testing.F) {}\n\
                func Example() {}\nfunc ExampleAdd_more() {}\n\
                func Testify(t *testing.T) {}\nfunc Testä(t *testing.T) {}\nfunc TestMain(m *testing.M) {}\n\
                func TestTwo(t *testing.T, n int) {}\nfunc TestNone() {}\nfunc BenchmarkAdd(b *testing.B) {}\n\
                func Examples() {}\nfunc ExampleArg(n int) {}\n\
                func (s *S) TestMethod(t *testing.T) {}\nfunc helper(t *testing.T) {}\n";
    let found = [
        "TestAdd",
        "Test",
        "Test_x",
        "TestÄ",
        "FuzzIt",
        "Example",
        "ExampleAdd_more",
    ];
    assert_eq!(tests(&highlighted(Language::Go, text)), found);
}

/// Puts `put` in place of `find` in `document`, and highlights that.
fn after(document: &mut Document, find: &str, put: &str) {
    let start = document.text.to_string().find(find).unwrap();
    edit(document, start, find.len(), put);
}

#[test]
fn an_edit_of_the_attribute_alone_changes_whether_a_function_is_a_test() {
    let text = "#[test]\n#[ignore]\nfn one() {}\n\nfn two() {}\n";
    let mut document = highlighted(Language::Rust, text);
    assert_eq!(tests(&document), ["one"]);
    after(&mut document, "test", "tess");
    assert_eq!(tests(&document), [""; 0]);
    after(&mut document, "tess", "test");
    after(&mut document, "\nfn two", "#[test]\nfn two");
    assert_eq!(tests(&document), ["one", "two"]);
    // One put in between is the test then, and the other none.
    after(&mut document, "fn one", "fn new() {}\nfn one");
    assert_eq!(tests(&document), ["new", "two"]);
}

/// Attributes and comments without end before a function, as in a macro's output, cost the text
/// none of its definitions.
#[test]
fn a_long_run_of_attributes_is_read_within_the_limits() {
    let run = "#[test]\n#[allow(unused)]\n/// Says.\n".repeat(4_000);
    let text = format!("fn first() {{}}\n{run}fn last() {{}}\n");
    let started = Instant::now();
    let document = highlighted(Language::Rust, &text);
    assert_eq!(document.defuns().iter().count(), 2);
    assert_eq!(tests(&document), ["last"]);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
