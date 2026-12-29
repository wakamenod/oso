//! Haskell's tokens, as far as its indentation rules care (ADR 0375).
//!
//! Must not depend on: the rules; they call this with a line's bytes.

use crate::indent::pass::{HEAD_BYTES, is_word_byte, starts_with_word};

/// The first token of some code, with its length in bytes where that is not fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// `--`, to the line's end.
    Comment,
    /// `{-`.
    OpenComment,
    Word(usize),
    /// `(`, `[` or `{`.
    Open {
        brace: bool,
    },
    Close,
    Comma,
    /// `"`.
    Str,
    /// `"""`.
    Lines,
    /// `=` alone.
    Equals,
    /// `->` or `<-`.
    Arrow,
    /// `\` alone.
    Lambda,
    Operator(usize),
    /// A character, or what is none of these.
    Other(usize),
}

/// Whether `byte` can be part of an operator.
fn is_operator_byte(byte: u8) -> bool {
    b"!#$%&*+./<=>?@\\^|-~:".contains(&byte)
}

/// The token `text`, which is not empty and starts with no blank, starts with.
pub(super) fn next_token(text: &[u8]) -> Token {
    let first = text[0];
    if is_word_byte(first) {
        let is_word = |byte: &&u8| is_word_byte(**byte) || **byte == b'\'';
        return Token::Word(text.iter().take_while(is_word).count());
    }
    match first {
        b'{' if text.get(1) == Some(&b'-') => return Token::OpenComment,
        b'(' | b'[' | b'{' => {
            return Token::Open {
                brace: first == b'{',
            };
        }
        b')' | b']' | b'}' => return Token::Close,
        b',' => return Token::Comma,
        b'"' if text.starts_with(b"\"\"\"") => return Token::Lines,
        b'"' => return Token::Str,
        b'\'' => return Token::Other(character(text)),
        _ => {}
    }
    let len = text
        .iter()
        .take_while(|byte| is_operator_byte(**byte))
        .count();
    match &text[..len] {
        b"" => Token::Other(1),
        dashes if len >= 2 && dashes.iter().all(|byte| *byte == b'-') => Token::Comment,
        b"=" => Token::Equals,
        b"->" | b"<-" => Token::Arrow,
        b"\\" => Token::Lambda,
        // A type's or a pattern's: `forall a. a`, `..`, `_`, a strict field's `!`, `x@y`, a guard's bar.
        b"." | b".." | b"!" | b"~" | b"@" | b"|" => Token::Other(len),
        _ => Token::Operator(len),
    }
}

/// How long the character `text` starts with is; 1 for a `'` that starts none, as in `'Just`.
fn character(text: &[u8]) -> usize {
    match text.get(1) {
        Some(b'\\') => {
            // `'\''` and `'\\'`: what follows the `\` never ends it.
            let rest = text.get(3..).unwrap_or_default();
            let end = rest.iter().take(8).position(|byte| *byte == b'\'');
            end.map_or(1, |end| end + 4)
        }
        Some(byte) if *byte != b'\'' => {
            let len = match byte {
                0xF0.. => 4,
                0xE0.. => 3,
                0x80.. => 2,
                _ => 1,
            };
            if text.get(1 + len) == Some(&b'\'') {
                len + 2
            } else {
                1
            }
        }
        _ => 1,
    }
}

/// Where the string `bytes` is inside of at `at` ends, and whether a `\` ends the line, so that the
/// string goes on after the next one. One with no end ends with its line.
pub(super) fn string_end(bytes: &[u8], mut at: usize) -> (usize, bool) {
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'"' => return (at + 1, false),
            b'\\' => {
                if bytes[at + 1..].trim_ascii().is_empty() {
                    return (bytes.len(), true);
                }
                at += 2;
            }
            _ => at += 1,
        }
    }
    (bytes.len(), false)
}

/// Where a `"""` string that `bytes` is inside of at `at` ends, if it does.
pub(super) fn lines_end(bytes: &[u8], mut at: usize) -> Option<usize> {
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at..].starts_with(b"\"\"\"") {
            return Some(at + 3);
        } else {
            at += 1;
        }
    }
    None
}

/// Where the comments `depth` deep that `bytes` is inside of at `at` end, and how deep the line's end
/// still is.
pub(super) fn comment_end(bytes: &[u8], mut at: usize, mut depth: usize) -> (usize, usize) {
    while at < bytes.len() && depth > 0 {
        if bytes[at..].starts_with(b"-}") {
            depth -= 1;
            at += 2;
        } else if bytes[at..].starts_with(b"{-") {
            depth += 1;
            at += 2;
        } else {
            at += 1;
        }
    }
    (at.min(bytes.len()), depth)
}

/// Whether a line at column 0 whose text starts with `line` starts a declaration for certain: prose
/// in a comment at the margin may start with `type` or `class` alone.
pub(super) fn is_declaration(line: &[u8]) -> bool {
    let line = &line[..line.len().min(HEAD_BYTES)];
    let after = |word: &[u8]| {
        let rest = line.strip_prefix(word)?.strip_prefix(b" ")?;
        Some(rest.trim_ascii_start())
    };
    let named = [
        &b"module"[..],
        b"import",
        b"data",
        b"newtype",
        b"type",
        b"class",
        b"instance",
    ];
    if named.iter().any(|word| {
        after(word).is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_uppercase))
    }) {
        return true;
    }
    let len = line
        .iter()
        .take_while(|byte| is_word_byte(**byte) || **byte == b'\'')
        .count();
    let signs = |rest: &[u8]| rest.starts_with(b":: ");
    len > 0 && !line[0].is_ascii_uppercase() && signs(line[len..].trim_ascii_start())
}

/// Whether a line of code whose text is `line` asks for one further in after it.
pub(super) fn opens_line_after(line: &[u8]) -> bool {
    let line = line.trim_ascii_end();
    if matches!(line.last(), Some(b'(' | b'[' | b'{' | b'=')) || line.ends_with(b"->") {
        return true;
    }
    let start = line.iter().rposition(|byte| !is_word_byte(*byte));
    let word = &line[start.map_or(0, |at| at + 1)..];
    ["do", "of", "where", "let", "then", "else"]
        .iter()
        .any(|opener| starts_with_word(word, opener.as_bytes()))
}
