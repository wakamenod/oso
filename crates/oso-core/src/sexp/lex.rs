//! The strings and comments of one line, for a buffer with no highlights (ADR 0190): each line
//! is lexed from its own start with its mode's table, so a block comment or a string that goes
//! past its line is not seen.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use std::ops::Range;

use super::{Kind, Table};

pub(super) mod haskell;
pub(super) mod ocaml;

/// The longest line lexed. A longer one is all code, so that a line has a bounded cost.
pub(super) const LINE_MAX: usize = 1 << 16;

/// What a table's lines hold.
struct Rules {
    /// The quotes of strings, each with whether a backslash escapes in it.
    quotes: &'static [(u8, bool)],
    /// What starts a comment to the line's end.
    line_comment: Option<&'static [u8]>,
    /// A block comment's opener and closer, on one line.
    block: Option<(&'static [u8], &'static [u8])>,
}

type Block = Option<(&'static [u8], &'static [u8])>;

const C_BLOCK: Block = Some((b"/*", b"*/"));
const HTML_BLOCK: Block = Some((b"<!--", b"-->"));
const BLADE_BLOCK: Block = Some((b"{{--", b"--}}"));
const SLASHES: Option<&[u8]> = Some(b"//");
const HASH: Option<&[u8]> = Some(b"#");
const PERCENT: Option<&[u8]> = Some(b"%");
const SEMICOLON: Option<&[u8]> = Some(b";");
const DASHES: Option<&[u8]> = Some(b"--");
const OPAM_BLOCK: Block = Some((b"(*", b"*)"));
const LUA_BLOCK: Block = Some((b"--[[", b"]]"));

fn rules(table: Table) -> Rules {
    let (quotes, line_comment, block): (&'static [(u8, bool)], _, _) = match table {
        Table::Fundamental => (&[], None, None),
        // Not `'`: Rust's lifetimes have no closer.
        Table::Rust | Table::Swift => (&[(b'"', true)], SLASHES, C_BLOCK),
        Table::Go => (
            &[(b'"', true), (b'\'', true), (b'`', false)],
            SLASHES,
            C_BLOCK,
        ),
        Table::Script => (
            &[(b'"', true), (b'\'', true), (b'`', true)],
            SLASHES,
            C_BLOCK,
        ),
        Table::Css => (&[(b'"', true), (b'\'', true)], None, C_BLOCK),
        // `//` starts a comment too, which the highlights know.
        Table::Terraform => (&[(b'"', true)], HASH, C_BLOCK),
        Table::Graphql => (&[(b'"', true)], HASH, None),
        // A `#` in `$#x` and in a pattern, and a quote in `q{…}`, are what the highlights know better (ADR 0391).
        Table::Perl => (&[(b'"', true), (b'\'', true)], HASH, None),
        Table::Scss => (&[(b'"', true), (b'\'', true)], SLASHES, C_BLOCK),
        Table::Json => (&[(b'"', true)], SLASHES, C_BLOCK),
        // A component is read by the table of its part (ADR 0367).
        Table::Html | Table::Vue => (&[], None, HTML_BLOCK),
        // HTML's comments too: `lex` sees to it (ADR 0372).
        Table::Blade | Table::BladeHtml => (&[], None, BLADE_BLOCK),
        Table::Markdown => (&[(b'`', false)], None, None),
        Table::Toml => (&[(b'"', true), (b'\'', false)], HASH, None),
        Table::Yaml => (&[(b'"', true)], HASH, None),
        Table::Latex => (&[], PERCENT, None),
        // Dart's `'''` strings read as an empty string and a string on one line, a raw string's
        // backslash as an escape, and a nested block comment as ending at its first `*/`: the
        // highlights know better (ADR 0343, step 2). So do Java's `"""` text blocks (ADR 0356).
        // In Groovy a `/…/` string is code: the highlights will know better (ADR 0363).
        // C#'s `@"…"`, whose backslash escapes nothing, and its strings over lines: the same (ADR 0390).
        Table::C
        | Table::Dart
        | Table::Java
        | Table::CSharp
        | Table::Groovy
        | Table::ObjectiveC => (&[(b'"', true), (b'\'', true)], SLASHES, C_BLOCK),
        // A name may stand in backticks. A `"""` string over lines and a nested block comment are
        // read as Java's: the highlights know better (ADR 0359).
        Table::Kotlin => (
            &[(b'"', true), (b'\'', true), (b'`', false)],
            SLASHES,
            C_BLOCK,
        ),
        // A `#` starts a comment as well: `lex` sees to it. A heredoc is code: the
        // highlights will know better (ADR 0366).
        Table::Php => (
            &[(b'"', true), (b'\'', true), (b'`', true)],
            SLASHES,
            C_BLOCK,
        ),
        Table::Ruby => (&[(b'"', true), (b'\'', true), (b'`', true)], HASH, None),
        // `"""` reads as an empty string and the start of another, so a string over lines is not
        // seen: the highlights know better (ADR 0347, step 3).
        Table::Python => (&[(b'"', true), (b'\'', true)], HASH, None),
        // A single-quoted string takes no escape in the shell, nor in the files that hold its
        // code (ADR 0349).
        Table::Shell | Table::Makefile | Table::Dockerfile | Table::Just => {
            (&[(b'"', true), (b'\'', false), (b'`', true)], HASH, None)
        }
        // A doubled quote reads as two strings side by side. A backslash escapes in MySQL alone, and
        // the code in `$$ … $$` is code: the highlights know better (ADR 0348).
        Table::Sql => (
            &[(b'\'', false), (b'"', false), (b'`', false)],
            DASHES,
            C_BLOCK,
        ),
        // `'` quotes what follows it in Lisp, and closes nothing.
        Table::Lisp => (&[(b'"', true)], SEMICOLON, None),
        // Its comments and characters are read by `haskell` (ADR 0375).
        Table::Haskell => (&[(b'"', true)], None, None),
        // Read by the part a place is in: `part`.
        Table::Literate => (&[], None, None),
        // Its comments, quoted strings and characters are read by `ocaml` (ADR 0378).
        Table::Ocaml | Table::Lexyacc => (&[(b'"', true)], None, None),
        // A string that starts with `"\|` or `"\>` ends with its line: `lex` sees to it (ADR 0378).
        Table::Dune => (&[(b'"', true)], SEMICOLON, None),
        // `"""` reads as Python's, and a comment in a comment as ending at the first `*)`: the highlights know better
        // (ADR 0378).
        Table::Opam => (&[(b'"', true)], HASH, OPAM_BLOCK),
        Table::Dotenv => (&[(b'"', true), (b'\'', false)], HASH, None),
        // A comment is a line of its own: `comment_starts`.
        Table::Cabal => (&[(b'"', true)], DASHES, None),
        // A long string, `[[…]]`, is code here: it is rare on one line.
        Table::Lua => (&[(b'"', true), (b'\'', true)], DASHES, LUA_BLOCK),
    };
    Rules {
        quotes,
        line_comment,
        block,
    }
}

/// Whether a table's lines are lexed at all: Fundamental's are brackets only.
pub(super) fn lexes(table: Table) -> bool {
    table != Table::Fundamental
}

/// Whether a line comment's marker at `at` starts one: YAML's and a `.env` file's `#` only at the line's start or
/// after a blank, the shell's only where a word starts (not in `$#` or `a#b`), LaTeX's `%`
/// unless an odd run of backslashes escapes it, and Lisp's `;` unless it is a character (`?;`)
/// or escaped.
fn comment_starts(table: Table, line: &[u8], at: usize) -> bool {
    match table {
        Table::Lisp => literal_in_lisp(line, at),
        Table::Yaml | Table::Dotenv => at == 0 || matches!(line[at - 1], b' ' | b'\t'),
        Table::Shell | Table::Makefile | Table::Dockerfile | Table::Just => {
            at == 0
                || matches!(
                    line[at - 1],
                    b' ' | b'\t' | b';' | b'&' | b'|' | b'(' | b')'
                )
        }
        Table::Cabal => line[..at].iter().all(|b| matches!(b, b' ' | b'\t')),
        Table::Latex => line[..at].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0,
        _ => true,
    }
}

/// Puts the runs of `line` (bytes from a line's start, its line break last if it has one) in
/// `out`, offset by `base`: contiguous, none empty, from `base` to `base + line.len()`.
pub(super) fn lex(table: Table, line: &[u8], base: usize, out: &mut Vec<(Range<usize>, Kind)>) {
    let rules = rules(table);
    let text_end = line.len() - usize::from(line.last() == Some(&b'\n'));
    let mut push = |range: Range<usize>, kind: Kind| {
        if !range.is_empty() {
            out.push((base + range.start..base + range.end, kind));
        }
    };
    let (mut at, mut code) = (0, 0);
    while at < text_end {
        let rest = &line[at..text_end];
        let special = match table {
            Table::Haskell => haskell::special(&line[..text_end], at),
            Table::Ocaml | Table::Lexyacc => ocaml::special(&line[..text_end], at),
            Table::Dune if rest.starts_with(b"\"\\|") || rest.starts_with(b"\"\\>") => {
                Some((at..text_end, Kind::Str))
            }
            _ => None,
        };
        if let Some((range, kind)) = special {
            push(code..at, Kind::Code);
            (at, code) = (range.end, range.end);
            push(range, kind);
            continue;
        }
        let html = matches!(table, Table::Blade | Table::BladeHtml) && rest.starts_with(b"<!--");
        if let Some((open, close)) = if html { HTML_BLOCK } else { rules.block }
            && rest.starts_with(open)
        {
            let end = find(&line[at + open.len()..text_end], close)
                .map_or(text_end, |found| at + open.len() + found + close.len());
            push(code..at, Kind::Code);
            push(at..end, Kind::Comment);
            (at, code) = (end, end);
            continue;
        }
        // In PHP `#` does as well, but in `#[`, an attribute.
        let hash = table == Table::Php && rest[0] == b'#' && rest.get(1) != Some(&b'[');
        if hash
            || rules
                .line_comment
                .is_some_and(|marker| rest.starts_with(marker) && comment_starts(table, line, at))
        {
            // PHP ends in one too, at its `?>`.
            let end = (table == Table::Php)
                .then(|| find(rest, b"?>"))
                .flatten()
                .map_or(text_end, |found| at + found);
            push(code..at, Kind::Code);
            push(at..end, Kind::Comment);
            (at, code) = (end, end);
            continue;
        }
        if let Some(&(quote, escapes)) = rules.quotes.iter().find(|(quote, _)| rest[0] == *quote)
            && (table != Table::Lisp || literal_in_lisp(line, at))
            && let Some(end) = string_end(&line[..text_end], at, quote, escapes)
        {
            push(code..at, Kind::Code);
            push(at..end, Kind::Str);
            (at, code) = (end, end);
            continue;
        }
        at += 1;
    }
    push(code..line.len(), Kind::Code);
}

/// Whether the byte at `at` of a Lisp line is itself, not a character literal's (`?;`, `?"`)
/// or escaped (`\;`): after neither `?` nor an odd run of backslashes.
fn literal_in_lisp(line: &[u8], at: usize) -> bool {
    let escapes = line[..at].iter().rev().take_while(|&&b| b == b'\\').count();
    escapes % 2 == 0 && (escapes > 0 || at == 0 || line[at - 1] != b'?')
}

/// Where the string opened by the quote at `at` ends, past its closer, or `None` if the line
/// has no closer: then the quote is no string's.
fn string_end(line: &[u8], at: usize, quote: u8, escapes: bool) -> Option<usize> {
    let mut i = at + 1;
    while i < line.len() {
        match line[i] {
            b'\\' if escapes => i += 2,
            b if b == quote => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(table: Table, line: &str) -> Vec<(&str, Kind)> {
        let mut out = Vec::new();
        lex(table, line.as_bytes(), 0, &mut out);
        out.into_iter()
            .map(|(range, kind)| (&line[range], kind))
            .collect()
    }

    #[test]
    fn strings_and_comments_of_a_line() {
        use Kind::{Code, Comment, Str};
        assert_eq!(
            runs(Table::Swift, "f(\"a)\\\"b\") // c(\n"),
            [
                ("f(", Code),
                ("\"a)\\\"b\"", Str),
                (") ", Code),
                ("// c(", Comment),
                ("\n", Code)
            ]
        );
        assert_eq!(
            runs(Table::Script, "a /* ( */ b /* (\n"),
            [
                ("a ", Code),
                ("/* ( */", Comment),
                (" b ", Code),
                ("/* (", Comment),
                ("\n", Code)
            ]
        );
        assert_eq!(runs(Table::Rust, "x = \"(;"), [("x = \"(;", Code)]);
        assert_eq!(runs(Table::Rust, "&'a x"), [("&'a x", Code)]);
        assert_eq!(
            runs(Table::Fundamental, "\"(\" // x"),
            [("\"(\" // x", Code)]
        );
    }

    /// A name in backticks may hold any of the marks (ADR 0359).
    #[test]
    fn kotlins_names_in_backticks_are_read_whole() {
        use Kind::{Code, Comment};
        assert_eq!(
            runs(Table::Kotlin, "f(`it's )`, '\"') /* ( */ // d"),
            [
                ("f(", Code),
                ("`it's )`", Kind::Str),
                (", ", Code),
                ("'\"'", Kind::Str),
                (") ", Code),
                ("/* ( */", Comment),
                (" ", Code),
                ("// d", Comment)
            ]
        );
    }

    #[test]
    fn a_comment_marker_counts_where_its_mode_says() {
        use Kind::{Code, Comment};
        assert_eq!(
            runs(Table::Latex, r"50\% (a) % b"),
            [(r"50\% (a) ", Code), ("% b", Comment)]
        );
        assert_eq!(
            runs(Table::Latex, r"\\% b"),
            [(r"\\", Code), ("% b", Comment)]
        );
        assert_eq!(
            runs(Table::Yaml, "a#b # c"),
            [("a#b ", Code), ("# c", Comment)]
        );
        assert_eq!(
            runs(Table::Shell, "echo $# a#b 'c\\' # d"),
            [
                ("echo $# a#b ", Code),
                ("'c\\'", Kind::Str),
                (" ", Code),
                ("# d", Comment)
            ]
        );
        assert_eq!(
            runs(Table::Shell, "f;# d"),
            [("f;", Code), ("# d", Comment)]
        );
        assert_eq!(
            runs(Table::Ruby, "x = \"#{a}\" # c"),
            [
                ("x = ", Code),
                ("\"#{a}\"", Kind::Str),
                (" ", Code),
                ("# c", Comment)
            ]
        );
        assert_eq!(
            runs(Table::C, "c = '\"'; /* ( */ // d"),
            [
                ("c = ", Code),
                ("'\"'", Kind::Str),
                ("; ", Code),
                ("/* ( */", Comment),
                (" ", Code),
                ("// d", Comment)
            ]
        );
        assert_eq!(
            runs(Table::Lisp, "(f ?; ?\" \"a;\" a\\;b) ; c"),
            [
                ("(f ?; ?\" ", Code),
                ("\"a;\"", Kind::Str),
                (" a\\;b) ", Code),
                ("; c", Comment)
            ]
        );
        assert_eq!(
            runs(Table::Lua, "f('a--', \"b\") --[[ c ]] g -- d"),
            [
                ("f(", Code),
                ("'a--'", Kind::Str),
                (", ", Code),
                ("\"b\"", Kind::Str),
                (") ", Code),
                ("--[[ c ]]", Comment),
                (" g ", Code),
                ("-- d", Comment)
            ]
        );
        assert_eq!(
            runs(Table::Toml, "a = 'b\\' # c"),
            [
                ("a = ", Code),
                ("'b\\'", Kind::Str),
                (" ", Code),
                ("# c", Comment)
            ]
        );
    }

    #[test]
    fn a_string_of_dunes_may_end_with_its_line() {
        use Kind::{Code, Comment, Str};
        assert_eq!(
            runs(Table::Dune, r#"(a "\| b "c) ; d"#),
            [("(a ", Code), (r#""\| b "c) ; d"#, Str)]
        );
        assert_eq!(
            runs(Table::Dune, r#"(a# "b\"");c"#),
            [
                ("(a# ", Code),
                (r#""b\"""#, Str),
                (")", Code),
                (";c", Comment)
            ]
        );
    }

    #[test]
    fn a_comment_of_cabals_is_a_line_of_its_own() {
        use Kind::{Code, Comment};
        assert_eq!(
            runs(Table::Cabal, "  -- a"),
            [("  ", Code), ("-- a", Comment)]
        );
        assert_eq!(runs(Table::Cabal, "a: b -- c"), [("a: b -- c", Code)]);
    }

    #[test]
    fn pythons_quotes_and_comments_of_a_line() {
        use Kind::{Code, Comment};
        assert_eq!(
            runs(Table::Python, "f(b'a)\\'', \"#)\") # ("),
            [
                ("f(b", Code),
                ("'a)\\''", Kind::Str),
                (", ", Code),
                ("\"#)\"", Kind::Str),
                (") ", Code),
                ("# (", Comment)
            ]
        );
    }

    #[test]
    fn phps_quotes_and_comments_of_a_line() {
        use Kind::{Code, Comment, Str};
        assert_eq!(
            runs(Table::Php, "#[A('#')] f('a\\'', \"$b)\"); /* ( */ g # ("),
            [
                ("#[A(", Code),
                ("'#'", Str),
                (")] f(", Code),
                ("'a\\''", Str),
                (", ", Code),
                ("\"$b)\"", Str),
                ("); ", Code),
                ("/* ( */", Comment),
                (" g ", Code),
                ("# (", Comment)
            ]
        );
        assert_eq!(
            runs(Table::Php, "f(); // it's ( ?><b>"),
            [("f(); ", Code), ("// it's ( ", Comment), ("?><b>", Code)]
        );
    }

    #[test]
    fn darts_quotes_and_comments_of_a_line() {
        use Kind::{Code, Comment};
        assert_eq!(
            runs(Table::Dart, "f('a)\\'', \"$b)\"); /* ( */ g // ("),
            [
                ("f(", Code),
                ("'a)\\''", Kind::Str),
                (", ", Code),
                ("\"$b)\"", Kind::Str),
                ("); ", Code),
                ("/* ( */", Comment),
                (" g ", Code),
                ("// (", Comment)
            ]
        );
    }
}
