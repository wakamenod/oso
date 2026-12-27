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

mod java;
mod kotlin;
mod kotlin_previews;
mod php;
mod swift_previews;
mod top_level;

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

/// C's functions, as defined, a pointer's too, and its types with a body (ADR 0192); a
/// prototype, a type only named, and a typedef's nameless struct are none.
#[test]
fn c_functions_and_types() {
    let text = "struct Point { int x; };\n\
                typedef struct { int y; } Pair;\n\
                union U { int a; };\n\
                enum Color { RED };\n\
                static int *make(void) { return 0; }\n\
                int main(void) { struct Point p; enum Color c; return 0; }\n\
                int proto(void);\n";
    for language in [Language::C, Language::Cpp] {
        let document = highlighted(language, text);
        assert_eq!(
            named(&document),
            of(&[
                (Type, "Point"),
                (Type, "Pair"),
                (Type, "U"),
                (Type, "Color"),
                (Function, "make"),
                (Function, "main"),
            ]),
            "{language:?}"
        );
        assert!(
            defuns(&document)[1].2.starts_with("typedef"),
            "{language:?}"
        );
        assert!(
            defuns(&document)[4].2.starts_with("static int"),
            "{language:?}"
        );
    }
}

/// C++'s namespaces are modules, its classes types, and a function defined in a class or by a
/// qualified name a method, named in full, a destructor's and an operator's too (ADR 0192).
#[test]
fn cpp_namespaces_classes_and_methods() {
    let text = "namespace app {\n\
                class Box {\n\
                public:\n\
                \x20   int get() const { return 1; }\n\
                \x20   ~Box() {}\n\
                };\n\
                struct S { void f(); };\n\
                enum class E { A };\n\
                }\n\
                void app::Box::run() {}\n\
                bool Box::operator==(const Box &o) const { return true; }\n\
                int &ref() { static int x; return x; }\n\
                template <typename T> T id(T t) { return t; }\n\
                namespace a::b { int c; }\n";
    let document = highlighted(Language::Cpp, text);
    assert_eq!(
        named(&document),
        of(&[
            (Module, "app"),
            (Type, "Box"),
            (Method, "get"),
            (Method, "~Box"),
            (Type, "S"),
            (Type, "E"),
            (Method, "app::Box::run"),
            (Method, "Box::operator=="),
            (Function, "ref"),
            (Function, "id"),
            (Module, "a::b"),
        ])
    );
    assert!(defuns(&document)[6].2.starts_with("void app::"));
}

/// Ruby's methods, `def self.x` among them, classes and modules nest; of `A::B` the name is
/// `B`, and a `class << self` is no defun of its own (ADR 0192).
#[test]
fn ruby_modules_classes_and_methods() {
    let text = "module Shop\n  class Cart < Base\n    def initialize; end\n\n    \
                def self.build = new\n\n    class << self\n      def make; end\n    end\n  \
                end\nend\n\nclass Shop::Item\nend\n\ndef main\nend\n";
    let document = highlighted(Language::Ruby, text);
    assert_eq!(
        named(&document),
        of(&[
            (Module, "Shop"),
            (Type, "Cart"),
            (Method, "initialize"),
            (Method, "build"),
            (Method, "make"),
            (Type, "Item"),
            (Method, "main"),
        ])
    );
    assert!(defuns(&document)[1].2.starts_with("class Cart"));
    assert!(defuns(&document)[3].2.starts_with("def self.bui"));
}

/// Bash's functions, in both forms, nested too, and with a subshell or a test for a body; a
/// variable's or an alias's line is none (ADR 0192).
#[test]
fn bash_functions() {
    let text = "#!/bin/bash\nx=1\nalias ll='ls -l'\n\
                build() {\n  inner() { :; }\n  inner\n}\n\
                function clean {\n  rm -f out\n}\n\
                function with_parens() ( cd /tmp )\n\
                is_set() [[ -n $x ]]\n";
    let document = highlighted(Language::Bash, text);
    assert_eq!(
        named(&document),
        of(&[
            (Function, "build"),
            (Function, "inner"),
            (Function, "clean"),
            (Function, "with_parens"),
            (Function, "is_set"),
        ])
    );
    let (_, _, head) = &defuns(&document)[0];
    assert_eq!(head, "build() {\n  ");
    let (_, _, head) = &defuns(&document)[2];
    assert!(head.starts_with("function cle"), "{head:?}");
}

/// Emacs Lisp's definitions at the top level, functions, macros and variables, by the grammar's
/// forms and by the common definers; a form inside another, and a call, is none (ADR 0228).
#[test]
fn emacs_lisp_definitions() {
    let text = ";;; init.el\n\
                (defvar my-count 0)\n\
                (defconst my-max 9)\n\
                (defcustom my-name \"x\" \"Doc.\" :type 'string)\n\
                (defun my/greet (name)\n  (defvar inner)\n  (message name))\n\
                (defmacro my-with (x) x)\n\
                (cl-defun keyed (&key a) a)\n\
                (define-minor-mode my-mode \"Doc.\")\n\
                (cl-defstruct point x y)\n\
                (use-package vertico :ensure t)\n\
                (setq a 1)\n";
    let document = highlighted(Language::Elisp, text);
    assert_eq!(
        named(&document),
        of(&[
            (Constant, "my-count"),
            (Constant, "my-max"),
            (Constant, "my-name"),
            (Function, "my/greet"),
            (Macro, "my-with"),
            (Function, "keyed"),
            (Function, "my-mode"),
            (Type, "point"),
        ])
    );
    let (_, _, head) = &defuns(&document)[3];
    assert!(head.starts_with("(defun my/gr"), "{head:?}");
}

/// Lua's functions, declared or assigned, local and in a table, and methods after `:`; a call
/// is none (ADR 0228).
#[test]
fn lua_functions() {
    let text = "local M = {}\n\
                local function helper(a) return a end\n\
                function M.run(opts)\n  print(opts)\nend\n\
                function M:stop() end\n\
                M.go = function() end\n\
                local later = function() end\n\
                return { make = function() end, n = 1 }\n";
    let document = highlighted(Language::Lua, text);
    assert_eq!(
        named(&document),
        of(&[
            (Function, "helper"),
            (Function, "run"),
            (Method, "stop"),
            (Function, "go"),
            (Function, "later"),
            (Function, "make"),
        ])
    );
    let (_, _, head) = &defuns(&document)[0];
    assert!(head.starts_with("local functi"), "{head:?}");
}

/// Those the lines miss too (ADR 0343, step 1): `=>` bodies, a body on the head's line, a head
/// over several lines, an annotation on the same line and a record as the return type.
#[test]
fn dart_types_members_and_functions() {
    let text = "class A {\n  final int x;\n  const A(this.x);\n  A.zero() : x = 0;\n  \
                A.one(int y) : x = y {}\n  A() {}\n  \
                factory A.of(int x) => A(x);\n  const factory A.to() = B.new;\n  A.new();\n  \
                const A.big();\n  \
                int get y => 1;\n  set y(int v) {}\n  void m() {}\n  void abs();\n  \
                (int, int) rec() => (1, 2);\n  @a int same() => 1;\n  \
                Future<void> long(\n    int a,\n  ) async {\n    int inner() => 1;\n  }\n  \
                bool operator ==(Object o) => true;\n  int operator [](int i) => i;\n}\n\
                class Alias = A with M;\n\
                mixin M {}\nenum E { a; void z() {} }\n\
                extension Ext on int {}\nextension on List<int> {}\n\
                extension type Id(int id) {}\n\
                typedef F = void Function(int);\ntypedef int Old(int a);\n\
                int f() => 1;\nget g => 2;\nset h(v) {}\nexternal int e();\n\
                final top = () {};\nvoid main() {}\n";
    let document = highlighted(Language::Dart, text);
    assert_eq!(
        named(&document),
        of(&[
            (Type, "A"),
            (Method, "A"),
            (Method, "A.zero"),
            (Method, "A.one"),
            (Method, "A"),
            (Method, "A.of"),
            (Method, "A.to"),
            (Method, "A.new"),
            (Method, "A.big"),
            (Method, "y"),
            (Method, "y"),
            (Method, "m"),
            (Method, "abs"),
            (Method, "rec"),
            (Method, "same"),
            (Method, "long"),
            (Function, "inner"),
            (Method, "=="),
            (Method, "[]"),
            (Type, "Alias"),
            (Type, "M"),
            (Type, "E"),
            (Method, "z"),
            (Implementation, "Ext"),
            (Implementation, "List<int>"),
            (Type, "Id"),
            (Type, "F"),
            (Type, "Old"),
            (Function, "f"),
            (Function, "g"),
            (Function, "h"),
            (Function, "e"),
            (Function, "main"),
        ])
    );
}

/// A definition starts on the line its head is on, as one found by its line does, though its
/// annotations are in its node.
#[test]
fn a_dart_definition_starts_after_its_annotations() {
    let text = "@immutable\n@A(1) // c\nclass B {\n  /// Doc.\n  @override\n  int f() => 1;\n  \
                @a external void g();\n}\n@a void h() {}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::Dart, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(
        heads,
        [
            "class B {\n  ",
            "int f() => 1",
            "external voi",
            "void h() {}"
        ]
    );
}

/// Those the lines miss too (ADR 0346): initializers, subscripts, computed properties, actors,
/// operators, macros, and a protocol's requirements. A stored property is no definition.
#[test]
fn swift_types_members_and_functions() {
    let text = "struct S<T> {\n  let a = 1\n  var b: Int { 2 }\n  var c = 3 { didSet {} }\n  \
                init?(x: Int) {}\n  subscript(i: Int) -> Int { i }\n  \
                static func + (l: S, r: S) -> S { l }\n  \
                func f(\n    _ a: Int\n  ) async throws -> [Int] {\n    func g() {}\n  }\n}\n\
                final class C { deinit {}; class func h() {} }\nactor A {}\n\
                enum E { case a, b(Int); var d: Int { 1 }; func i() {} }\n\
                protocol P { associatedtype Q; var e: Int { get }; func j(); init(); }\n\
                extension S.T: P {}\nextension [Int] {}\ntypealias F = Int\n\
                macro m() = #externalMacro(module: \"M\", type: \"T\")\n\
                let top = 1\nfunc k() {}\n";
    let document = highlighted(Language::Swift, text);
    assert_eq!(
        named(&document),
        of(&[
            (Type, "S"),
            (Method, "b"),
            (Method, "init"),
            (Method, "subscript"),
            (Method, "+"),
            (Method, "f"),
            (Function, "g"),
            (Type, "C"),
            (Method, "deinit"),
            (Method, "h"),
            (Type, "A"),
            (Type, "E"),
            (Method, "d"),
            (Method, "i"),
            (Interface, "P"),
            (Method, "j"),
            (Method, "init"),
            (Implementation, "S.T"),
            (Implementation, "[Int]"),
            (Type, "F"),
            (Macro, "m"),
            (Function, "k"),
        ])
    );
}

/// As Dart's: a definition starts on the line its head is on, past the attributes in its node,
/// with modifiers after them or none.
#[test]
fn a_swift_definition_starts_after_its_attributes() {
    let text = "@MainActor\n@A(1) // c\npublic final class B {\n  /// Doc.\n  @objc\n  \
                func f() {}\n  @a private func g() {}\n  override func h() {}\n}\n@a func i() {}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::Swift, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(
        heads,
        [
            "public final",
            "func f() {}",
            "private func",
            "override fun",
            "func i() {}"
        ]
    );
}

/// Decorators are outside a definition's node, so it starts on the line its head is on.
#[test]
fn python_classes_methods_and_functions() {
    let text = "@a\n@b(\n    c=1,\n)\nclass D(E):\n    x = 1\n    def f(self): pass\n    \
                @g\n    async def h(\n        self,\n    ) -> int:\n        def i(): pass\n        \
                return 1\n    class J: pass\n    if x:\n        def k(self): pass\n\
                @l\ndef m():\n    pass\nn = lambda: 1\n";
    let document = highlighted(Language::Python, text);
    assert_eq!(
        named(&document),
        of(&[
            (Type, "D"),
            (Method, "f"),
            (Method, "h"),
            (Function, "i"),
            (Type, "J"),
            (Function, "k"),
            (Function, "m"),
        ])
    );
    let heads: Vec<String> = defuns(&document)
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(heads[0], "class D(E):\n");
    assert_eq!(heads[2], "async def h(");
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
pub(super) fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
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
