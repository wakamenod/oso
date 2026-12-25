//! Tests of the defuns that count only directly in the file: Kotlin's, Java's, Swift's and Emacs
//! Lisp's (ADR 0111, "Amendment (2026-12-26)").
//!
//! Must not depend on: the worker; these call a document directly.

use super::{Constant, Function, Interface, Method, Type, named, of};
use crate::document::highlight_tests::highlighted;
use crate::language::Language;

#[test]
fn a_kotlin_function_is_a_methods_kind_anywhere_but_in_the_file() {
    let text = "val a = 1\n\
                fun outer() {\n    val b = 2\n    fun inner() {}\n    val c = 3\n}\n\
                fun String.ext() {}\n\
                object O {\n    val d = 4\n    fun one() { val e = 5 }\n}\n\
                class C {\n    companion object {\n        val f = 6\n        fun two() {}\n    }\n}\n\
                interface I {\n    fun three()\n}\n";
    assert_eq!(
        named(&highlighted(Language::Kotlin, text)),
        of(&[
            (Constant, "a"),
            (Function, "outer"),
            (Method, "inner"),
            (Function, "ext"),
            (Type, "O"),
            (Constant, "d"),
            (Method, "one"),
            (Type, "C"),
            (Constant, "f"),
            (Method, "two"),
            (Interface, "I"),
            (Method, "three"),
        ])
    );
}

#[test]
fn a_java_method_outside_every_type_is_a_function() {
    let text = "void main() {}\n\
                record R(int a) {\n    int b() { return a; }\n}\n\
                enum E {\n    X;\n    void c() {}\n}\n";
    assert_eq!(
        named(&highlighted(Language::Java, text)),
        of(&[
            (Function, "main"),
            (Type, "R"),
            (Method, "b"),
            (Type, "E"),
            (Method, "c"),
        ])
    );
}

#[test]
fn a_swift_function_in_a_type_is_a_method() {
    let text = "func outer() {\n    func inner() {}\n}\n\
                extension A {\n    func one() {}\n}\n\
                protocol P {\n    func two()\n}\n\
                #if DEBUG\nfunc debug() {}\n#endif\n";
    let found = named(&highlighted(Language::Swift, text));
    for (kind, name) in [
        (Function, "outer"),
        (Function, "inner"),
        (Method, "one"),
        (Method, "two"),
        (Function, "debug"),
    ] {
        let kinds: Vec<_> = found.iter().filter(|(_, found)| found == name).collect();
        assert_eq!(kinds, [&(kind, name.to_owned())]);
    }
}

#[test]
fn an_emacs_lisp_form_inside_another_is_no_defun() {
    let text = "(defun a ())\n\
                (eval-when-compile\n  (defun b ())\n  (defvar c 1)\n  (cl-defun d ()))\n\
                (progn (defmacro e ()) (defcustom f 1 \"\"))\n\
                (cl-defstruct g h)\n\
                (when t (cl-defstruct i j))\n";
    assert_eq!(
        named(&highlighted(Language::Elisp, text)),
        of(&[(Function, "a"), (Type, "g")])
    );
}
