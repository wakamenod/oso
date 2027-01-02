//! Tests of what a document declares at a place: each language's interface methods, what looks
//! like one and is not, and Rust's test modules.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;

use super::super::tests::LONG;
use super::super::{Document, Parsed, wall};
use crate::language::Language;

fn parsed(language: Language, text: &str) -> Document {
    let mut document = Document::new(language, Rope::from(text));
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    document
}

/// `text` without its marks, and where each `¦` stood.
fn marked(text: &str) -> (String, Vec<usize>) {
    let mut places = Vec::new();
    let mut plain = String::new();
    for part in text.split_inclusive('¦') {
        plain.push_str(part.trim_end_matches('¦'));
        if part.ends_with('¦') {
            places.push(plain.len());
        }
    }
    (plain, places)
}

/// Whether each `¦` of `text` stands at an interface's method with no body.
fn only(language: Language, text: &str) -> Vec<bool> {
    let (plain, places) = marked(text);
    let document = parsed(language, &plain);
    let found: Vec<bool> = (places.iter())
        .map(|&place| document.declares_only(place))
        .collect();
    // The cheap look never says no where the tree says yes.
    if found.contains(&true) {
        assert!(language.may_declare_only(&plain));
    }
    found
}

#[test]
fn go_s_interface_methods() {
    let text = "package p\ntype ¦S interface {\n\t¦Get(¦key string) string\n\tio.¦Closer\n}\n\
                type G interface{ ¦One() }\ntype d struct{ ¦f func() }\n\
                func (d) ¦Get(k string) string { return k }\nfunc ¦free() {}\n";
    assert_eq!(
        only(Language::Go, text),
        [false, true, false, false, true, false, false, false]
    );
}

#[test]
fn rust_s_trait_methods_with_no_body() {
    let text = "trait ¦S {\n    fn ¦get(&self, ¦k: u8);\n    fn ¦dflt(&self) {}\n    const ¦N: u8;\n}\n\
                impl S for D { fn ¦get(&self, k: u8) {} }\nextern \"C\" { fn ¦puts(); }\nfn ¦f() {}\n";
    assert_eq!(
        only(Language::Rust, text),
        [false, true, false, false, false, false, false, false]
    );
}

#[test]
fn java_s_interface_and_abstract_methods() {
    let text = "interface ¦S {\n  String ¦get(String ¦k);\n  @Deprecated <T> T ¦of(T t);\n  \
                default int ¦size() { return 0; }\n}\n\
                abstract class B {\n  protected abstract void ¦run();\n  native void ¦fast();\n  \
                void ¦stop() {}\n}\n";
    assert_eq!(
        only(Language::Java, text),
        [false, true, false, true, false, true, false, false]
    );
}

#[test]
fn csharp_s_interface_and_abstract_methods() {
    let text = "interface ¦S {\n  string ¦Get(string k);\n  [Obsolete] T ¦Of<T>(T t);\n  \
                int ¦Size() => 0;\n}\n\
                abstract class ¦B {\n  protected abstract void ¦Run();\n  extern void ¦Fast();\n  \
                void ¦Stop() {}\n}\n";
    assert_eq!(
        only(Language::CSharp, text),
        [false, true, true, false, false, true, false, false]
    );
}

#[test]
fn kotlin_s_interface_and_abstract_functions() {
    let text = "interface ¦S {\n    fun ¦get(¦k: String): String\n    fun ¦size(): Int = 0\n    \
                fun ¦all() { }\n}\nabstract class B {\n    abstract fun ¦run()\n    fun ¦stop() {}\n}\n\
                expect fun ¦now(): Long\n";
    assert_eq!(
        only(Language::Kotlin, text),
        [false, true, false, false, false, true, false, false]
    );
}

#[test]
fn php_s_interface_and_abstract_methods() {
    let text = "<?php\ninterface ¦S {\n  public function ¦get(string $¦k): string;\n}\n\
                abstract class B {\n  abstract protected function ¦run();\n  function ¦stop() {}\n}\n\
                trait T { abstract function ¦go(); }\n";
    assert_eq!(
        only(Language::Php, text),
        [false, true, false, true, false, true]
    );
}

#[test]
fn typescript_s_interface_members_that_are_called() {
    let text = "interface ¦S {\n  ¦get(¦k: string): string;\n  ¦go: (k: string) => void;\n  ¦size: number;\n}\n\
                type T = { ¦run(): void };\n\
                abstract class B {\n  abstract ¦stop(): void;\n  ¦go(): void {}\n}\n";
    let expected = [false, true, false, true, false, true, true, false];
    assert_eq!(only(Language::TypeScript, text), expected);
    assert_eq!(only(Language::Tsx, text), expected);
}

#[test]
fn swift_s_protocol_functions() {
    let text = "protocol ¦S {\n    func ¦get(_ ¦k: Int) -> Int\n    var ¦n: Int { get }\n}\n\
                extension S {\n    func ¦get(_ k: Int) -> Int { 1 }\n}\nfunc ¦f() {}\n";
    assert_eq!(
        only(Language::Swift, text),
        [false, true, false, false, false, false]
    );
}

#[test]
fn cpp_s_pure_virtual_methods() {
    let text = "struct ¦S {\n  virtual int ¦get(int ¦k) = 0;\n  virtual int *¦at() const = 0;\n  \
                virtual int &¦ref() = 0;\n  virtual int ¦size() { return 0; }\n  virtual int ¦far();\n  \
                int ¦n = 0;\n};\nint ¦f() { return 0; }\n";
    assert_eq!(
        only(Language::Cpp, text),
        [false, true, false, true, true, false, false, false, false]
    );
}

#[test]
fn other_languages_and_a_text_not_parsed_declare_none() {
    assert!(!Language::Python.has_interfaces());
    assert!(!Language::Python.may_declare_only("interface"));
    let text = "type S interface { Get() }\n";
    let document = Document::new(Language::Go, Rope::from(text));
    assert!(!document.declares_only(19), "before a parse");
    let document = parsed(Language::Go, text);
    assert!(document.declares_only(19));
    assert!(!document.declares_only(text.len()));
    assert!(!document.declares_only(text.len() + 9), "past the end");
}

#[test]
fn a_place_in_rust_s_test_module() {
    let (text, places) = marked(
        "fn ¦a() {}\n#[cfg(test)]\n// Why.\n#[allow(dead_code)]\nmod tests {\n    mod deep { fn ¦b() {} }\n}\n\
         #[cfg(unix)]\nmod unix { fn ¦c() {} }\n",
    );
    let document = parsed(Language::Rust, &text);
    let found: Vec<bool> = (places.iter())
        .map(|&place| document.in_test_module(place))
        .collect();
    assert_eq!(found, [false, true, false]);
}
