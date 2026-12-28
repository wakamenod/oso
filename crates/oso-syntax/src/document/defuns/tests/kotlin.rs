//! Tests of the defuns Kotlin's definitions query finds (ADR 0359).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Constant, Function, Interface, Method, Type, Variable};

use super::{defuns, highlighted, named, of};
use crate::language::Language;

/// Types, objects, functions, constructors, and the properties of a file or a class: not a
/// function's variables, nor a constructor's parameters.
#[test]
fn kotlin_types_and_members() {
    let text = "const val A = 1\nval b by lazy { val no = 1 }\n\
                class C(val no: Int) {\n  val d get() = 1\n  constructor() : this(1)\n  init { val no = 1 }\n  \
                fun e() { val no = 1; fun f() {} }\n  companion object { val g = 1 }\n  inner class H\n}\n\
                sealed interface I { fun j(); val k: Int }\n\
                fun interface L { fun m() }\n\
                enum class N { O { fun p() {} }, Q; val r = 1; fun s() {} }\n\
                object T : I\n\
                typealias U = Int\n\
                fun <V> List<V>.w() = 1\n\
                fun main() { object : I { fun x() {} } }\n";
    assert_eq!(
        named(&highlighted(Language::Kotlin, text)),
        of(&[
            (Constant, "A"),
            (Constant, "b"),
            (Type, "C"),
            (Constant, "d"),
            (Method, "constructor"),
            (Method, "e"),
            (Method, "f"),
            (Constant, "g"),
            (Type, "H"),
            (Interface, "I"),
            (Method, "j"),
            (Constant, "k"),
            (Interface, "L"),
            (Method, "m"),
            (Type, "N"),
            (Method, "p"),
            (Constant, "r"),
            (Method, "s"),
            (Type, "T"),
            (Type, "U"),
            (Function, "w"),
            (Function, "main"),
            (Method, "x"),
        ])
    );
}

/// A `var` is a variable in a file, a class, an object, an interface and an enum, whatever stands
/// before it or after it; a `val` and a `const val` are constants.
#[test]
fn a_kotlin_var_is_a_variable() {
    let text = "const val A = 1\nval b = 1\nvar c = 1\nprivate var d by lazy { 1 }\n\
                @E lateinit var f: G\nvar <H> List<H>.i: Int\n  get() = 1\n  set(value) {}\n\
                class J(var no: Int) {\n  var k = 1\n    private set\n  val l = 1\n  \
                fun m() { var no = 1 }\n  companion object { var n = 1; const val O = 1 }\n}\n\
                object P { var q = 1 }\n\
                interface R { var s: Int; val t: Int }\n\
                enum class U { V; var w = 1; val x = 1 }\n";
    assert_eq!(
        named(&highlighted(Language::Kotlin, text)),
        of(&[
            (Constant, "A"),
            (Constant, "b"),
            (Variable, "c"),
            (Variable, "d"),
            (Variable, "f"),
            (Variable, "i"),
            (Type, "J"),
            (Variable, "k"),
            (Constant, "l"),
            (Method, "m"),
            (Variable, "n"),
            (Constant, "O"),
            (Type, "P"),
            (Variable, "q"),
            (Interface, "R"),
            (Variable, "s"),
            (Constant, "t"),
            (Type, "U"),
            (Variable, "w"),
            (Constant, "x"),
        ])
    );
}

/// Kotlin's annotations and context parameters are among its modifiers: one after `public` stays.
#[test]
fn a_kotlin_definition_starts_after_its_annotations() {
    let text = "@A\n@B(1) // c\npublic class C {\n  /** Doc. */\n  @Override\n  fun f() { }\n  \
                context(a: A)\n  fun g() {}\n  @a.D public @E fun h() {}\n  @F val i = 1\n}\n";
    let heads: Vec<String> = defuns(&highlighted(Language::Kotlin, text))
        .into_iter()
        .map(|(_, _, head)| head)
        .collect();
    assert_eq!(
        heads,
        [
            "public class",
            "fun f() { }",
            "fun g() {}",
            "public @E fu",
            "val i = 1"
        ]
    );
}
