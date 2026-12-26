//! The heads of PHP (ADR 0366): a class's, an interface's, a trait's, an enum's or a function's
//! declaration, after its modifiers and attributes.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - A function or a class with no name, as in `$f = function () {`, is a value, and no head.
//! - Keywords are read in any case, as PHP reads them.

use super::{Table, after_brackets, blanks, word_byte};

const MODIFIERS: &[&[u8]] = &[
    b"public",
    b"protected",
    b"private",
    b"abstract",
    b"static",
    b"final",
    b"readonly",
];

/// Whether `text`, a line past its blanks, is a head.
pub(super) fn declares(mut text: &[u8]) -> bool {
    loop {
        if text.starts_with(b"#[") {
            // The attributes' group, before a declaration on their line.
            match after_brackets(Table::Php, &text[1..]) {
                Some(rest) => text = rest,
                None => return false,
            }
        } else if let Some(rest) = MODIFIERS.iter().find_map(|word| after(text, word)) {
            text = rest;
        } else {
            break;
        }
    }
    if let Some(name) = after(text, b"function") {
        // One that gives a reference has a `&` before its name.
        return is_name(blanks(name.strip_prefix(b"&").unwrap_or(name)));
    }
    let types: [&[u8]; 4] = [b"class", b"interface", b"trait", b"enum"];
    let Some(name) = types.iter().find_map(|word| after(text, word)) else {
        return false;
    };
    // `enum` is a function's name too, as in `enum($a)`: a type's name follows.
    is_name(name)
}

/// `text` past `word`, in any case, and the blanks there must be after it.
fn after<'a>(text: &'a [u8], word: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = text.split_at_checked(word.len())?;
    (start.eq_ignore_ascii_case(word) && matches!(rest.first(), Some(b' ' | b'\t')))
        .then(|| blanks(rest))
}

/// Whether `text` starts with a name.
fn is_name(text: &[u8]) -> bool {
    text.first()
        .is_some_and(|&b| word_byte(b) && !b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_functions_after_their_modifiers_and_attributes() {
        for line in [
            "class A",
            "final readonly class A extends B {",
            "abstract class A",
            "interface A",
            "trait A {",
            "enum Suit: string",
            "function a()",
            "function &a() {",
            "public static function a(int $b): ?int",
            "abstract protected function a();",
            "#[A(1), B(['c' => 2])] public function a() {}",
            "Public Function a() {",
            "function \u{540d}() {}",
        ] {
            assert!(declares(line.as_bytes()), "{line}");
        }
    }

    #[test]
    fn what_is_no_declaration() {
        for line in [
            "$a = function () {",
            "function () use ($a) {",
            "function($a) {",
            "static function () {",
            "return new class {",
            "public int $a;",
            "public const A = 1;",
            "classes();",
            "enum($a);",
            "#[A]",
            "#[A(",
            "# class A",
            "use A\\B;",
            "if ($a) {",
            "<?php",
            "",
        ] {
            assert!(!declares(line.as_bytes()), "{line}");
        }
    }
}
