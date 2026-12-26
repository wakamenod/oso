//! The heads of Groovy (ADR 0363): a type's declaration after its modifiers, a method's, and a
//! block at the line's start, as `dependencies {` in a build file or `pipeline {` in a
//! Jenkinsfile.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - A call with a closure, `stage('a') {`, looks like a method with a body. Inside a block it is
//!   no head: a method has a type, `def` or another modifier before its name, or is a constructor,
//!   whose name starts with a capital letter; and its parameters start with a name.

use super::java::after_annotation;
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
    b"def",
    b"var",
];

/// The words that start a statement, not a declaration or a block.
const STATEMENTS: &[&[u8]] = &[
    b"if", b"for", b"while", b"switch", b"do", b"try", b"catch", b"else", b"finally", b"return",
    b"case", b"yield", b"throw", b"new", b"assert", b"import", b"package", b"in",
];

/// Whether `text`, a line past its `indent` bytes of blanks, is a head.
pub(super) fn declares(mut text: &[u8], indent: usize) -> bool {
    const TYPES: &[&[u8]] = &[b"class", b"interface", b"enum", b"trait", b"record"];
    let (mut modified, mut defined) = (false, false);
    loop {
        if let Some(rest) = text.strip_prefix(b"@") {
            // `@interface A` declares an annotation; `@A.B(c = 1)` is one, before a declaration.
            if let Some(name) = after_word(blanks(rest), b"interface") {
                return name.first().is_some_and(|&b| starts_name(b));
            }
            match after_annotation(rest) {
                Some(rest) => text = rest,
                None => return false,
            }
        } else if let Some((word, rest)) =
            (MODIFIERS.iter()).find_map(|word| after_word(text, word).map(|rest| (word, rest)))
        {
            modified = true;
            defined |= *word == b"def";
            text = rest;
        } else {
            break;
        }
    }
    // `record` and `trait` are names too, as in `record.a()`: a type's name follows.
    let named = (TYPES.iter())
        .find_map(|word| after_word(text, word))
        .and_then(|name| name.first())
        .is_some_and(|&b| starts_name(b));
    if named {
        return true;
    }
    if keyword(text, STATEMENTS) {
        return false;
    }
    method(text, modified, defined) || (indent == 0 && !modified && opens_block(text).is_some())
}

/// Whether a line past its blanks holds annotations alone, which go with the declaration below.
pub(in crate::sexp) fn stands_above(text: &[u8]) -> bool {
    let mut rest = text;
    while let Some(after) = rest.strip_prefix(b"@").and_then(after_annotation) {
        rest = after;
    }
    rest.len() < text.len() && (rest.is_empty() || rest.starts_with(b"//"))
}

/// Whether `text`, past the modifiers, declares a method. After `def` a name and a `(` do; a test's
/// name may be a string. Else its body opens on the line.
fn method(text: &[u8], modified: bool, defined: bool) -> bool {
    let text = if text.starts_with(b"<") {
        match after_generics(text) {
            Some(rest) => blanks(rest),
            None => return false,
        }
    } else {
        text
    };
    let (first, rest) = after_type(text);
    let (name, rest) = if first.is_empty() || rest.starts_with(b"(") {
        (first, rest)
    } else {
        let count = name_length(rest);
        // `String a(`: a type before the name.
        if count == 0 && !quoted(rest) {
            return false;
        }
        (&rest[..count], blanks(&rest[count..]))
    };
    let typed = !first.is_empty() && name.as_ptr() != first.as_ptr();
    let rest = if name.is_empty() {
        // `def "adds two numbers"() {`
        if !(quoted(rest) && (defined || first == b"void")) {
            return false;
        }
        match after_string(rest) {
            Some(rest) => rest,
            None => return false,
        }
    } else {
        rest
    };
    let Some(parameters) = rest.strip_prefix(b"(") else {
        return false;
    };
    if name.contains(&b'.') || !(parameters_start(parameters)) {
        return false;
    }
    if defined {
        return true;
    }
    let constructs = name.first().is_some_and(u8::is_ascii_uppercase);
    (typed || modified || constructs) && opens_block(text).is_some()
}

/// Whether `text`, past a `(`, starts as a method's parameters may, and not as a call's values do.
fn parameters_start(text: &[u8]) -> bool {
    match blanks(text).first() {
        None => true,
        Some(&b) => starts_name(b) || matches!(b, b')' | b'@'),
    }
}

/// `text`'s first `{` outside brackets, if it starts with a name and nothing before the `{` says
/// that it is a value's: a `=`, a `:`, a `?`, a `;` or a `->`.
fn opens_block(text: &[u8]) -> Option<usize> {
    if !text.first().is_some_and(|&b| starts_name(b) || b == b'<') {
        return None;
    }
    let mut depth = 0_usize;
    for (range, kind) in runs(text) {
        if kind != Kind::Code {
            continue;
        }
        for at in range {
            match text[at] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth = depth.checked_sub(1)?,
                b'{' if depth == 0 => return Some(at),
                b'=' | b':' | b'?' | b';' | b'-' if depth == 0 => return None,
                _ => {}
            }
        }
    }
    None
}

/// The type or the name `text` starts with, `Map<K, V>[]` or `a.B`, and what is past it and the
/// blanks there.
fn after_type(text: &[u8]) -> (&[u8], &[u8]) {
    let count = (text.iter())
        .take_while(|&&b| name_byte(b) || b == b'.')
        .count();
    if count == 0 || text[0].is_ascii_digit() {
        return (&[], text);
    }
    let mut rest = &text[count..];
    if rest.starts_with(b"<") {
        rest = after_generics(rest).unwrap_or(rest);
    }
    while let Some(after) = rest.strip_prefix(b"[]") {
        rest = after;
    }
    (&text[..count], blanks(rest))
}

/// `text` past the type parameters it starts with.
fn after_generics(text: &[u8]) -> Option<&[u8]> {
    let mut depth = 0_usize;
    for (at, &b) in text.iter().enumerate() {
        match b {
            b'<' => depth += 1,
            b'>' => depth -= 1,
            b'(' | b')' | b'{' | b'}' | b'=' | b';' => return None,
            _ => {}
        }
        if depth == 0 {
            return Some(&text[at + 1..]);
        }
    }
    None
}

fn quoted(text: &[u8]) -> bool {
    matches!(text.first(), Some(b'"' | b'\''))
}

/// `text` past the string it starts with, if that ends on the line.
fn after_string(text: &[u8]) -> Option<&[u8]> {
    match runs(text).first() {
        Some((range, Kind::Str)) => Some(blanks(&text[range.end..])),
        _ => None,
    }
}

fn name_length(text: &[u8]) -> usize {
    if text.first().is_some_and(|&b| starts_name(b)) {
        text.iter().take_while(|&&b| name_byte(b)).count()
    } else {
        0
    }
}

fn name_byte(b: u8) -> bool {
    word_byte(b) || b == b'$'
}

fn starts_name(b: u8) -> bool {
    name_byte(b) && !b.is_ascii_digit()
}

fn runs(text: &[u8]) -> Vec<(std::ops::Range<usize>, Kind)> {
    let mut runs = Vec::new();
    lex::lex(Table::Groovy, text, 0, &mut runs);
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_head(line: &str) -> bool {
        let text = line.trim_start();
        declares(text.as_bytes(), line.len() - text.len())
    }

    fn check(heads: &[&str], others: &[&str]) {
        for line in heads {
            assert!(is_head(line), "{line}");
        }
        for line in others {
            assert!(!is_head(line), "{line}");
        }
    }

    #[test]
    fn types_after_their_modifiers_and_annotations() {
        check(
            &[
                "class A {",
                "abstract class A<T> extends B implements C",
                "  static class $A {",
                "trait Flies {",
                "enum E { A, B }",
                "record P(int x, int y) {}",
                "@interface A {",
                "@CompileStatic @a.B(c = ')') final class A {",
                "class 日本 {",
            ],
            &[
                "// class A {",
                "  classes.add(a)",
                "  record.a()",
                "  trait = 1",
                "import a.B",
                "package a.b",
                "@CompileStatic",
                "@A(b = [",
                "",
            ],
        );
    }

    #[test]
    fn methods_have_a_type_a_modifier_or_a_constructors_name() {
        check(
            &[
                "  def a() {",
                "  def a(b, c = 1) { b }",
                "  def a(",
                "  def <T> T a(T b) {",
                "  static void main(String[] args) {",
                "  String a() {",
                "  Map<String, List<A>> a(int b) throws C {",
                "  int[] a(final int b) {",
                "  a.B c() {",
                "  private a(b) {",
                "  @Override String toString() {",
                "  Foo(int a) {",
                "  def \"adds #a to #b\"() {",
                "  void 'it is (1)'() {",
                "  task copy(type: Copy) {",
            ],
            &[
                "  stage('Test') {",
                "  create('a') {",
                "  a(b) {",
                "  implementation project(':a') {",
                "  if (a) {",
                "  } else if (a) {",
                "  for (a in b) {",
                "  switch (a) {",
                "  try {",
                "  static {",
                "  return a(b) {",
                "  throw new A() {",
                "  new A() {",
                "  def a = b(1) {",
                "  def (a, b) = c()",
                "  def a",
                "  String a = b() {",
                "  a.b(c) {",
                "  A.b(c) {",
                "  String a()",
                "  dependencies {",
                "  a ? b(c) {",
                "  \"a\"() {",
            ],
        );
    }

    #[test]
    fn blocks_at_the_lines_start() {
        check(
            &[
                "plugins {",
                "plugins { id 'java' }",
                "allprojects { p ->",
                "tasks.register('a', Copy) {",
                "tasks.withType(Test).configureEach {",
                "task a {",
                "configure(b.findAll { it.c }) {",
                "pipeline {",
                "node('linux') {",
                "$a {",
            ],
            &[
                "  repositories {",
                "id 'java'",
                "a = {",
                "def a = {",
                "ext.a = { b ->",
                "a ? {",
                "a: while (b) {",
                "if (a) {",
                "try {",
                "a(b, {",
                "}",
                "println '{'",
                "a // {",
                "[1].each {",
            ],
        );
    }

    #[test]
    fn lines_of_annotations_alone_go_with_the_declaration_below() {
        for line in ["@Override", "@A @b.C(1, ')') // d", "@Grab('a:b:1')"] {
            assert!(stands_above(line.as_bytes()), "{line}");
        }
        for line in ["", "// a", "@", "@A(", "@Field int b = 1", "@A def b() {"] {
            assert!(!stands_above(line.as_bytes()), "{line}");
        }
    }
}
