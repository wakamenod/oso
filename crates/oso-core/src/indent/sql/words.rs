//! The words SQL's indentation rules go by.
//!
//! Must not depend on: anything but the pieces' reader's types; it sees one word at a time, or a
//! line's bytes.

use crate::indent::pass::is_word_byte;
use crate::sql::Token;

/// The longest word the rules know.
const LONGEST: usize = 12;

/// A word in lower case, or nothing if it is longer than any the rules know or no word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Lower {
    bytes: [u8; LONGEST],
    len: usize,
}

impl Lower {
    /// The word that a piece `text` of the kind `token` is.
    pub(super) fn of(text: &str, token: Token) -> Self {
        match token {
            Token::Keyword
            | Token::Create
            | Token::Defines(_)
            | Token::Type
            | Token::Constant
            | Token::Name => Self::new(text.as_bytes()),
            // `IF(` and `VALUES(`, with no blank between.
            Token::Function => Some(Self::new(text.as_bytes()))
                .filter(|word| matches!(word.as_str(), "if" | "while" | "values"))
                .unwrap_or_default(),
            _ => Self::default(),
        }
    }

    fn new(text: &[u8]) -> Self {
        let mut bytes = [0; LONGEST];
        let Some(lower) = bytes.get_mut(..text.len()) else {
            return Self::default();
        };
        lower.copy_from_slice(text);
        lower.make_ascii_lowercase();
        Self {
            bytes,
            len: text.len(),
        }
    }

    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

/// Whether a statement that starts with `word` is a query, or changes a table as one.
pub(super) fn is_query(word: &str) -> bool {
    matches!(
        word,
        "select"
            | "with"
            | "values"
            | "insert"
            | "update"
            | "delete"
            | "merge"
            | "replace"
            | "perform"
    )
}

/// Whether the query in a statement that starts with `word` goes one level in from it.
pub(super) fn opens_query_inside(word: &str) -> bool {
    matches!(word, "for" | "foreach" | "return" | "open" | "declare")
}

/// Whether `word`, with `next` after it, starts a clause of a query.
pub(super) fn is_clause(word: &str, next: &str) -> bool {
    match word {
        "select" | "from" | "where" | "join" | "inner" | "left" | "right" | "full" | "cross"
        | "natural" | "straight_join" | "group" | "order" | "having" | "limit" | "offset"
        | "fetch" | "union" | "intersect" | "except" | "minus" | "values" | "set" | "returning"
        | "window" | "qualify" | "into" | "insert" | "update" | "delete" => true,
        "on" => matches!(next, "conflict" | "duplicate"),
        "for" => matches!(next, "update" | "share" | "no" | "key"),
        _ => false,
    }
}

/// Whether `word` opens, parts or closes a block or a `CASE`.
pub(super) fn is_block_word(word: &str) -> bool {
    matches!(
        word,
        "begin"
            | "end"
            | "case"
            | "when"
            | "then"
            | "else"
            | "elsif"
            | "elseif"
            | "loop"
            | "do"
            | "until"
            | "exception"
            | "using"
    )
}

/// The first word of `line`, past its blanks, and what follows it.
fn first_word(line: &[u8]) -> (Lower, &[u8]) {
    let line = line.trim_ascii_start();
    let len = line.iter().take_while(|&&byte| is_word_byte(byte)).count();
    (Lower::new(&line[..len]), &line[len..])
}

/// Whether a line that starts with `text` starts with a word that `RET` puts in its place as it
/// leaves the line: a clause's, or a block's.
pub(crate) fn starts_with_closing_word(text: &[u8]) -> bool {
    let (word, rest) = first_word(text);
    let (next, _) = first_word(rest);
    is_block_word(word.as_str()) || is_clause(word.as_str(), next.as_str())
}

/// Whether what follows `line` goes one level in from it, by its end alone.
pub(super) fn opens(line: &[u8]) -> bool {
    let line = line.trim_ascii_end();
    let len = line
        .iter()
        .rev()
        .take_while(|&&byte| is_word_byte(byte))
        .count();
    let last = Lower::new(&line[line.len() - len..]);
    line.ends_with(b"(")
        || matches!(
            last.as_str(),
            "begin" | "then" | "else" | "loop" | "do" | "declare" | "case"
        )
}

/// Whether a line that starts with `head` goes one level out from what it closes.
pub(super) fn closes(head: &[u8]) -> bool {
    head.starts_with(b")") || matches!(first_word(head).0.as_str(), "end" | "else")
}
