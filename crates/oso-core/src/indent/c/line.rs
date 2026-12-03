//! What C's and C++'s rules read from one line alone (ADR 0215): whether it starts with a
//! label (`case`, `default`, `public:` and their kin, a `goto`'s), and whether it opens or
//! closes a level, for the answer past the budget.
//!
//! Must not depend on: `buffer`, or the lexer's state; it reads one line's text.

use crate::indent::pass::{is_word_byte, starts_with_word};

/// Whether `text`, past a word of `len` bytes, goes on with spaces then a `:` that is not
/// `::`.
fn colon_after(text: &[u8], len: usize) -> bool {
    let rest = &text[len.min(text.len())..];
    let at = rest
        .iter()
        .position(|&byte| !matches!(byte, b' ' | b'\t'))
        .unwrap_or(rest.len());
    rest.get(at) == Some(&b':') && rest.get(at + 1) != Some(&b':')
}

/// Whether `text` starts with a `switch`'s label: `case`, or `default` and its `:`.
pub(super) fn is_case_label(text: &[u8]) -> bool {
    starts_with_word(text, b"case") || (starts_with_word(text, b"default") && colon_after(text, 7))
}

/// Whether `text` starts with a class's access label, as `public:` or `private slots:`.
pub(super) fn is_access_label(text: &[u8]) -> bool {
    [b"public".as_slice(), b"private", b"protected", b"signals"]
        .iter()
        .any(|word| {
            starts_with_word(text, word)
                && (colon_after(text, word.len())
                    || text
                        .get(word.len()..)
                        .is_some_and(|rest| rest.trim_ascii_start().starts_with(b"slots")))
        })
}

/// Whether `text` starts with a `goto`'s label, a name then `:`.
pub(super) fn is_goto_label(text: &[u8]) -> bool {
    let len = text.iter().take_while(|&&byte| is_word_byte(byte)).count();
    len > 0
        && !text[0].is_ascii_digit()
        && !starts_with_word(text, b"default")
        && colon_after(text, len)
}

/// Whether a line whose text, past its indentation, is `line` opens a level for the next:
/// it ends with `{`, before any `//` comment. For the answer past the budget, which reads
/// only the line before.
pub(super) fn opens(line: &[u8]) -> bool {
    let code = match line.windows(2).position(|pair| pair == b"//") {
        Some(at) => &line[..at],
        None => line,
    };
    code.trim_ascii_end().ends_with(b"{")
}

/// Whether a line that starts with `head` goes back a level: it starts with `}`.
pub(super) fn closes(head: &[u8]) -> bool {
    head.first() == Some(&b'}')
}
