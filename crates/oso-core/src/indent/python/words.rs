//! What Python's rules read in a line's text (ADR 0347): the words a statement or a clause
//! starts with, and where a string ends.
//!
//! Must not depend on: `buffer` or `editor`; it reads one line's bytes.

use crate::indent::pass::{HEAD_BYTES, starts_with_word};

/// The words that end the block they are in.
pub(super) const LEAVING: [&[u8]; 5] = [b"return", b"pass", b"break", b"continue", b"raise"];

/// The words that start a statement and are nowhere in an expression, but for `import`, which may
/// start the line after `from a \`.
const STATEMENTS: [&[u8]; 14] = [
    b"def",
    b"class",
    b"return",
    b"try",
    b"while",
    b"with",
    b"pass",
    b"break",
    b"continue",
    b"raise",
    b"del",
    b"global",
    b"nonlocal",
    b"assert",
];

/// A word that goes with a block before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clause {
    Elif,
    Else,
    Except,
    Finally,
    Case,
}

/// A string that goes on past its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Str {
    pub(super) quote: u8,
    pub(super) triple: bool,
}

/// Whether a line whose text starts with `text` may start with a clause's word: `RET` asks the
/// rules about it then.
pub(crate) fn may_start_with_clause(text: &[u8]) -> bool {
    clause(text).is_some() || starts_with_word(text, b"case")
}

/// The clause a line whose text starts with `text`, at most [`HEAD_BYTES`] of it, starts with.
pub(super) fn clause(text: &[u8]) -> Option<Clause> {
    let words = [
        (&b"elif"[..], Clause::Elif),
        (b"else", Clause::Else),
        (b"except", Clause::Except),
        (b"finally", Clause::Finally),
    ];
    let word = words
        .into_iter()
        .find_map(|(word, clause)| starts_with_word(text, word).then_some(clause));
    word.or_else(|| is_case(text).then_some(Clause::Case))
}

/// Whether `text` starts with `case`, a pattern and a `:`, as `case` is a name elsewhere.
fn is_case(text: &[u8]) -> bool {
    if !starts_with_word(text, b"case") {
        return false;
    }
    let rest = &text[b"case".len()..];
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(&byte) = rest.get(at) {
        match byte {
            b'"' | b'\'' => {
                let string = Str {
                    quote: byte,
                    triple: false,
                };
                at = string_end(rest, at + 1, string).0;
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'#' => return false,
            b':' if depth == 0 => return !rest[..at].trim_ascii().is_empty(),
            _ => {}
        }
        at += 1;
    }
    // Its `:` may be past what was read.
    text.len() >= HEAD_BYTES
}

/// Where `string`, read from `at`, ends in `line`, and whether it goes on past the line. One
/// between single quotes that the line leaves open ends with it, unless a `\` does.
pub(super) fn string_end(line: &[u8], mut at: usize, string: Str) -> (usize, bool) {
    while let Some(&byte) = line.get(at) {
        if byte == b'\\' {
            if at + 1 >= line.len() {
                return (line.len(), true);
            }
            at += 2;
        } else if byte == string.quote && !string.triple {
            return (at + 1, false);
        } else if byte == string.quote && line[at..].starts_with(&[string.quote; 3]) {
            return (at + 3, false);
        } else {
            at += 1;
        }
    }
    (line.len(), string.triple)
}

/// The length of the spaces and tabs `line` starts with.
pub(super) fn lead(line: &[u8]) -> usize {
    let blank = |byte: &&u8| matches!(**byte, b' ' | b'\t');
    line.iter().take_while(blank).count()
}

pub(super) fn starts_statement(text: &[u8]) -> bool {
    starts_with_any(text, &STATEMENTS)
}

pub(super) fn starts_with_any(text: &[u8], words: &[&[u8]]) -> bool {
    words.iter().any(|word| starts_with_word(text, word))
}
