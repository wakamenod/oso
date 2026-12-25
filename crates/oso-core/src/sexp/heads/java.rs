//! The heads of Java (ADR 0356): a type's declaration after its modifiers, or a method's or a
//! constructor's whose line ends with the `{` of its body.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - One with no body, as an interface's method, or over several lines, has no head here: the
//!   tree finds it, once the buffer is highlighted.

use super::{Kind, Table, after_word, blanks, keyword, lex, word_byte};

const MODIFIERS: &[&[u8]] = &[
    b"public",
    b"protected",
    b"private",
    b"abstract",
    b"static",
    b"final",
    b"sealed",
    b"non-sealed",
    b"strictfp",
    b"default",
    b"synchronized",
    b"native",
];

/// Whether `text`, a line past its blanks whose last byte that is not one is `last`, is a head.
pub(super) fn declares(mut text: &[u8], last: Option<u8>) -> bool {
    const TYPES: &[&[u8]] = &[b"class", b"interface", b"enum", b"record"];
    loop {
        if let Some(rest) = text.strip_prefix(b"@") {
            // `@interface A` declares an annotation; `@A.B(c = 1)` is one, before a declaration.
            if let Some(name) = after_word(blanks(rest), b"interface") {
                return name.first().is_some_and(|&b| name_byte(b));
            }
            match after_annotation(rest) {
                Some(rest) => text = rest,
                None => return false,
            }
        } else if let Some(rest) = MODIFIERS.iter().find_map(|word| after_word(text, word)) {
            text = rest;
        } else {
            break;
        }
    }
    // `record` is a name too, as in `record.a()`: a type's name follows.
    let named = TYPES
        .iter()
        .find_map(|word| after_word(text, word))
        .and_then(|name| name.first())
        .is_some_and(|&b| name_byte(b));
    named || (last == Some(b'{') && opens_body(text))
}

fn name_byte(b: u8) -> bool {
    word_byte(b) || b == b'$'
}

/// `text`, from an annotation's name, past it, the brackets after it and the blanks there; none
/// if it has no name or its brackets go on past the line.
fn after_annotation(text: &[u8]) -> Option<&[u8]> {
    let name = text
        .iter()
        .take_while(|&&b| name_byte(b) || b == b'.')
        .count();
    let rest = blanks(&text[name..]);
    if name == 0 || !rest.starts_with(b"(") {
        return (name > 0).then_some(rest);
    }
    let mut depth = 0_usize;
    for (range, kind) in runs(rest) {
        if kind != Kind::Code {
            continue;
        }
        for at in range {
            match rest[at] {
                b'(' => depth += 1,
                b')' => depth = depth.saturating_sub(1),
                _ => continue,
            }
            if depth == 0 {
                return Some(blanks(&rest[at + 1..]));
            }
        }
    }
    None
}

/// Whether `text`, a line that ends with `{`, declares the method of the body it opens: it
/// starts with a name, or with type parameters, and no statement's word, its brackets are closed
/// before the `{`, and it has parameters. A lambda or an anonymous class in a call has the
/// call's `(` open, and a value has a `=`.
fn opens_body(text: &[u8]) -> bool {
    const NOT_HEADS: &[&[u8]] = &[
        b"if", b"for", b"while", b"switch", b"do", b"try", b"catch", b"else", b"finally",
        b"return", b"case", b"yield", b"throw", b"new", b"assert",
    ];
    let starts = text
        .first()
        .is_some_and(|&b| b == b'<' || (name_byte(b) && !b.is_ascii_digit()));
    if !starts || keyword(text, NOT_HEADS) {
        return false;
    }
    let code: Vec<u8> = runs(text)
        .into_iter()
        .filter(|(_, kind)| *kind == Kind::Code)
        .flat_map(|(range, _)| text[range].iter().copied())
        .collect();
    let Some(code) = code.trim_ascii_end().strip_suffix(b"{") else {
        return false;
    };
    let (mut depth, mut parameters) = (0_usize, false);
    for &b in code {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
                parameters |= b == b')' && depth == 0;
            }
            // `->` of a lambda, a value's `=`, a label's `:`.
            b'=' | b':' | b';' | b'-' if depth == 0 => return false,
            _ => {}
        }
    }
    depth == 0 && parameters
}

fn runs(text: &[u8]) -> Vec<(std::ops::Range<usize>, Kind)> {
    let mut runs = Vec::new();
    lex::lex(Table::Java, text, 0, &mut runs);
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_head(line: &str) -> bool {
        let text = line.trim().as_bytes();
        declares(text, text.last().copied())
    }

    #[test]
    fn types_after_their_modifiers_and_annotations() {
        for line in [
            "class A {",
            "public final class A extends B implements C {",
            "public sealed interface A permits B, C",
            "non-sealed class A extends B {",
            "enum E { A, B }",
            "public record P(int x, int y) {}",
            "record P<T>(T a) {",
            "@interface A {",
            "public @interface A {",
            "@ interface A {",
            "@Deprecated class A {",
            "@a.b.C(d = \")\", e = @F(1)) public class A {",
            "private static class $A {",
            "class 日本 {",
        ] {
            assert!(is_head(line), "{line}");
        }
        for line in [
            "// class A {",
            "* class A {",
            "classes.add(a);",
            "record.a();",
            "record = 1;",
            "import a.B;",
            "package a.b;",
            "\"class A {",
            "@Override",
            "@",
            "@A(b = {",
            "",
        ] {
            assert!(!is_head(line), "{line}");
        }
    }

    #[test]
    fn methods_whose_line_opens_their_body() {
        for line in [
            "void main() {",
            "public static void main(String[] args) throws A, b.C {",
            "  Foo(int a) {",
            "  private $Foo() {",
            "  <T extends A & B> List<? super T> a(Map<K, V> b) {",
            "  public <T> T a(T... b) {",
            "  int[] a(final @B(\"{(\") int c) {",
            "  @Override public String toString() {",
            "  default void a() {",
            "  synchronized void a() {",
            "  void a() /* = */ {",
            "  iffy(int a) {",
        ] {
            assert!(is_head(line), "{line}");
        }
        for line in [
            "  if (a) {",
            "  for (var a : b) {",
            "  while (a) {",
            "  switch (a) {",
            "  do {",
            "  try {",
            "  try (var a = b()) {",
            "  } catch (A e) {",
            "  catch (A e) {",
            "  } else if (a) {",
            "  finally {",
            "  static {",
            "  {",
            "  synchronized (a) {",
            "  return switch (a) {",
            "  return new A() {",
            "  new A() {",
            "  case A(var b) -> {",
            "  default -> {",
            "  yield switch (a) {",
            "  throw switch (a) {",
            "  A a = new A() {",
            "  var a = (b) -> {",
            "  a(b -> {",
            "  a(new B() {",
            "  a.b((c, d) -> {",
            "  }) {",
            "  int b) {",
            "  outer: while (a) {",
            "  int[] a = {",
            // Missed until the tree finds them.
            "  int a();",
            "  void a() {}",
            "  void a(",
            "  Point {",
        ] {
            assert!(!is_head(line), "{line}");
        }
    }
}
