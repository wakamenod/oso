//! The words that are brackets to expressions (ADR 0378): OCaml's `begin`, `struct`, `sig` and `object`
//! with their `end`, and `do` with its `done`. None of them can name anything there.
//!
//! Must not depend on: `window` or `word`; it reads the characters given.

use crate::sexp::Table;

/// Each word that opens, and each that closes.
const OPENERS: [&str; 5] = ["begin", "struct", "sig", "object", "do"];
const CLOSERS: [&str; 2] = ["end", "done"];

/// The longest of them, in bytes.
const LONGEST: usize = 6;

/// Whether some words of `table`'s text are brackets.
pub(super) fn has_brackets(table: Table) -> bool {
    matches!(table, Table::Ocaml | Table::Lexyacc)
}

/// The characters of a word in the order they were read, as many as tell whether it is a bracket.
pub(super) struct Word {
    /// One more than the longest, so that a longer word is none of them.
    text: [u8; LONGEST + 1],
    len: usize,
}

impl Word {
    pub(super) fn new(first: char) -> Self {
        let mut word = Self {
            text: [0; LONGEST + 1],
            len: 0,
        };
        word.push(first);
        word
    }

    pub(super) fn push(&mut self, c: char) {
        if let Some(place) = self.text.get_mut(self.len) {
            // No such word has a character past ASCII, nor a zero.
            *place = u8::try_from(c).unwrap_or(0);
            self.len += 1;
        }
    }

    /// Whether the word is an opener (`true`) or a closer of `table`'s text, its characters read
    /// backward if `back`, or neither.
    pub(super) fn bracket(&self, table: Table, back: bool) -> Option<bool> {
        if !has_brackets(table) {
            return None;
        }
        let text = &self.text[..self.len];
        let is = |known: &&str| {
            known.len() == text.len()
                && if back {
                    known.bytes().rev().eq(text.iter().copied())
                } else {
                    known.as_bytes() == text
                }
        };
        if OPENERS.iter().any(is) {
            Some(true)
        } else if CLOSERS.iter().any(is) {
            Some(false)
        } else {
            None
        }
    }
}
