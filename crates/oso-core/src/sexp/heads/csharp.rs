//! The heads of C# (ADR 0390): a type's, a namespace's or a delegate's declaration after its modifiers, or a method's or a
//! constructor's that has a modifier.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - One with no modifier, as an interface's method or a local function, or whose parameters go over several lines, has
//!   no head here: the tree finds it, once the buffer is highlighted.

use super::{after_word, word_byte};

const MODIFIERS: &[&[u8]] = &[
    b"public",
    b"private",
    b"protected",
    b"internal",
    b"file",
    b"static",
    b"abstract",
    b"sealed",
    b"virtual",
    b"override",
    b"partial",
    b"readonly",
    b"extern",
    b"unsafe",
    b"async",
    b"new",
    b"ref",
    b"required",
    b"volatile",
];

const TYPES: &[&[u8]] = &[
    b"class",
    b"struct",
    b"interface",
    b"enum",
    b"record",
    b"namespace",
    b"delegate",
];

/// Whether `text`, a line past its blanks whose last byte that is not one is `last`, is a head.
pub(super) fn declares(mut text: &[u8], last: Option<u8>) -> bool {
    let mut modified = false;
    while let Some((word, rest)) =
        (MODIFIERS.iter()).find_map(|word| after_word(text, word).map(|rest| (*word, rest)))
    {
        // `new A(b);` and `ref A(b)` are no declarations.
        modified |= !matches!(word, b"new" | b"ref");
        text = rest;
    }
    // `record` is a name too, as in `record.A()`: a type's name follows.
    let named = (TYPES.iter().find_map(|word| after_word(text, word)))
        .and_then(|name| name.first())
        .is_some_and(|&b| word_byte(b) || b == b'@');
    named || (modified && last != Some(b',') && has_parameters(text))
}

/// Whether `text`, past a modifier, is a method's: a `(` right after a name, or after its type parameters, with no `=`
/// before it, as a field's value has, nor a `{`, as a property has.
fn has_parameters(text: &[u8]) -> bool {
    let Some(at) = text.iter().position(|b| b"({=;".contains(b)) else {
        return false;
    };
    let name = text[..at].trim_ascii_end();
    text[at] == b'(' && name.last().is_some_and(|&b| word_byte(b) || b == b'>')
}

#[cfg(test)]
mod tests {
    use super::declares;

    fn is_head(line: &str) -> bool {
        let text = line.trim().as_bytes();
        declares(text, text.last().copied())
    }

    #[test]
    fn types_namespaces_and_methods() {
        for line in [
            "class A",
            "public sealed partial class A<T> : B where T : C",
            "internal readonly ref struct S {",
            "interface IA { }",
            "enum E { A, B }",
            "public record P(int X, int Y);",
            "record struct P",
            "namespace A.B",
            "namespace A.B;",
            "public delegate void D(int a);",
            "class @class",
            "public static void Main(string[] args)",
            "protected override async Task<int> RunAsync(CancellationToken token) {",
            "private A(int b) : base(b)",
            "public static T Of<T>(T a) => a;",
            "public abstract void M();",
            "public new void M()",
        ] {
            assert!(is_head(line), "{line}");
        }
        for line in [
            "// class A",
            "record.A();",
            "record = 1;",
            "public int A { get; set; }",
            "public int A => b(1);",
            "private static readonly A a = new(1);",
            "private A a;",
            "if (a)",
            "return new A(b);",
            "new A(b).C();",
            "M(a, b)",
            "public",
            "public static A operator +(A a, A b)",
            "",
        ] {
            assert!(!is_head(line), "{line}");
        }
    }
}
