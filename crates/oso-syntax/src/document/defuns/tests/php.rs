//! Tests of the defuns PHP's definitions query finds (ADR 0366).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Function, Interface, Method, Type};

use super::{defuns, highlighted, named, of};
use crate::language::Language;

/// Types, their methods and functions, in a page too: not a namespace, a constant or a closure.
#[test]
fn php_types_and_members() {
    let text = "<p><?php\nnamespace A;\nconst B = 1;\nabstract class C {\n  const D = 1;\n  \
                public function __construct(private int $e) {}\n  abstract function f();\n}\n\
                interface G { function h(); }\ntrait I { static function j() {} }\n\
                enum K: int { case L = 1; function m() {} }\n\
                function n() { $o = function () {}; function p() {} }\n?></p>\n\
                <?php if ($q): function r() {} endif ?>\n";
    assert_eq!(
        named(&highlighted(Language::Php, text)),
        of(&[
            (Type, "C"),
            (Method, "__construct"),
            (Method, "f"),
            (Interface, "G"),
            (Method, "h"),
            (Type, "I"),
            (Method, "j"),
            (Type, "K"),
            (Method, "m"),
            (Function, "n"),
            (Function, "p"),
            (Function, "r"),
        ])
    );
}

/// Attributes stand before a definition, as other languages' annotations do.
#[test]
fn a_php_definition_starts_after_its_attributes() {
    let text = "<?php\n#[A]\n#[B(1)] // c\nfinal class C {\n  #[D]\n  public function e() {}\n}\n\
                #[F]\nfunction g() {}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::Php, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(heads, ["final class ", "public funct", "function g()"]);
}
