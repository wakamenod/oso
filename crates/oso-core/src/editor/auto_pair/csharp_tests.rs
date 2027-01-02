//! Tests of brackets and quotes typed in C# mode (ADR 0390).
//!
//! Must not depend on: `command` or `keymap`.

use super::tests::after;
use crate::buffer::Mode;

#[test]
fn both_quotes_and_the_brackets_pair() {
    for (text, keys, expected) in [
        ("|", "'", "'|'"),
        ("|", "\"", "\"|\""),
        ("var a = $|;", "\"", "var a = $\"|\";"),
        ("F|", "(\"", "F(\"|\")"),
        ("a[|]", "{", "a[{|}]"),
        ("// it|", "'", "// it'|"),
    ] {
        assert_eq!(after(Mode::CSharp, text, keys), expected, "{text} {keys}");
    }
}
