//! The heads of OCaml (ADR 0378): the keyword that starts an item of a structure or a signature. The same
//! words start what is no item, as `let … in` does, so `defun` also looks at what holds the line.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::super::lex::haskell::in_name;
use super::super::{Kind, Table, lex};
use super::keyword;

/// What starts an item, but for `let` and `and`.
const ITEMS: &[&[u8]] = &[
    b"type",
    b"module",
    b"exception",
    b"external",
    b"class",
    b"val",
];

/// What brings in other modules' items: no item to go to, but the one above it ends there.
const IMPORTS: &[&[u8]] = &[b"open", b"include"];

/// Whether `text`, a line past its blanks, may start an item: not if it ends in `in`, as the `let` of an
/// expression does.
pub(super) fn declares(text: &[u8]) -> bool {
    (keyword(text, ITEMS) || binds(text)) && last_word(text) != b"in"
}

/// Whether `text` starts with `let` or `and`, and not with an operator of a binding, as `let*` is, which
/// is in an expression.
fn binds(text: &[u8]) -> bool {
    let rest = (text.strip_prefix(b"let")).or_else(|| text.strip_prefix(b"and"));
    rest.is_some_and(|rest| {
        !rest.first().is_some_and(|&b| {
            in_name(b)
                || matches!(
                    b,
                    b'$' | b'&'
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'/'
                        | b'<'
                        | b'='
                        | b'>'
                        | b'@'
                        | b'^'
                        | b'|'
                )
        })
    })
}

/// Whether items stand below `text`, a line: it ends in `struct` or `sig`.
pub(in crate::sexp) fn holds_items(text: &[u8]) -> bool {
    matches!(last_word(text), b"struct" | b"sig")
}

/// Whether `text`, a line past its blanks, stands between items and is of none: an attribute of what
/// holds it (`[@@@…]`), a directive of the toplevel (`#use`), an `open` or an `include`.
pub(in crate::sexp) fn stands_alone(text: &[u8]) -> bool {
    text.starts_with(b"[@@@") || text.starts_with(b"#") || keyword(text, IMPORTS)
}

/// Whether `text`, a line past its blanks, starts with `end`, which holds nothing.
pub(in crate::sexp) fn is_end(text: &[u8]) -> bool {
    keyword(text, &[b"end"])
}

/// `text` without the comments and blanks at its end.
pub(in crate::sexp) fn code(text: &[u8]) -> &[u8] {
    let mut runs = Vec::new();
    lex::lex(Table::Ocaml, text, 0, &mut runs);
    let last = runs.iter().rev().find(|(range, kind)| {
        *kind != Kind::Comment && !text[range.clone()].trim_ascii().is_empty()
    });
    last.map_or(&[], |(range, _)| text[..range.end].trim_ascii_end())
}

/// The word `text`'s code ends with, if it ends with one.
fn last_word(text: &[u8]) -> &[u8] {
    let code = code(text);
    let len = (code.iter().rev()).take_while(|&&b| in_name(b)).count();
    &code[code.len() - len..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_items_keyword_starts_one() {
        for line in [
            "let x = 1",
            "let rec f x =",
            "let () =",
            "let(a, b) = c",
            "let%test \"a\" =",
            "let[@inline] f x = x",
            "let f x = let y = x in y",
            "and g y =",
            "type 'a t = {",
            "module M = struct",
            "module type S = sig",
            "exception E of int",
            "external f : int -> int = \"f\"",
            "class virtual c = object",
            "val f : int",
            "let x = 1 (* in *)",
            "let within = 1",
        ] {
            assert!(declares(line.as_bytes()), "{line}");
        }
        for line in [
            "let x = 1 in",
            "let x = 1 in (* a *)",
            "let open M in",
            "open! Base",
            "include M",
            "and y = 2 in",
            "let* x = f y in",
            "let+ x =",
            "and+ y =",
            "letter",
            "let' x",
            "types",
            "value",
            "end",
            "f x",
            "",
        ] {
            assert!(!declares(line.as_bytes()), "{line}");
        }
    }

    #[test]
    fn a_line_holds_items_by_its_last_word() {
        for line in [
            "module M = struct",
            "end = struct (* a *)",
            "  sig",
            "module type S = sig  ",
        ] {
            assert!(holds_items(line.as_bytes()), "{line}");
        }
        for line in ["module M = struct end", "let struct_ = 1", "x (* sig", ""] {
            assert!(!holds_items(line.as_bytes()), "{line}");
        }
    }
}
