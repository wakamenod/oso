//! Tests of the defuns Java's definitions query finds (ADR 0356).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Function, Interface, Method, Type};

use super::{defuns, highlighted, named, of};
use crate::language::Language;

/// Those the lines miss too (ADR 0356): methods with no body or a head over several lines, compact
/// constructors, an annotation's elements, a body on the same line, and one outside every type.
#[test]
fn java_types_and_members() {
    let text = "class A {\n  int x = 1;\n  static {}\n  A() {}\n  <T> A(\n    T b\n  ) {}\n  \
                abstract int f();\n  @B public int g() { class L {} return 1; }\n  \
                void h() { new C() { void i() {} }; }\n}\n\
                interface I { default void j() {} void k(); }\n\
                enum E { P { void l() {} }, Q; void m() {} }\n\
                record R(int a) { R { f(); } static void n() {} }\n\
                @interface N { int o() default 1; }\n\
                void main() {}\n";
    assert_eq!(
        named(&highlighted(Language::Java, text)),
        of(&[
            (Type, "A"),
            (Method, "A"),
            (Method, "A"),
            (Method, "f"),
            (Method, "g"),
            (Type, "L"),
            (Method, "h"),
            (Method, "i"),
            (Interface, "I"),
            (Method, "j"),
            (Method, "k"),
            (Type, "E"),
            (Method, "l"),
            (Method, "m"),
            (Type, "R"),
            (Method, "R"),
            (Method, "n"),
            (Interface, "N"),
            (Method, "o"),
            (Function, "main"),
        ])
    );
}

/// As Dart's, though Java's annotations are among its modifiers: one after `public` stays.
#[test]
fn a_java_definition_starts_after_its_annotations() {
    let text = "@A\n@B(1) // c\npublic class C {\n  /** Doc. */\n  @Override\n  int f() { }\n  \
                @a.D public @E void g();\n  public @E void h() {}\n}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::Java, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(
        heads,
        [
            "public class",
            "int f() { }",
            "public @E vo",
            "public @E vo"
        ]
    );
}
