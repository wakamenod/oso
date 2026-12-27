//! C's and C++'s heads (ADR 0192): a line at the line's start that begins with a name.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::keyword;

/// A declaration at the line's start in C or C++ (ADR 0192): a line that starts with a name
/// (or a destructor's `~`), as a function's, a type's or a variable's does, but not a
/// namespace's, a linkage block's, a `template<…>` line before what it declares, a label, or a
/// line a declaration or a macro goes on past (ending with `,` or `\`).
pub(super) fn declares(text: &[u8], last: Option<u8>) -> bool {
    const NOT_HEADS: &[&[u8]] = &[
        b"namespace",
        b"extern",
        b"using",
        b"template",
        b"return",
        b"case",
        b"default",
        b"else",
    ];
    let starts = text
        .first()
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_' || b == b'~' || !b.is_ascii());
    // `out:`, not `Foo::`.
    let label = last == Some(b':') && !text.ends_with(b"::");
    let goes_on = matches!(last, Some(b',' | b'\\'));
    starts && !keyword(text, NOT_HEADS) && !goes_on && !label
}
