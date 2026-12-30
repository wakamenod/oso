//! What OCaml's comments, quoted strings and character literals are on one line (ADR 0378): a comment
//! nests and passes the strings in it, `{id|` opens a string that only its `|id}` ends, and a `'` may
//! be part of a name or start a type variable's.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use std::ops::Range;

use super::haskell::{character, in_name};
use super::{Kind, find, string_end};

const OPEN: &[u8] = b"(*";
const CLOSE: &[u8] = b"*)";

/// The comment, quoted string or character literal that starts at `at` of `line`, a line with no line
/// break. A comment that is not closed there goes to its end, and a quoted string is none.
pub(super) fn special(line: &[u8], at: usize) -> Option<(Range<usize>, Kind)> {
    if line[at..].starts_with(OPEN) {
        return Some((at..comment(line, at + OPEN.len(), 1).0, Kind::Comment));
    }
    literal(line, at).map(|end| (at..end, Kind::Str))
}

/// How many comments are open after `line`, `depth` of them before it.
pub(in crate::sexp) fn open_after(line: &[u8], depth: usize) -> usize {
    let (mut at, mut depth) = comment(line, 0, depth);
    while at < line.len() {
        if line[at..].starts_with(OPEN) {
            (at, depth) = comment(line, at + OPEN.len(), 1);
        } else {
            at = text(line, at).unwrap_or(at + 1);
        }
    }
    depth
}

/// Where the comments open at `at`, `depth` of them, end on `line`, and how many are open there: its
/// end, if they are not closed.
fn comment(line: &[u8], mut at: usize, mut depth: usize) -> (usize, usize) {
    while depth > 0 && at < line.len() {
        let rest = &line[at..];
        if rest.starts_with(OPEN) {
            depth += 1;
            at += OPEN.len();
        } else if rest.starts_with(CLOSE) {
            depth -= 1;
            at += CLOSE.len();
        } else {
            at = text(line, at).unwrap_or(at + 1);
        }
    }
    (at, depth)
}

/// Where the string of any kind or the character literal that starts at `at` ends, if one does.
fn text(line: &[u8], at: usize) -> Option<usize> {
    if line[at] == b'"' {
        string_end(line, at, b'"', true)
    } else {
        literal(line, at)
    }
}

/// Where the quoted string or the character literal that starts at `at` ends, if one does.
fn literal(line: &[u8], at: usize) -> Option<usize> {
    let rest = &line[at..];
    let len = match rest[0] {
        b'{' => quoted(rest)?,
        b'\'' if at == 0 || !in_name(line[at - 1]) => character(rest)?,
        _ => return None,
    };
    Some(at + len)
}

/// How long the quoted string `rest` starts with is: `{id|…|id}`, and an extension's, `{%name|…|}` or
/// `{%name id|…|id}`.
fn quoted(rest: &[u8]) -> Option<usize> {
    let mut at = 1;
    if rest.get(at) == Some(&b'%') {
        at += run(&rest[at..], |b| b == b'%');
        at += run(&rest[at..], |b| in_name(b) || b == b'.');
        at += run(&rest[at..], |b| matches!(b, b' ' | b'\t'));
    }
    let id = &rest[at..];
    let id = &id[..run(id, |b| b.is_ascii_lowercase() || b == b'_')];
    let text = at + id.len() + 1;
    if rest.get(text - 1) != Some(&b'|') {
        return None;
    }
    let close = [b"|", id, b"}"].concat();
    find(&rest[text..], &close).map(|end| text + end + close.len())
}

/// How many bytes `text` starts with that are `wanted`.
fn run(text: &[u8], wanted: impl Fn(u8) -> bool) -> usize {
    text.iter().take_while(|&&b| wanted(b)).count()
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Table, lex};
    use super::open_after;
    use Kind::{Code, Comment, Str};

    fn runs(line: &str) -> Vec<(&str, Kind)> {
        let mut out = Vec::new();
        lex(Table::Ocaml, line.as_bytes(), 0, &mut out);
        out.into_iter()
            .map(|(range, kind)| (&line[range], kind))
            .collect()
    }

    #[test]
    fn comments_nest_and_pass_their_strings() {
        assert_eq!(
            runs("a (* ( (* b *) \"*)\" '\"' don't {x|*)|x} *) c (** d *)\n"),
            [
                ("a ", Code),
                ("(* ( (* b *) \"*)\" '\"' don't {x|*)|x} *)", Comment),
                (" c ", Code),
                ("(** d *)", Comment),
                ("\n", Code)
            ]
        );
        assert_eq!(
            runs("a (* (* *) b"),
            [("a ", Code), ("(* (* *) b", Comment)]
        );
        // The operator needs its blanks: without them it is a comment's start.
        assert_eq!(runs("( * ) a"), [("( * ) a", Code)]);
        assert_eq!(runs("(*) a"), [("(*) a", Comment)]);
        assert_eq!(runs("(**) a"), [("(**)", Comment), (" a", Code)]);
    }

    #[test]
    fn a_quoted_string_ends_at_its_own_name_alone() {
        for literal in [
            "{|a|}",
            "{|(* \" |}",
            "{x|a |} |y} b|x}",
            "{a_b||a_b}",
            "{%sql|a|}",
            "{%%M.sql x|a|}|x}",
        ] {
            let line = format!("f {literal} (");
            assert_eq!(runs(&line), [("f ", Code), (literal, Str), (" (", Code)]);
        }
        for code in [
            "{ a | b }",
            "{a = 1}",
            "{X|a|X}",
            "{|a",
            "{x|a|}",
            "{",
            "{%",
        ] {
            assert_eq!(runs(code), [(code, Code)]);
        }
    }

    #[test]
    fn a_quote_is_a_characters_only_around_one() {
        for literal in [
            "'a'", "'('", "'\"'", r"'\''", r"'\\'", r"'\n'", r"'\x41'", r"'\065'",
        ] {
            let line = format!("f {literal} (");
            assert_eq!(runs(&line), [("f ", Code), (literal, Str), (" (", Code)]);
        }
        for code in ["f' x'", "a'b'c", "'a t", "('a, 'b) t", "'"] {
            assert_eq!(runs(code), [(code, Code)]);
        }
    }

    #[test]
    fn what_is_open_after_a_line_is_counted() {
        for (line, before, after) in [
            ("a", 0, 0),
            ("a (* b", 0, 1),
            ("(* (* b", 0, 2),
            ("b *) c", 2, 1),
            ("b *) c (* d", 1, 1),
            ("\"(*\" '\"' {|(*|}", 0, 0),
            ("\"*)\" b", 1, 1),
            ("", 1, 1),
        ] {
            assert_eq!(open_after(line.as_bytes(), before), after, "{line}");
        }
    }
}
