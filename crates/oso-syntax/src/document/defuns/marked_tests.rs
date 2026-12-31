//! Tests of the tests that the definitions queries mark (ADR 0361).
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
    tests_in(document, Mode::Rust)
}

/// The same in a buffer of `mode`, where that matters.
fn tests_in(document: &Document, mode: Mode) -> Vec<String> {
    let text = document.text.to_string();
    let defuns = document.defuns();
    let marks = [DefunKind::Test, DefunKind::Case, DefunKind::Suite];
    assert!((defuns.iter()).all(|defun| !marks.contains(&defun.kind)));
    let mut buffer = Buffer::from_text("a", &text);
    buffer.set_mode(mode);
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

/// XCTest's are methods of a class or an extension by their names, Swift Testing's what `@Test` is on.
#[test]
fn a_swift_test_is_one_of_either_library() {
    let text = "import Testing\nimport XCTest\n\
                @Test func free() {}\n@Test(\"a title\", .tags(.x)) func titled() async throws {}\n\
                @MainActor @Test\npublic func marked() {}\n@Testing.Test func whole() {}\n\
                @Test func `a raw name`() {}\nfunc testNothing() {}\n@Tested func no() {}\n\
                final class OldTests: XCTestCase {\n  func testAdds() {}\n  func testWaits() async throws {}\n\
                \x20 override func setUp() {}\n  func testHelper(_ n: Int) {}\n  func helper() { func testIn() {} }\n\
                \x20 static func attest() {}\n}\n\
                class Plain {\n  func testNo() {}\n}\n\
                extension OldTests {\n  func testMore() {}\n  private func aHelper() {}\n}\n\
                @Suite struct NewTests {\n  @Test func adds() {}\n  @Test(arguments: [1, 2]) func each(_ n: Int) {}\n\
                \x20 func testNo() {}\n  struct Inner {\n    @Test func deep() {}\n  }\n}\n\
                extension NewTests.Inner {\n  @Test func deeper() {}\n}\n\
                // @Test func commented() {}\nlet s = \"@Test func text() {}\"\n";
    let document = highlighted(Language::Swift, text);
    let found = [
        "free",
        "titled",
        "marked",
        "whole",
        "`a raw name`",
        "OldTests::testAdds",
        "OldTests::testWaits",
        "OldTests::testMore",
        "NewTests::adds",
        "NewTests::each",
        "NewTests::Inner::deep",
        "NewTests::Inner::deeper",
    ];
    assert_eq!(tests_in(&document, Mode::Swift), found);
}

/// One that an annotation says is a test, in a class and not in an interface, whose tests run by another's name.
#[test]
fn a_java_test_is_a_method_that_an_annotation_says_is_one() {
    let text = "package a.b;\nimport org.junit.jupiter.api.*;\n\
                class SumsTest {\n  @Test void adds() {}\n  /** Says. */\n  @Disabled(\"slow\")\n  @Test\n  // And.\n  public void marked() throws Exception {}\n\
                \x20 @org.junit.Test(expected = X.class) public void whole() {}\n\
                \x20 @ParameterizedTest @ValueSource(ints = {1, 2}) void each(int n) {}\n\
                \x20 @RepeatedTest(3) void again() {}\n  @TestFactory Stream<DynamicTest> made() { return null; }\n\
                \x20 @BeforeEach void setUp() {}\n  @Tested void no() {}\n  void testNo() {}\n  @Test int field;\n\
                \x20 @Nested class Inner { @Test void deep() {} }\n\
                \x20 void helper() { new Object() { @Test void never() {} }; }\n\
                \x20 // @Test void commented() {}\n  String s = \"@Test void text() {}\";\n}\n\
                interface Shared { @Test default void shared() {} }\n\
                record R(int n) { @Test void inRecord() {} }\n";
    let document = highlighted(Language::Java, text);
    let found = [
        "SumsTest::adds",
        "SumsTest::marked",
        "SumsTest::whole",
        "SumsTest::each",
        "SumsTest::again",
        "SumsTest::made",
        "SumsTest::Inner::deep",
        "R::inRecord",
    ];
    assert_eq!(tests_in(&document, Mode::Java), found);
}

#[test]
fn a_kotlin_test_is_a_function_of_a_class_that_an_annotation_says_is_one() {
    let text = "package a.b\nimport kotlin.test.Test\n\
                class SumsTest {\n  @Test fun adds() {}\n  @Test\n  fun `adds two`() = check(true)\n\
                \x20 /** Says. */\n  @Ignore(\"slow\") @Test\n  // And.\n  internal suspend fun marked() {}\n\
                \x20 @org.junit.Test(expected = X::class) fun whole() {}\n\
                \x20 @ParameterizedTest @ValueSource(ints = [1, 2]) fun each(n: Int) {}\n\
                \x20 @[Test Slow] fun listed() {}\n  @BeforeTest fun setUp() {}\n  fun testNo() {}\n  @Test val no = 1\n\
                \x20 @Nested inner class Inner { @Test fun deep() {} }\n\
                \x20 fun helper() { @Test fun never() {} }\n  // @Test fun commented() {}\n  val s = \"@Test fun text() {}\"\n}\n\
                @Test fun top() {}\ninterface Shared { @Test fun shared() {} }\n\
                object Single { @Test fun one() {} }\n";
    let document = highlighted(Language::Kotlin, text);
    let found = [
        "SumsTest::adds",
        "SumsTest::adds two",
        "SumsTest::marked",
        "SumsTest::whole",
        "SumsTest::each",
        "SumsTest::listed",
        "SumsTest::Inner::deep",
        "Single::one",
    ];
    assert_eq!(tests_in(&document, Mode::Kotlin), found);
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

#[test]
fn a_python_test_has_its_classes_and_starts_at_its_decorators() {
    let text = "def test_top(): pass\nasync def test_waits(): pass\ndef helper(): pass\n\
                class TestA(Base):\n    def test_in(self): pass\n    def setUp(self): pass\n\
                \x20   @mark.skip(reason='x')\n    @other\n    def test_marked(self):\n        def test_no(): pass\n\
                \x20   class Inner:\n        def test_deep(self): pass\n\
                def contest(): pass\ns = 'def test_text(): pass'\n# def test_comment(): pass\n";
    let document = highlighted(Language::Python, text);
    let found = [
        "test_top",
        "test_waits",
        "TestA::test_in",
        "TestA::test_marked",
        "TestA::Inner::test_deep",
    ];
    assert_eq!(tests(&document), found);
    let at = text.find("@mark").unwrap();
    assert!((document.defuns().marks()).any(|mark| mark.range.start == at));
}

/// A test whose name only running tells is one with no name, never left out.
#[test]
fn a_ruby_test_is_a_method_or_a_call_with_a_block() {
    let text = "class ATest < Minitest::Test\n  def test_ok; end\n  def testing; end\n  test \"with words\" do\n  end\n  \
                test NAME do\n  end\nend\nRSpec.describe Shop::Sum do\n  it \"adds\" do\n  end\n  it 'isn\\'t' do\n  end\n  \
                context \"when #{odd}\" do\n    specify { is_expected }\n    it(\"each #{n}\") { }\n  end\n  \
                it \"is later\"\n  page.it(\"no\") { }\nend\ntest \"no block\"\n";
    let found = [
        "ATest::test_ok",
        "with words",
        "",
        "Shop::Sum::adds",
        "Shop::Sum::isn't",
        "Shop::Sum::::",
        "Shop::Sum::::",
    ];
    assert_eq!(tests(&highlighted(Language::Ruby, text)), found);
}

const SPEC: &str = "test('adds', () => {});\ntest(\"it\\'s\", async function () {});\n\
    describe('outer', () => {\n  describe(`inner`, () => { it('deep', () => {}); });\n  \
    it.only('alone', () => {});\n  it(`n ${n}`, () => {});\n  it(name, () => {});\n  \
    it.each([1, 2])('is %i', (n) => {});\n  it.each`a | b`('is $a', () => {});\n  it('named', run);\n});\n\
    describe.each([1])('of %i', () => { test.skip('x', () => {}); });\n\
    it('last', { skip: true }, () => {});\n\
    it.todo('later');\ntest('no function');\n/a/.test('b', c);\npage.test('c', () => {});\ntesting('d', () => {});\n";

#[test]
fn a_test_of_javascript_and_typescript_is_a_call_with_its_suites() {
    let found = [
        "adds",
        "it's",
        "outer::inner::deep",
        "outer::alone",
        "outer::",
        "outer::",
        "outer::",
        "outer::",
        "outer::named",
        "::x",
        "last",
    ];
    for language in [Language::JavaScript, Language::TypeScript, Language::Tsx] {
        assert_eq!(tests(&highlighted(language, SPEC)), found, "{language:?}");
    }
    // Typed as a text comes in, and one that an edit makes or unmakes.
    let mut document = highlighted(
        Language::TypeScript,
        "describe('a', () => {\n  it('b', () => {});\n});\n",
    );
    after(&mut document, "it(", "its(");
    assert_eq!(tests(&document), [""; 0]);
    after(&mut document, "its(", "it(");
    after(&mut document, "'a'", "'other'");
    assert_eq!(tests(&document), ["other::b"]);
}

const DART: &str = r##"
import 'package:test/test.dart';

void main() {
  setUp(() {});
  test('adds', () {});
  test("it\'s $1", () async {
    test('inside', () {});
  }, skip: true);
  group('outer', () {
    group("inner's", () {
      testWidgets('deep', (tester) async {
        await tester.tap(find.text('no'));
      });
    });
    test('of a line that goes on '
        'in another', () => expect(1, 1));
    test(r'^a\d$', timeout: long, () {});
    test("""three 'quotes'""", run);
    test('$name', () {});
    test("n ${n + 1}", () {});
    test('a' 'b $c', () {});
    test('costs \$5', () {});
    test('a\nb', () {});
    test("""
on a line of its own""", () {});
    test(name, () {});
    test('a' + b, () {});
  });
  group(Shop, () {
    test('sums', () {});
  });
  for (final n in [1, 2]) test('$n', () {});
  // test('commented', () {});
  final text = "test('no', () {});";
  page.test('c', () {});
  tester('d', () {});
  test('no function');
}
"##;

/// A name that oso does not read, as one with code in it, is one with no name, never a wrong one.
#[test]
fn a_dart_test_is_a_call_with_its_groups_and_a_name_that_is_read_right_or_not_at_all() {
    let found = [
        "adds",
        "it's $1",
        "inside",
        "outer::inner's::deep",
        "outer::of a line that goes on in another",
        r"outer::^a\d$",
        "outer::three 'quotes'",
        "outer::",
        "outer::",
        "outer::",
        "outer::costs $5",
        "outer::",
        "outer::",
        "outer::",
        "outer::",
        "::sums",
        "",
    ];
    let mut document = highlighted(Language::Dart, DART);
    assert_eq!(tests(&document), found);
    let defuns: Vec<_> = (document.defuns().iter())
        .map(|defun| &DART[defun.name.clone()])
        .collect();
    assert_eq!(defuns, ["main"]);
    // An edit puts code in a name, and takes it out.
    after(&mut document, "'sums'", "'sums $n'");
    assert_eq!(tests(&document)[15], "::");
    after(&mut document, "'sums $n'", "'adds'");
    assert_eq!(tests(&document)[15], "::adds");
}

/// A string of very many parts costs each piece of the text it is in a look at a few of them.
#[test]
fn a_dart_string_without_end_is_no_name_and_is_not_read_through() {
    let long = r"\$ ".repeat(10_000);
    let many = "'a' ".repeat(2_000);
    let text = format!(
        "void main() {{\n  test('{long}', () {{}});\n  test({many}, () {{}});\n  test('b', () {{}});\n}}\n"
    );
    let started = Instant::now();
    assert_eq!(tests(&highlighted(Language::Dart, &text)), ["", "", "b"]);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// As a generated file may hold them: read within the limits, each once.
#[test]
fn many_tests_in_one_suite_are_all_read() {
    let calls: String = (0..3_000)
        .map(|n| format!("  it('t{n}', () => {{ f({n}); }});\n"))
        .collect();
    let started = Instant::now();
    let document = highlighted(
        Language::JavaScript,
        &format!("describe('all', () => {{\n{calls}}});\n"),
    );
    assert_eq!(tests(&document).len(), 3_000);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// hspec's and tasty's, after `$` or beside what they run, and by an import's name.
const HASKELL: &str = r#"module A where

spec :: Spec
spec = do
  describe "add" $ do
    it "adds two" $ add 1 2 `shouldBe` 3
    it "is \"quoted\"" (add 1 2 `shouldBe` 3)
    before_ start $ it "starts" $ add 1 2
    prop "holds" $ \n -> n < add n 1
    context "deep" $ it "is one line" $ x
    it name $ x
    it ("a" <> b) $ x
  describe name $ do
    it "is in one with no name" $ x
  H.describe "halve" (H.it "halves" x)
  item "no" $ x
  it "waits for what it runs"

tests = testGroup "All"
  [ testCase "one" $ x @?= 1
  , testGroup "more" [testProperty "two" p, testCase "three" (y)]
  ]
"#;

#[test]
fn a_haskell_test_is_a_call_with_the_calls_around_it() {
    let mut document = highlighted(Language::Haskell, HASKELL);
    let in_haskell = |document: &Document| tests_in(document, Mode::Haskell);
    let found = [
        "add::adds two",
        "add::is \"quoted\"",
        "add::starts",
        "add::holds",
        "add::deep::is one line",
        "add::",
        "add::",
        "::is in one with no name",
        "halve::halves",
        "All::one",
        "All::more::two",
        "All::more::three",
    ];
    assert_eq!(in_haskell(&document), found);
    let defuns: Vec<_> = (document.defuns().iter())
        .map(|defun| &HASKELL[defun.name.clone()])
        .collect();
    assert_eq!(defuns, ["spec", "tests"]);
    // An edit of a group's name is in the names of its tests.
    after(&mut document, "\"halve\"", "\"half\"");
    assert_eq!(in_haskell(&document)[8], "half::halves");
}

/// A literate file has the same tests, with prose among them (ADR 0375).
#[test]
fn a_literate_files_tests_are_haskells() {
    let marked: String = (HASKELL.lines())
        .map(|line| match line {
            "" => "\nSome \"prose.\n\n".to_owned(),
            line => format!("> {line}\n"),
        })
        .collect();
    let literate = marked.replace(">   describe name", "\nAnd more:\n\n>   describe name");
    let plain = tests_in(&highlighted(Language::Haskell, HASKELL), Mode::Haskell);
    let document = highlighted(Language::Literate, &literate);
    assert_eq!(tests_in(&document, Mode::LiterateHaskell), plain);
}

#[test]
fn many_haskell_tests_in_one_group_are_all_read() {
    let calls: String = (0..3_000)
        .map(|n| format!("  it \"t{n}\" $ f {n}\n"))
        .collect();
    let started = Instant::now();
    let text = format!("spec = describe \"all\" $ do\n{calls}");
    let document = highlighted(Language::Haskell, &text);
    assert_eq!(tests_in(&document, Mode::Haskell).len(), 3_000);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// Of alcotest, OUnit2 and the libraries of inline tests (ADR 0361, step 10b), each with the groups around it.
#[test]
fn an_ocaml_test_is_a_call_an_operator_or_a_let_with_a_name() {
    let text = "let tests = [\n  (\"add\", [ test_case \"two\" `Quick f; Alcotest.test_case {|raw|} `Slow g ] @ more);\n  \
                \"sub\", [ A.(test_case \"deep\" `Quick h); test_case (name 1) `Quick f ];\n  (\"no\", [ 1; 2 ]) ]\n\
                let suite = \"all\" >::: [ \"one\" >:: f; \"in\" >::: [ \"two\" >:: g ]; label >:: h ]\n\
                let%test \"adds\" = 1 = 1\nlet%test_unit _ = ()\nlet%expect_test \"says\" = p (); [%expect {| a |}]\n\
                let%test_module \"group\" = (module struct\n  let%test \"inner\" = true\nend)\n\
                let%bind x = y in\nx\nlet test_case = 1\n(* test_case \"no\" `Quick f *)\n";
    let mut document = highlighted(Language::Ocaml, text);
    let found = [
        "add::two",
        "add::raw",
        "sub::deep",
        "sub::",
        "all::one",
        "all::in::two",
        "all::",
        "adds",
        "",
        "says",
        "group::inner",
    ];
    assert_eq!(tests_in(&document, Mode::Ocaml), found);
    // The definitions are those of a file with no tests.
    let names: Vec<_> = (document.defuns().iter())
        .map(|defun| &text[defun.name.clone()])
        .collect();
    assert!(names.starts_with(&["tests", "suite"]) && names.ends_with(&["test_case"]));
    after(&mut document, "\"all\"", "\"every\"");
    assert_eq!(tests_in(&document, Mode::Ocaml)[4], "every::one");
}
