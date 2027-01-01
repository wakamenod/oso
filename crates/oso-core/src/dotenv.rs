//! What one line of a `.env` file holds, for its colours alone (ADR 0385).
//!
//! Must not depend on: `buffer`, `editor`, `syntax` or a rope; a plain function over one line.
//!
//! - Such a file may hold secrets, so nothing keeps what this finds: the window asks for the rows in
//!   view as it draws them.
//! - Each line is read by itself. A value in quotes that goes on over lines is read as its first line
//!   alone, and its next lines as any others.
//! - A value is one piece, whatever is in it: that it is a number or names a variable is not told.

use std::ops::Range;

/// What a piece of a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Comment,
    /// `export`, before a name.
    Export,
    Name,
    /// A value, with its quotes, whatever is in it.
    Value,
}

/// The longest line read; a longer one has no pieces.
pub const MAX_LINE: usize = 16 << 10;

/// Gives `piece` what `line`, without its line break, holds: ascending and apart.
pub fn pieces(line: &str, mut piece: impl FnMut(Range<usize>, Piece)) {
    let text = line.as_bytes();
    if text.len() > MAX_LINE {
        return;
    }
    let mut at = past(text, 0, is_blank);
    if text.get(at) == Some(&b'#') {
        return piece(at..text.len(), Piece::Comment);
    }
    let word = past(text, at, is_name);
    let after = past(text, word, is_blank);
    let exports = &text[at..word] == b"export" && after > word && text.get(after) != Some(&b'=');
    let export = at..word;
    if exports {
        at = after;
    }
    let name = at..past(text, at, is_name);
    let sign = past(text, name.end, is_blank);
    let starts = text
        .get(at)
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_');
    if !starts || text.get(sign) != Some(&b'=') {
        return;
    }
    if exports {
        piece(export, Piece::Export);
    }
    piece(name, Piece::Name);
    let value = past(text, sign + 1, is_blank);
    let end = value_end(text, value);
    if end > value {
        piece(value..end, Piece::Value);
    }
    let comment = past(text, end, is_blank);
    if text.get(comment) == Some(&b'#') && comment > sign + 1 {
        piece(comment..text.len(), Piece::Comment);
    }
}

/// Where the value that starts at `start` ends: past its closing quote, or the line's end if none
/// closes it; without quotes, before a comment or the blanks at the line's end.
fn value_end(text: &[u8], start: usize) -> usize {
    match text.get(start) {
        Some(&quote @ (b'"' | b'\'' | b'`')) => {
            let mut at = start + 1;
            while let Some(&byte) = text.get(at) {
                if byte == quote {
                    return at + 1;
                }
                at += if byte == b'\\' && quote == b'"' { 2 } else { 1 };
            }
            text.len()
        }
        // `KEY= # a comment`.
        Some(b'#') if text[start - 1] != b'=' => start,
        _ => {
            let rest = &text[start..];
            let comment = rest
                .windows(2)
                .position(|pair| is_blank(pair[0]) && pair[1] == b'#')
                .unwrap_or(rest.len());
            let kept = rest[..comment]
                .iter()
                .rposition(|&byte| !is_blank(byte) && byte != b'\r');
            start + kept.map_or(0, |last| last + 1)
        }
    }
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// Where the bytes that `is` holds for end, from `at` on.
fn past(text: &[u8], at: usize, is: impl Fn(u8) -> bool) -> usize {
    let len = text[at..].iter().position(|&byte| !is(byte));
    len.map_or(text.len(), |len| at + len)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::Piece::{self, Comment, Export, Name, Value};
    use super::{MAX_LINE, pieces};

    fn read(line: &str) -> Vec<(&str, Piece)> {
        let mut found = Vec::new();
        pieces(line, |range, what| found.push((&line[range], what)));
        found
    }

    #[test]
    fn a_line_is_a_name_and_a_value() {
        assert_eq!(read("PORT=3000"), [("PORT", Name), ("3000", Value)]);
        assert_eq!(read("  A = b c  "), [("A", Name), ("b c", Value)]);
        assert_eq!(read("EMPTY="), [("EMPTY", Name)]);
        assert_eq!(
            read("export A='x # y' # z"),
            [
                ("export", Export),
                ("A", Name),
                ("'x # y'", Value),
                ("# z", Comment)
            ]
        );
        assert_eq!(read("export=1"), [("export", Name), ("1", Value)]);
        assert_eq!(read("export =1"), [("export", Name), ("1", Value)]);
    }

    #[test]
    fn a_comment_starts_a_line_or_follows_a_blank() {
        assert_eq!(read("  # A=1"), [("# A=1", Comment)]);
        assert_eq!(read("A=b#c"), [("A", Name), ("b#c", Value)]);
        assert_eq!(read("A=#c"), [("A", Name), ("#c", Value)]);
        assert_eq!(read("A= # c"), [("A", Name), ("# c", Comment)]);
        assert_eq!(
            read("A=b # c"),
            [("A", Name), ("b", Value), ("# c", Comment)]
        );
    }

    #[test]
    fn a_quote_ends_at_its_like_or_at_the_end_of_the_line() {
        assert_eq!(read(r#"A="x\"y" "#), [("A", Name), (r#""x\"y""#, Value)]);
        assert_eq!(
            read(r"A='x\' #"),
            [("A", Name), (r"'x\'", Value), ("#", Comment)]
        );
        assert_eq!(
            read("A=\"-----BEGIN"),
            [("A", Name), ("\"-----BEGIN", Value)]
        );
        assert_eq!(read("A=\"\\"), [("A", Name), ("\"\\", Value)]);
    }

    #[test]
    fn what_is_no_assignment_is_plain() {
        for line in [
            "",
            "   ",
            "word",
            "two words",
            "1A=x",
            "=x",
            "-----END KEY-----",
            "export",
            "export A",
        ] {
            assert_eq!(read(line), [], "{line:?}");
        }
        let long = format!("A={}", "x".repeat(MAX_LINE));
        assert_eq!(read(&long), []);
    }

    /// What a value is must not show by its colour.
    #[test]
    fn a_value_is_one_piece_whatever_is_in_it() {
        for value in [
            "1",
            "true",
            "abc",
            "${HOME}/x",
            "\"${A}\"",
            "postgres://a:b@c/d",
        ] {
            let line = format!("A={value}");
            assert_eq!(read(&line), [("A", Name), (value, Value)]);
        }
    }

    proptest! {
        #[test]
        fn pieces_ascend_apart_and_on_characters(line in "[ A-Za-z=#\"'`\\\\é\t$]{0,40}") {
            let mut end = 0;
            pieces(&line, |range, _| {
                assert!(end <= range.start && range.start < range.end, "{line:?}");
                assert!(line.get(range.clone()).is_some(), "{line:?}");
                end = range.end;
            });
        }
    }
}
