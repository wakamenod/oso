//! What Bash's rules read from one line alone (ADR 0215): the reserved words a line starts
//! with, whether it is an anchor, whether it opens or closes a level for the answer past the
//! budget, and whether `RET` reindents the line it leaves.
//!
//! Must not depend on: `buffer`, or the lexer's state; it reads one line's text.

/// The words that, first on a line, go back to the block they are in: those that close one
/// and those that start a new part of it, and `;;`.
const CLOSING_WORDS: [&[u8]; 8] = [
    b"fi", b"done", b"esac", b"else", b"elif", b"then", b"do", b";;",
];

/// Whether `byte` ends a word: a blank, a line's end (which an anchor's head, read from the
/// buffer, holds), or one of the bytes that make up an operator.
pub(super) fn ends_word(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\r' | b'\n' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>'
    )
}

/// Whether `text` starts with the reserved word `word`, a word of its own: `fi` in `fi;` or
/// `fi )`, not in `file` or `fi=1`. `{` needs a blank or the line's end after it, as Bash
/// reads it.
pub(super) fn is_keyword_at(text: &[u8], word: &[u8]) -> bool {
    if !text.starts_with(word) {
        return false;
    }
    match text.get(word.len()) {
        None => true,
        Some(&byte) if word == b"{" => matches!(byte, b' ' | b'\t' | b'\r'),
        Some(&byte) => ends_word(byte),
    }
}

/// Whether a line whose text, past its indentation, starts with `head` starts with a word
/// that `RET` reindents the line by as it leaves it (ADR 0215).
pub(crate) fn starts_with_closing_word(head: &[u8]) -> bool {
    CLOSING_WORDS.iter().any(|word| is_keyword_at(head, word))
}

/// Bash's reserved words.
const RESERVED: [&[u8]; 21] = [
    b"if",
    b"then",
    b"elif",
    b"else",
    b"fi",
    b"case",
    b"in",
    b"esac",
    b"for",
    b"select",
    b"while",
    b"until",
    b"do",
    b"done",
    b"function",
    b"time",
    b"coproc",
    b"{",
    b"}",
    b"[[",
    b"]]",
];

/// Whether a line that is the one word `word` is read as code wherever it stands: it starts
/// with a reserved word, or with an operator's byte.
pub(super) fn is_code_word(word: &[u8]) -> bool {
    word.first().is_some_and(|&byte| ends_word(byte))
        || RESERVED
            .iter()
            .any(|reserved| is_keyword_at(word, reserved))
}

/// Whether a line at column 0 that starts with `line` is an anchor: a function's head, as
/// `f() {` or `function f`, or what closes a block at the top: `}`, `fi`, `done` or `esac`.
pub(super) fn is_anchor(line: &[u8]) -> bool {
    match line.first() {
        Some(b'}') => is_keyword_at(line, b"}"),
        Some(b'f') if is_keyword_at(line, b"fi") || is_keyword_at(line, b"function") => true,
        Some(b'd') if is_keyword_at(line, b"done") => true,
        Some(b'e') if is_keyword_at(line, b"esac") => true,
        Some(&byte) if byte.is_ascii_alphabetic() || byte == b'_' => is_function_head(line),
        _ => false,
    }
}

/// Whether `line` starts with a function's name and `()`.
fn is_function_head(line: &[u8]) -> bool {
    let name = line
        .iter()
        .take_while(|&&byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':')
        })
        .count();
    let rest = line[name..].trim_ascii_start();
    let Some(rest) = rest.strip_prefix(b"(") else {
        return false;
    };
    name > 0 && rest.trim_ascii_start().starts_with(b")")
}

/// The words that, first on a line, open a block whose body may start on a later line.
const OPENING: [&[u8]; 7] = [
    b"if", b"while", b"until", b"for", b"select", b"case", b"else",
];

/// `line` without a comment at its end: from a `#` that starts a word. Quotes are not read,
/// as this is for the answer past the budget alone.
fn without_comment(line: &[u8]) -> &[u8] {
    let comment = line
        .iter()
        .enumerate()
        .position(|(at, &byte)| byte == b'#' && (at == 0 || matches!(line[at - 1], b' ' | b'\t')));
    &line[..comment.unwrap_or(line.len())]
}

/// Whether a line whose text is `line`, past its indentation, opens a level for the next: it
/// ends with `then`, `do`, `in`, `{` or `(`, or a case's pattern, or starts with a word that
/// opens a block and does not close it on the line. For the answer past the budget, which
/// reads only the line before.
pub(super) fn opens(line: &[u8]) -> bool {
    let code = without_comment(line).trim_ascii_end();
    if OPENING.iter().any(|word| is_keyword_at(code, word)) {
        return !(code.ends_with(b"fi") || code.ends_with(b"done") || code.ends_with(b"esac"));
    }
    let last = code
        .iter()
        .rposition(|&byte| ends_word(byte) && !matches!(byte, b'(' | b')'))
        .map_or(code, |at| &code[at + 1..]);
    matches!(last, b"then" | b"do" | b"in" | b"{")
        || code.ends_with(b"(")
        || (code.ends_with(b")") && !code.contains(&b'('))
}

/// Whether a line that starts with `head` goes back a level: it starts with `}`, `)` or a
/// word of [`CLOSING_WORDS`] but `;;`.
pub(super) fn closes(head: &[u8]) -> bool {
    head.first() == Some(&b')')
        || is_keyword_at(head, b"}")
        || (starts_with_closing_word(head) && !head.starts_with(b";;"))
}

/// Whether a line whose text is `line`, past its indentation, ends a case's pattern's
/// commands below the pattern, so that the next line, a pattern, goes back a level: it ends
/// with `;;`, `;&` or `;;&`, and holds no `)` that could be a pattern's on its own line.
pub(super) fn ends_pattern(line: &[u8]) -> bool {
    let code = without_comment(line).trim_ascii_end();
    (code.ends_with(b";;") || code.ends_with(b";&")) && !code.contains(&b')')
}
