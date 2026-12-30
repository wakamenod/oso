//! OCaml's tokens, as far as its indentation rules care (ADR 0378).
//!
//! Must not depend on: the rules; they call this with a line's bytes.

use crate::indent::pass::{is_word_byte, starts_with_word};

/// The longest name of a quoted string, as in the grammar's copy: a longer one starts no string.
const MAX_ID: usize = 255;

/// The first token of some code, with its length in bytes where that is not fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// `(*`.
    Comment,
    /// `"`.
    Str,
    /// `{id|`, or an extension's `{%name id|`: its length, and where in it the name starts.
    Quoted {
        len: usize,
        id: usize,
    },
    Word(usize),
    /// `(`, `[`, `{` and their kin.
    Open(usize),
    /// `[@@` or `[@@@`: what follows an item, or stands between items.
    Attribute(usize),
    Close(usize),
    /// `;`.
    Semicolon,
    /// `;;`.
    End,
    Comma,
    /// `|` alone.
    Bar,
    /// `->`.
    Arrow,
    /// `=` alone, or what gives a value as it does: `+=`, `:=` and `<-`.
    Equals(usize),
    /// `:` alone.
    Colon,
    Operator(usize),
    /// A character, or what is none of these.
    Other(usize),
}

/// The words that start an item of a structure, a signature or an object, but for `let` and `and`.
const ITEMS: &[&[u8]] = &[
    b"type",
    b"module",
    b"val",
    b"open",
    b"include",
    b"exception",
    b"external",
    b"class",
    b"method",
    b"inherit",
    b"initializer",
    b"constraint",
];

/// The words that stand between two operands, or before one that must follow.
const OPERATORS: &[&[u8]] = &[
    b"when", b"as", b"to", b"downto", b"mod", b"land", b"lor", b"lxor", b"lsl", b"lsr", b"asr",
    b"or",
];

/// Whether `word` starts an item. `let` and `and` do too, and are told apart by the rules.
pub(super) fn is_item(word: &[u8]) -> bool {
    ITEMS.contains(&word)
}

/// Whether `word` is `binder`, `let` or `and`, or one with an operator or an extension, as `let*`.
pub(super) fn is_binding(word: &[u8], binder: &[u8]) -> bool {
    word.strip_prefix(binder)
        .is_some_and(|rest| rest.first().is_none_or(|&byte| is_operator_byte(byte)))
}

pub(super) fn is_operator_word(word: &[u8]) -> bool {
    OPERATORS.contains(&word)
}

/// Whether a line whose text starts with `head` starts with what `RET` puts in its place as it leaves
/// the line (ADR 0215).
pub(crate) fn starts_with_closing_word(head: &[u8]) -> bool {
    const WORDS: &[&[u8]] = &[
        b"end", b"done", b"in", b"then", b"else", b"with", b"and", b"do",
    ];
    WORDS.iter().any(|word| is_word(head, word))
        || (!head.is_empty()
            && matches!(next_token(head), Token::Bar | Token::Semicolon | Token::End))
}

/// Whether `line` tells where a generated file's next lines come from: `# 12 "parser.mly"`.
pub(super) fn is_directive(line: &[u8]) -> bool {
    line.strip_prefix(b"#")
        .and_then(|rest| rest.trim_ascii_start().first())
        .is_some_and(u8::is_ascii_digit)
}

/// Whether `text` starts with the word `word`, and no `'` makes it a longer name.
pub(super) fn is_word(text: &[u8], word: &[u8]) -> bool {
    starts_with_word(text, word) && text.get(word.len()) != Some(&b'\'')
}

fn is_operator_byte(byte: u8) -> bool {
    b"!$%&*+-./:<=>?@^|~#".contains(&byte)
}

/// The token `text`, which is not empty and starts with no blank, starts with.
pub(super) fn next_token(text: &[u8]) -> Token {
    let first = text[0];
    if is_word_byte(first) {
        let len = count(text, |byte| is_word_byte(byte) || byte == b'\'');
        // `let*`, `and+` and `let%name` are one word.
        let more = if matches!(&text[..len], b"let" | b"and") {
            count(&text[len..], is_operator_byte)
        } else {
            0
        };
        return Token::Word(len + more);
    }
    let second = text.get(1).copied();
    match (first, second) {
        (b'(', Some(b'*')) => return Token::Comment,
        (b'[', Some(b'@')) if text.starts_with(b"[@@") => {
            return Token::Attribute(1 + count(&text[1..], |byte| byte == b'@'));
        }
        // An extension or an attribute: `[%expect`, `[@inline`.
        (b'[', Some(b'%' | b'@')) => {
            let len = 1 + count(&text[1..], |byte| matches!(byte, b'%' | b'@'));
            let name = count(&text[len..], |byte| is_word_byte(byte) || byte == b'.');
            return Token::Open(len + name);
        }
        (b'[', Some(b'|')) | (b'{', Some(b'<')) => return Token::Open(2),
        (b'|', Some(b']')) | (b'>', Some(b'}')) => return Token::Close(2),
        (b'{', _) => return quoted(text).unwrap_or(Token::Open(1)),
        (b'(' | b'[', _) => return Token::Open(1),
        (b')' | b']' | b'}', _) => return Token::Close(1),
        (b';', Some(b';')) => return Token::End,
        (b';', _) => return Token::Semicolon,
        (b',', _) => return Token::Comma,
        (b'"', _) => return Token::Str,
        (b'\'', _) => return Token::Other(character(text)),
        // An argument's label, or a variant's name.
        (b'~' | b'?', Some(byte)) if is_word_byte(byte) => {
            let len = 1 + count(&text[1..], is_word_byte);
            return Token::Other(len + usize::from(text.get(len) == Some(&b':')));
        }
        (b'~' | b'?', Some(b'(')) | (b'`' | b'!', _) => return Token::Other(1),
        _ => {}
    }
    // `[|a|]` ends in a bracket, not in an operator.
    let mut len = count(text, is_operator_byte);
    if len > 1 && text[len - 1] == b'|' && text.get(len) == Some(&b']') {
        len -= 1;
    }
    match &text[..len] {
        b"" | b"." => Token::Other(1),
        b".." => Token::Other(2),
        b"|" => Token::Bar,
        b"->" => Token::Arrow,
        b"=" | b"+=" | b":=" | b"<-" => Token::Equals(len),
        b":" => Token::Colon,
        _ => Token::Operator(len),
    }
}

/// How many bytes `text` starts with that are `wanted`.
fn count(text: &[u8], wanted: impl Fn(u8) -> bool) -> usize {
    text.iter().take_while(|&&byte| wanted(byte)).count()
}

/// The opener of a quoted string `text` starts with, if it does.
fn quoted(text: &[u8]) -> Option<Token> {
    let mut id = 1;
    if text.get(id) == Some(&b'%') {
        id += count(&text[id..], |byte| byte == b'%');
        id += count(&text[id..], |byte| is_word_byte(byte) || byte == b'.');
        id += count(&text[id..], |byte| matches!(byte, b' ' | b'\t'));
    }
    let len = count(&text[id..], |byte| {
        byte.is_ascii_lowercase() || byte == b'_'
    });
    let bar = text.get(id + len) == Some(&b'|') && len <= MAX_ID;
    bar.then_some(Token::Quoted {
        len: id + len + 1,
        id,
    })
}

/// How long the character `text` starts with is; 1 for a `'` that starts none, as in `'a list`.
pub(super) fn character(text: &[u8]) -> usize {
    match text.get(1) {
        Some(b'\\') => {
            // `'\''` and `'\\'`: what follows the `\` never ends it.
            let rest = text.get(3..).unwrap_or_default();
            let end = rest.iter().take(8).position(|&byte| byte == b'\'');
            end.map_or(1, |end| end + 4)
        }
        Some(&byte) if byte != b'\'' => {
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
