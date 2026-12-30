//! What Haskell's comments and character literals are on one line (ADR 0375), where its marks mean
//! more than one thing: `--` may be part of an operator, `{-` nests, and `'` may be part of a name.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use std::ops::Range;

use super::Kind;

/// Whether `b` may be in an operator: a `--` beside one is part of it, as in `-->` and `|--`.
pub(in crate::sexp) fn is_operator(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'*'
            | b'+'
            | b'.'
            | b'/'
            | b'<'
            | b'='
            | b'>'
            | b'?'
            | b'@'
            | b'\\'
            | b'^'
            | b'|'
            | b'-'
            | b'~'
            | b':'
    )
}

/// The comment or character literal that starts at `at` of `line`, a line with no line break.
pub(super) fn special(line: &[u8], at: usize) -> Option<(Range<usize>, Kind)> {
    let rest = &line[at..];
    let before = at.checked_sub(1).map(|before| line[before]);
    match rest[0] {
        b'{' if rest.starts_with(b"{-") => Some((at..at + block(rest), Kind::Comment)),
        b'-' if !before.is_some_and(is_operator) => {
            let dashes = rest.iter().take_while(|&&b| b == b'-').count();
            let comment = dashes > 1 && !rest.get(dashes).is_some_and(|&b| is_operator(b));
            comment.then_some((at..line.len(), Kind::Comment))
        }
        b'\'' if !before.is_some_and(in_name) => {
            character(rest).map(|len| (at..at + len, Kind::Str))
        }
        _ => None,
    }
}

/// Whether `b` may be in a name, after which a `'` belongs to it.
pub(in crate::sexp) fn in_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'\'') || !b.is_ascii()
}

/// How long the block comment `rest` starts with is, those in it counted, or all of `rest` if it is
/// not closed there.
fn block(rest: &[u8]) -> usize {
    let (mut at, mut depth) = (0, 0usize);
    while at < rest.len() {
        if rest[at..].starts_with(b"{-") {
            depth += 1;
            at += 2;
        } else if rest[at..].starts_with(b"-}") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    rest.len()
}

/// How long the character literal `rest` starts with is: one character or an escape between two
/// quotes. Else the `'` promotes a constructor or names one, and closes nothing.
pub(super) fn character(rest: &[u8]) -> Option<usize> {
    /// The longest escape, `'\1114111'` with its quotes, and room for zeros before it.
    const LONGEST: usize = 16;
    let text = &rest[1..];
    let len = match *text.first()? {
        b'\'' => return None,
        // The escape's first character may be a quote itself.
        b'\\' => {
            let close = text
                .iter()
                .take(LONGEST)
                .skip(2)
                .position(|&b| b == b'\'')?;
            close + 2
        }
        first => match first.leading_ones() {
            0 => 1,
            ones => ones as usize,
        },
    };
    (text.get(len) == Some(&b'\'')).then_some(len + 2)
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Table, lex};
    use Kind::{Code, Comment, Str};

    fn runs(line: &str) -> Vec<(&str, Kind)> {
        let mut out = Vec::new();
        lex(Table::Haskell, line.as_bytes(), 0, &mut out);
        out.into_iter()
            .map(|(range, kind)| (&line[range], kind))
            .collect()
    }

    #[test]
    fn two_dashes_beside_an_operator_are_part_of_it() {
        for code in ["a --> b", "a |-- b", "a --| b", "a <-- b", "a - b", "a -"] {
            assert_eq!(runs(code), [(code, Code)]);
        }
        for (line, code) in [
            ("a -- (", "a "),
            ("a --- | (", "a "),
            ("a--(", "a"),
            ("--", ""),
            ("(--)", "("),
            ("[]--x", "[]"),
            ("--> a -- b", "--> a "),
        ] {
            let comment = &line[code.len()..];
            let mut expected = vec![(code, Code), (comment, Comment)];
            expected.retain(|(text, _)| !text.is_empty());
            assert_eq!(runs(line), expected, "{line}");
        }
    }

    #[test]
    fn block_comments_nest_on_their_line() {
        assert_eq!(
            runs("a {- ( {- \" -} ) -} b {-# INLINE c #-}\n"),
            [
                ("a ", Code),
                ("{- ( {- \" -} ) -}", Comment),
                (" b ", Code),
                ("{-# INLINE c #-}", Comment),
                ("\n", Code)
            ]
        );
        assert_eq!(
            runs("a {- {- -} b"),
            [("a ", Code), ("{- {- -} b", Comment)]
        );
        assert_eq!(runs("{-}"), [("{-}", Comment)]);
        assert_eq!(
            runs("a {--} b"),
            [("a ", Code), ("{--}", Comment), (" b", Code)]
        );
    }

    #[test]
    fn a_quote_is_a_characters_only_around_one() {
        for literal in [
            "'('",
            "'\"'",
            r"'\''",
            r"'\\'",
            r"'\n'",
            r"'\DEL'",
            r"'\1114111'",
            "'é'",
            "'あ'",
        ] {
            let line = format!("f {literal} (");
            assert_eq!(runs(&line), [("f ", Code), (literal, Str), (" (", Code)]);
        }
        // Names, promotion, a quoted name, and what no quote closes.
        for code in [
            "foldl' f x'",
            "f' a'b'c",
            "'[] ': b",
            "''Name",
            "'",
            "'a",
            r"'\",
            r"'\'",
            "'é",
        ] {
            assert_eq!(runs(code), [(code, Code)]);
        }
    }

    #[test]
    fn a_string_holds_what_would_start_a_comment() {
        assert_eq!(
            runs(r#"f "-- \" {-" -- g"#),
            [
                ("f ", Code),
                (r#""-- \" {-""#, Str),
                (" ", Code),
                ("-- g", Comment)
            ]
        );
    }
}
