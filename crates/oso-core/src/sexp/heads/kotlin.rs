//! The heads of Kotlin (ADR 0359): a type's, an object's, a function's or a type alias's
//! declaration after its modifiers, a constructor's with nothing before it, and `init`.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - A body in braces, one after `=` and none at all are the same here: the line's first words
//!   say what it is.
//! - `constructor` after a modifier or an annotation is no head, as a class's own is written on a
//!   line of its own so: the tree tells the two apart, once the buffer is highlighted.

use super::{Table, after_brackets, after_word, blanks, word_byte};

const MODIFIERS: &[&[u8]] = &[
    b"public",
    b"protected",
    b"private",
    b"internal",
    b"abstract",
    b"final",
    b"open",
    b"sealed",
    b"override",
    b"data",
    b"enum",
    b"annotation",
    b"value",
    b"inline",
    b"inner",
    b"external",
    b"expect",
    b"actual",
    b"suspend",
    b"tailrec",
    b"operator",
    b"infix",
];

/// Whether `text`, a line past its blanks, is a head.
pub(super) fn declares(mut text: &[u8]) -> bool {
    const TYPES: &[&[u8]] = &[b"class", b"interface", b"object", b"typealias"];
    if after_word(text, b"constructor").is_some_and(|rest| rest.starts_with(b"("))
        || after_word(text, b"init").is_some_and(|rest| rest.starts_with(b"{"))
    {
        return true;
    }
    loop {
        if let Some(rest) = before_declaration(text) {
            text = rest;
        } else if let Some(rest) = MODIFIERS.iter().find_map(|word| after_word(text, word)) {
            text = rest;
        } else {
            break;
        }
    }
    // A companion needs no name.
    if let Some(rest) = after_word(text, b"companion") {
        return after_word(rest, b"object").is_some();
    }
    // `fun (A).b()` has a receiver in brackets; `fun(a: A)` is a function with no name, a value.
    if let Some(rest) = text.strip_prefix(b"fun")
        && rest.first().is_some_and(|b| b.is_ascii_whitespace())
    {
        return blanks(rest)
            .first()
            .is_some_and(|&b| starts_name(b) || matches!(b, b'<' | b'(' | b'@'));
    }
    // `object : A {` is a value.
    TYPES
        .iter()
        .find_map(|word| after_word(text, word))
        .and_then(|name| name.first())
        .is_some_and(|&b| starts_name(b))
}

/// Whether a line past its blanks holds annotations or context parameters alone, which go with
/// the declaration below: none after them, none that goes on over the lines below, and none of
/// the file's.
pub(in crate::sexp) fn stands_above(text: &[u8]) -> bool {
    let Some(mut rest) = before_declaration(text) else {
        return false;
    };
    while let Some(after) = before_declaration(rest) {
        rest = after;
    }
    !text.starts_with(b"@file:") && (rest.is_empty() || rest.starts_with(b"//"))
}

/// `text` past the annotation or the context parameters it starts with and the blanks after:
/// `@A`, `@a.B(c = 1)`, `@get:A`, `@[A B]` or `context(a: A)`.
fn before_declaration(text: &[u8]) -> Option<&[u8]> {
    let Some(rest) = text.strip_prefix(b"@") else {
        let rest = after_word(text, b"context")?;
        return if rest.starts_with(b"(") {
            after_brackets(Table::Kotlin, rest)
        } else {
            None
        };
    };
    let name = rest
        .iter()
        .take_while(|&&b| word_byte(b) || matches!(b, b'.' | b':'))
        .count();
    match rest.get(name) {
        Some(b'(') if name > 0 => after_brackets(Table::Kotlin, &rest[name..]),
        Some(b'[') if name == 0 || rest[name - 1] == b':' => {
            after_brackets(Table::Kotlin, &rest[name..])
        }
        _ => (name > 0).then(|| blanks(&rest[name..])),
    }
}

/// Whether `b` starts a name, which may be in backticks.
fn starts_name(b: u8) -> bool {
    b == b'`' || (word_byte(b) && !b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_objects_and_aliases_after_what_goes_before_them() {
        for line in [
            "class A",
            "class A(val b: Int) : C(b), D {",
            "public abstract class A<T> {",
            "data class P(val x: Int, val y: Int)",
            "enum class E { A, B }",
            "annotation class A(val b: String)",
            "@JvmInline value class A(val b: Int)",
            "sealed interface A",
            "fun interface A {",
            "inner class A {",
            "object A : B {",
            "data object A",
            "private companion object {",
            "companion object A {",
            "typealias A = (Int) -> Unit",
            "@Serializable @a.B(\")\", [1]) class A {",
            "@[A B(1)] class C",
            "class `a b` {",
            "class 日本 {",
        ] {
            assert!(declares(line.as_bytes()), "{line}");
        }
        for line in [
            "// class A {",
            "* class A {",
            "\"class A {",
            "classes.add(a)",
            "object : A {",
            "data = 1",
            "open(a)",
            "value.a()",
            "enum",
            "companion = a",
            "import a.B",
            "package a.b",
            "@Composable",
            "@",
            "@A(b = [",
            "val a = object : B {",
            "",
        ] {
            assert!(!declares(line.as_bytes()), "{line}");
        }
    }

    #[test]
    fn functions_constructors_and_initializers() {
        for line in [
            "fun main() {",
            "fun a() = 1",
            "fun a(",
            "fun a(): Int",
            "private suspend inline fun <reified T> a(b: T): T {",
            "override fun toString() = \"a\"",
            "operator fun A.plus(b: A): A {",
            "fun (A).b() {",
            "fun `it's here`() {",
            "@Test fun a() {",
            "context(a: A) fun b() {",
            "expect fun a()",
            "constructor(a: Int) : this(a, 1)",
            "constructor (a: Int) {",
            "init {",
            "init{",
        ] {
            assert!(declares(line.as_bytes()), "{line}");
        }
        for line in [
            "fun(a: Int): Int {",
            "fun",
            "funs(a) {",
            "suspend {",
            "init = 1",
            "init(a)",
            "constructor = a",
            "@Inject constructor(",
            "internal constructor(a: Int) {",
            "context(a)",
            "context(\"a\") {",
            "val a = fun (b: Int) {",
            "val a: Int",
            "if (a) {",
            "when (a) {",
            "a { b ->",
            "return a {",
            "} else {",
        ] {
            assert!(!declares(line.as_bytes()), "{line}");
        }
    }

    #[test]
    fn lines_of_annotations_alone_go_with_the_declaration_below() {
        for line in [
            "@Composable",
            "@A @b.C(1, \")\") // d",
            "@get:A",
            "@[A B]",
            "@field:[A B]",
            "context(a: A, b: B)",
            "context(a: A) @B",
        ] {
            assert!(stands_above(line.as_bytes()), "{line}");
        }
        for line in [
            "",
            "// a",
            "@",
            "@A(",
            "@A val b = 1",
            "@A fun b() = 1",
            "@A enum class B { C }",
            "@file:JvmName(\"A\")",
            "context(\"a\") {",
            "context.a()",
        ] {
            assert!(!stands_above(line.as_bytes()), "{line}");
        }
    }
}
