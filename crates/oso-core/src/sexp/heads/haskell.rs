//! The heads of Haskell (ADR 0375): a declaration at the line's start, by its keyword or by what
//! it names. A function's signature and its equations are lines of one name, which `defun` makes
//! one.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.
//!
//! - An operator is named wherever it stands: `(<+>) ::`, `a <+> b =` and ``a `plus` b =``.
//! - A line that names a function and has no `=`, `::` or `|` may go on below, as `f` with its type
//!   on the next line does, or be no declaration, as a splice or a block comment's text.

use super::super::lex::haskell::is_operator;
use super::{Kind, Table, blanks, lex, word_byte};

/// The words that start a declaration of their own.
const DECLARATIONS: &[&[u8]] = &[
    b"data",
    b"newtype",
    b"type",
    b"class",
    b"instance",
    b"deriving",
    b"foreign",
];

/// The words that start a line and declare no function.
const RESERVED: &[&[u8]] = &[
    b"module", b"import", b"infix", b"infixl", b"infixr", b"default", b"where", b"let", b"in",
    b"do", b"of", b"if", b"then", b"else", b"case",
];

/// What a line at the line's start declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sexp) struct Declared<'a> {
    /// The function, operator or pattern synonym it names. Lines of one name are one declaration.
    pub(in crate::sexp) name: Option<&'a [u8]>,
    /// Whether the line alone says so. Else the next one is indented, or this one declares nothing.
    pub(in crate::sexp) sure: bool,
}

/// What `line`, its first bytes, declares, if it does.
pub(in crate::sexp) fn declared(line: &[u8]) -> Option<Declared<'_>> {
    let first = *line.first()?;
    // A `'` is part of a word, so that `data' = 1` names a function.
    let (start, rest) = line.split_at(word(line));
    if DECLARATIONS.contains(&start) {
        return Some(Declared {
            name: None,
            sure: true,
        });
    }
    if RESERVED.contains(&start) {
        return None;
    }
    // `pattern` is a function's name too, where the line does not name a synonym after it.
    let rest = blanks(rest);
    if start == b"pattern" && rest.first().is_some_and(|&b| b == b'(' || word_byte(b)) {
        let (infix, _) = equation(rest);
        return Some(Declared {
            name: infix.or_else(|| name(rest)),
            sure: true,
        });
    }
    let starts = first == b'_' || first.is_ascii_lowercase() || !first.is_ascii();
    // `Nil <> b = b`, `[] <> b = b`, `(a, b) = c`.
    let pattern = first.is_ascii_alphanumeric() || matches!(first, b'(' | b'[' | b'"' | b'\'');
    if !starts && !pattern {
        return None;
    }
    let (infix, sure) = equation(line);
    let name = infix.or_else(|| name(line).filter(|_| starts || first == b'('));
    let declares = starts || (sure && (name.is_some() || matches!(first, b'(' | b'[')));
    declares.then_some(Declared { name, sure })
}

/// The name `text` starts with: a word, or an operator in brackets.
fn name(text: &[u8]) -> Option<&[u8]> {
    if let Some(rest) = text.strip_prefix(b"(") {
        let rest = blanks(rest);
        let len = rest.iter().take_while(|&&b| is_operator(b)).count();
        return (len > 0 && blanks(&rest[len..]).starts_with(b")")).then(|| &rest[..len]);
    }
    let len = word(text);
    (len > 0).then(|| &text[..len])
}

/// How long the word `text` starts with is, its `'`s included.
fn word(text: &[u8]) -> usize {
    text.iter()
        .take_while(|&&b| word_byte(b) || b == b'\'')
        .count()
}

/// The operator that `text`, a declaration, defines between its arguments, if it does, and whether
/// a `=`, `::` or `|` outside brackets follows.
fn equation(text: &[u8]) -> (Option<&[u8]>, bool) {
    let mut runs = Vec::new();
    lex::lex(Table::Haskell, text, 0, &mut runs);
    let (mut infix, mut depth) = (None, 0_usize);
    for (range, _) in runs.into_iter().filter(|(_, kind)| *kind == Kind::Code) {
        let mut at = range.start;
        while at < range.end {
            let rest = &text[at..range.end];
            match rest[0] {
                b'(' | b'[' | b'{' => {
                    depth += 1;
                    at += 1;
                }
                b')' | b']' | b'}' => {
                    depth = depth.saturating_sub(1);
                    at += 1;
                }
                _ if depth > 0 => at += 1,
                b'`' => {
                    let len = word(&rest[1..]);
                    if len > 0 && rest.get(len + 1) == Some(&b'`') {
                        infix = infix.or(Some(&rest[1..=len]));
                    }
                    at += len + 1;
                }
                b if is_operator(b) => {
                    let len = rest.iter().take_while(|&&b| is_operator(b)).count();
                    match &rest[..len] {
                        b"=" | b"::" | b"|" => return (infix, true),
                        // A pattern synonym's arrow ends what it names.
                        b"<-" => return (infix, true),
                        // `!a`, `~a` and `n@a` are patterns.
                        b"!" | b"~" if rest.get(len).is_some_and(|&b| b != b' ') => {}
                        b"@" => {}
                        operator => infix = infix.or(Some(operator)),
                    }
                    at += len;
                }
                b if word_byte(b) => at += word(rest),
                _ => at += 1,
            }
        }
    }
    (infix, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(line: &str) -> Option<(&str, bool)> {
        declared(line.as_bytes()).map(|declared| {
            let name = declared.name.unwrap_or(b"-");
            (std::str::from_utf8(name).unwrap(), declared.sure)
        })
    }

    #[test]
    fn a_line_says_what_it_declares() {
        for (line, expected) in [
            ("data A = B", Some(("-", true))),
            ("newtype A = B C", Some(("-", true))),
            ("type family F a where", Some(("-", true))),
            ("class Eq a => C a where", Some(("-", true))),
            ("instance C A", Some(("-", true))),
            ("deriving stock instance Eq A", Some(("-", true))),
            (
                "foreign import ccall \"sin\" c_sin :: D -> D",
                Some(("-", true)),
            ),
            ("pattern P :: A -> B", Some(("P", true))),
            ("pattern P a <- (f -> a)", Some(("P", true))),
            ("pattern a :+ b = (a, b)", Some((":+", true))),
            ("pattern = 1", Some(("pattern", true))),
            ("pattern :: Int", Some(("pattern", true))),
            ("main :: IO ()", Some(("main", true))),
            ("main = do", Some(("main", true))),
            ("foldl' f (a:b) !c ~d e@(F _) = g", Some(("foldl'", true))),
            ("f a | a > b = c", Some(("f", true))),
            ("f, g :: Int", Some(("f", true))),
            ("_unused = 1", Some(("_unused", true))),
            ("été = 1", Some(("été", true))),
            ("data' = 1", Some(("data'", true))),
            ("where' = 1", Some(("where'", true))),
            ("f (a == b) = c", Some(("f", true))),
            // An operator, as it is declared and between its arguments.
            ("(<+>) :: A -> A -> A", Some(("<+>", true))),
            ("( <+> ) a b = c", Some(("<+>", true))),
            ("a <+> b = c", Some(("<+>", true))),
            ("(A b) <+> (A c) = d", Some(("<+>", true))),
            ("[] <+> b = b", Some(("<+>", true))),
            ("Nil <+> b = b", Some(("<+>", true))),
            ("a `plus` b = c", Some(("plus", true))),
            ("a `plus` b | a == b = c", Some(("plus", true))),
            ("a ! b = c", Some(("!", true))),
            ("(a, b) = c", Some(("-", true))),
            ("[a, b] = c", Some(("-", true))),
            // What a string or a comment holds decides nothing.
            ("f \" = \" -- = c", Some(("f", false))),
            ("f", Some(("f", false))),
            ("makeLenses ''A", Some(("makeLenses", false))),
            ("f (a", Some(("f", false))),
            ("module Main where", None),
            ("import Data.Map (Map)", None),
            ("infixl 6 <+>", None),
            ("default (Int)", None),
            ("where", None),
            ("Text of a comment - and so on", None),
            ("Just a = b", None),
            ("$(splice)", None),
            (") where", None),
            ("#if A", None),
            ("{-# LANGUAGE GADTs #-}", None),
            ("-- f = 1", None),
            ("", None),
        ] {
            assert_eq!(named(line), expected, "{line}");
        }
    }
}
