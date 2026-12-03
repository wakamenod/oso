//! What Ruby's rules read from one line alone (ADR 0215): the words that make a line an
//! anchor, go back to the block a line is in, or start a new part of it; whether a line opens
//! or closes a level, for the answer past the budget; and whether `RET` reindents the line it
//! leaves.
//!
//! Must not depend on: `buffer`, or the lexer's state; it reads one line's text.

use crate::indent::pass::{is_word_byte, starts_with_word};

/// The words a line starts with at column 0 that make it an anchor.
pub(super) const ANCHOR_WORDS: [&[u8]; 6] = [
    b"def",
    b"class",
    b"module",
    b"require",
    b"require_relative",
    b"end",
];

/// The words that, first on a line, go back to the block they are in: those of
/// [`MIDDLE_WORDS`] and `end`.
const CLOSING_WORDS: [&[u8]; 7] = [
    b"end", b"else", b"elsif", b"when", b"in", b"rescue", b"ensure",
];

/// The words that, first on a line, go back to the block they are in and start a new part
/// of it.
pub(super) const MIDDLE_WORDS: [&[u8]; 6] =
    [b"else", b"elsif", b"when", b"in", b"rescue", b"ensure"];

/// Ruby's keywords that can stand alone on a line, but `BEGIN` and `END`, which cannot.
const KEYWORDS: [&[u8]; 38] = [
    b"alias",
    b"and",
    b"begin",
    b"break",
    b"case",
    b"class",
    b"def",
    b"defined?",
    b"do",
    b"else",
    b"elsif",
    b"end",
    b"ensure",
    b"false",
    b"for",
    b"if",
    b"in",
    b"module",
    b"next",
    b"nil",
    b"not",
    b"or",
    b"redo",
    b"rescue",
    b"retry",
    b"return",
    b"self",
    b"super",
    b"then",
    b"true",
    b"undef",
    b"unless",
    b"until",
    b"when",
    b"while",
    b"yield",
    b"__FILE__",
    b"__LINE__",
];

/// Whether a line that is the one word `word` is read as code wherever it stands: it starts
/// with a keyword, or with a byte no identifier starts with.
pub(super) fn is_code_word(word: &[u8]) -> bool {
    word.first().is_none_or(|&byte| !is_word_byte(byte))
        || KEYWORDS
            .iter()
            .any(|keyword| starts_with_word(word, keyword))
}

/// Whether `text` starts with the keyword `word`: the word alone, not a longer one, a
/// method name such as `end?`, or a hash's key such as `end:`.
pub(super) fn is_keyword_at(text: &[u8], word: &[u8]) -> bool {
    if !starts_with_word(text, word) {
        return false;
    }
    match text.get(word.len()) {
        Some(b'?' | b'!') => false,
        Some(b':') => text.get(word.len() + 1) == Some(&b':'),
        _ => true,
    }
}

/// Whether a line whose text is `line`, past its indentation, opens a level for the next: it
/// starts with a keyword that opens a block or a middle word, or ends with `do`, `{`, `(`,
/// `[` or a block's parameters. For the answer past the budget, which reads only the line
/// before.
pub(super) fn opens(line: &[u8]) -> bool {
    const OPENING: [&[u8]; 15] = [
        b"def", b"class", b"module", b"begin", b"if", b"unless", b"while", b"until", b"for",
        b"case", b"else", b"elsif", b"when", b"rescue", b"ensure",
    ];
    if OPENING.iter().any(|word| is_keyword_at(line, word)) {
        return !line.trim_ascii_end().ends_with(b"end");
    }
    let code = line.trim_ascii_end();
    let code = match code.iter().rposition(|&byte| byte == b'|') {
        // A block's parameters, as `do |x|`.
        Some(bar) if code.ends_with(b"|") => {
            let params = &code[..bar];
            match params.iter().rposition(|&byte| byte == b'|') {
                Some(first) => params[..first].trim_ascii_end(),
                None => code,
            }
        }
        _ => code,
    };
    code.ends_with(b"{")
        || code.ends_with(b"(")
        || code.ends_with(b"[")
        || (code.ends_with(b"do") && (code.len() == 2 || !is_word_byte(code[code.len() - 3])))
}

/// Whether a line that starts with `head` goes back a level: it starts with a closer, `end`
/// or a middle word.
pub(super) fn closes(head: &[u8]) -> bool {
    matches!(head.first(), Some(b')' | b']' | b'}')) || starts_with_closing_word(head)
}

/// Whether a line whose text, past its indentation, starts with `head` starts with a word
/// that `RET` reindents the line by as it leaves it (ADR 0215): `end` or a middle word.
pub(crate) fn starts_with_closing_word(head: &[u8]) -> bool {
    CLOSING_WORDS.iter().any(|word| is_keyword_at(head, word))
}

/// Whether `text`, the part of a line before a cursor, holds a word that may open a block
/// that `end` closes, as a word of its own: a check before the lexer reads the line, so that
/// `RET` after a line with none reads nothing more (ADR 0217). It may say so of a word in a
/// string or of a modifier; the lexer tells.
pub(crate) fn may_open(text: &[u8]) -> bool {
    const OPENERS: [&[u8]; 11] = [
        b"def", b"class", b"module", b"begin", b"case", b"do", b"if", b"unless", b"while",
        b"until", b"for",
    ];
    text.iter().enumerate().any(|(at, &byte)| {
        matches!(byte, b'b' | b'c' | b'd' | b'f' | b'i' | b'm' | b'u' | b'w')
            && (at == 0 || !is_word_byte(text[at - 1]))
            && OPENERS
                .iter()
                .any(|word| starts_with_word(&text[at..], word))
    })
}
