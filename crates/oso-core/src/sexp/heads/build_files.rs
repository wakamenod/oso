//! The heads of a Dockerfile's stages and a Justfile's recipes (ADR 0349). A Makefile's rules
//! are told by `indent`, whose keys need them too.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::{after_word, blanks, word_byte};

/// A stage: `FROM`, in any case, and what it starts from.
pub(super) fn from(text: &[u8]) -> bool {
    text.split_at_checked(4).is_some_and(|(word, rest)| {
        word.eq_ignore_ascii_case(b"FROM")
            && rest.first().is_some_and(|&b| b == b' ' || b == b'\t')
            && !blanks(rest).is_empty()
    })
}

/// A recipe's header: its name, after `@` or not, its parameters and a `:` that is no `:=`. A
/// default value's string or backticks may hold one.
pub(super) fn recipe(text: &[u8]) -> bool {
    let text = text.strip_prefix(b"@").unwrap_or(text);
    let name = |b: u8| word_byte(b) || b == b'-';
    let starts = text
        .first()
        .is_some_and(|&b| word_byte(b) && !b.is_ascii_digit());
    let length = text.iter().take_while(|&&b| name(b)).count();
    if !starts || after_word(text, b"import").is_some_and(|rest| !rest.starts_with(b":")) {
        return false;
    }
    let mut quote = None;
    for (at, &b) in text.iter().enumerate().skip(length) {
        match (quote, b) {
            (Some(open), _) if b == open => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'' | b'`') => quote = Some(b),
            (None, b'#') => return false,
            (None, b':') => return text.get(at + 1) != Some(&b'='),
            _ => {}
        }
    }
    false
}
