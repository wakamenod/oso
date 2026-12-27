//! Objective-C's heads (ADR 0364): what lasts to its `@end`, the methods in it, and C's.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::{Ends, Head, c, keyword};

/// What lasts to its `@end`.
const CONTAINERS: &[&[u8]] = &[b"@interface", b"@implementation", b"@protocol"];

/// The head that `text` starts, with `indent` blanks before it and `last` as its last byte.
pub(super) fn head(text: &[u8], last: Option<u8>, indent: usize) -> Option<Head> {
    if indent != 0 {
        return None;
    }
    let (level, ends) = if keyword(text, CONTAINERS) {
        // `@protocol A;` and `@protocol(A)` name one.
        let names = last == Some(b';') || text.starts_with(b"@protocol(");
        (!names).then_some((0, Ends::AtEnd))?
    } else {
        // What holds a method or a function is a level above it, with no indentation to say so.
        let found = is_method(text) || (c::declares(text, last) && !stands_above(text, last));
        found.then_some((1, Ends::Braces))?
    };
    Some(Head {
        indent,
        level,
        ends,
    })
}

/// Whether `text` starts a method: `- (void)a`, `+(id)a:`, `- a`.
fn is_method(text: &[u8]) -> bool {
    let [b'-' | b'+', rest @ ..] = text else {
        return false;
    };
    let name = rest.trim_ascii_start();
    let named = (name.first()).is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_');
    name.starts_with(b"(") || (named && name.len() < rest.len())
}

/// Whether `text` ends what a container starts.
pub(in crate::sexp) fn is_end(text: &[u8]) -> bool {
    keyword(text, &[b"@end"])
}

/// Whether `text` is a macro alone, which says something of what is below it, as
/// `API_AVAILABLE(ios(13.0))`, or of the lines up to its fellow, as `NS_ASSUME_NONNULL_BEGIN`.
pub(in crate::sexp) fn stands_above(text: &[u8], last: Option<u8>) -> bool {
    let word = (text.iter())
        .take_while(|&&b| b == b'_' || b.is_ascii_uppercase() || b.is_ascii_digit())
        .count();
    let rest = &text[word..];
    let attribute = text.starts_with(b"__attribute__");
    let called = (word > 1 && rest.starts_with(b"(")) || attribute;
    (called && last == Some(b')')) || (word > 1 && rest.trim_ascii().is_empty())
}
