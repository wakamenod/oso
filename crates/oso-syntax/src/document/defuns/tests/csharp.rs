//! Tests of the defuns C#'s definitions query finds (ADR 0390).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Function, Interface, Method, Module, Type, Variable};

use super::{defuns, highlighted, named, of};
use crate::language::Language;

/// Those the lines miss too: members with no modifier, with no body, with a `=>` or with a head over several lines.
#[test]
fn csharp_types_and_members() {
    let text = "namespace N.M {\nclass A {\n  int x = 1;\n  A() {}\n  ~A() {}\n  T F<T>(\n    T b\n  ) { int G() => 1; return b; }\n  \
                public int P { get; set; }\n  string Q => \"\";\n  int this[int i] => i;\n  \
                public static A operator +(A a, A b) => a;\n  event H E { add { } remove { } }\n  event H K;\n}\n\
                interface I { void J(); }\nstruct S { }\nenum C { D }\nrecord R(int X);\ndelegate void L();\n}\n";
    assert_eq!(
        named(&highlighted(Language::CSharp, text)),
        of(&[
            (Module, "N.M"),
            (Type, "A"),
            (Method, "A"),
            (Method, "A"),
            (Method, "F"),
            (Function, "G"),
            (Variable, "P"),
            (Variable, "Q"),
            (Method, "this"),
            (Method, "+"),
            (Variable, "E"),
            (Interface, "I"),
            (Method, "J"),
            (Type, "S"),
            (Type, "C"),
            (Type, "R"),
            (Type, "L"),
        ])
    );
}

#[test]
fn a_csharp_definition_starts_after_its_attributes() {
    let text = "[A]\n[B(1)] // c\npublic class C {\n  /// Doc.\n  [D, E]\n  int F() { }\n}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::CSharp, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(heads, ["public class", "int F() { }"]);
}
