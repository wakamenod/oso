//! ocamllex's and menhir's files (ADR 0378, step 7): what `oso_core::lexyacc` finds in them, read once a revision into
//! a table, and each piece of OCaml read with its grammar as it is painted.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - **Each piece of OCaml is a text of its own,** and its tree is not kept: OCaml's own parser has 889, and read as one text
//!   an action's end runs on into the next one's start, which is an error to the grammar, and an edit costs 13 ms and more.
//! - **The `$` of `$1` is left out of what the grammar reads,** so that a number or a name stays in its place.
//! - After a pass, what the edits touched is highlighted again, and what the table has otherwise than before: the last
//!   table follows each edit, and the two are compared in one walk.
//! - A piece of highlighting holds one piece of OCaml whole, or those within its own bytes, as with Org's src blocks.

use std::ops::Range;
use std::time::Instant;

use oso_core::lexyacc::{self, File, Read, Token};
use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind, Highlight, Splice};

use super::highlight::{Piece, lines};
use super::nested::{NestedText, included};
use super::{Document, Failure, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::paint::{Capture, paint_around};
use crate::pending::Mapper;
use crate::queries::Queries;

/// The longest piece of OCaml read. A longer one stays plain.
const MOST_BYTES: usize = 64 << 10;

/// The most ranges a piece is read in, as each costs its parse a little for every token: one with more `$` stays plain.
const MOST_RANGES: usize = 1_000;

/// What a file is made of, for one revision of its text.
#[derive(Debug)]
pub(super) struct Table(Read);

impl Table {
    /// Follows a batch of edits, as [`Splice`] says: an entry keeps its place in the text around
    /// the splices. What the splices touched is highlighted again whatever this says.
    pub(super) fn map(&mut self, splices: &[Splice]) {
        let Read { code, words, items } = &mut self.0;
        follow(splices, code, |range| range);
        follow(splices, words, |(range, _)| range);
        follow(splices, items, |item| &mut item.name);
        follow(splices, items, |item| &mut item.range);
        // One that a splice took in whole may now stand out of order, and the walk that compares needs them ascending.
        code.sort_by_key(|range| range.start);
        words.sort_by_key(|(range, _)| range.start);
        items.sort_by_key(|item| item.name.start);
    }

    /// The ranges of the text that this and `old` tell apart, ascending. An item that changed counts by its name.
    fn changed(&self, old: &Self) -> Vec<Range<usize>> {
        let (new, old) = (&self.0, &old.0);
        let mut changed = apart(&new.code, &old.code, |range| range);
        changed.extend(apart(&new.words, &old.words, |(range, _)| range));
        changed.extend(apart(&new.items, &old.items, |item| &item.name));
        changed.sort_by_key(|range| range.start);
        changed
    }

    /// The pieces of OCaml that meet `piece`, in order.
    fn code_in(&self, piece: &Range<usize>) -> impl Iterator<Item = &Range<usize>> {
        let first = (self.0.code).partition_point(|code| code.end <= piece.start);
        (self.0.code[first..].iter()).take_while(|code| code.start < piece.end)
    }

    /// The words that meet `piece`, in order.
    fn words_in(&self, piece: &Range<usize>) -> impl Iterator<Item = &(Range<usize>, Token)> {
        let first = (self.0.words).partition_point(|(word, _)| word.end <= piece.start);
        (self.0.words[first..].iter()).take_while(|(word, _)| word.start < piece.end)
    }

    /// What of `code`, a piece of OCaml, its grammar reads. `None` if it stays plain.
    fn read_in(&self, text: &Rope, code: &Range<usize>) -> Option<Vec<tree_sitter::Range>> {
        if code.len() > MOST_BYTES {
            return None;
        }
        let mut ranges = Vec::new();
        let mut from = code.start;
        for (word, _) in self.words_in(code) {
            if ranges.len() >= MOST_RANGES {
                return None;
            }
            ranges.extend(included(text, from..word.start));
            from = word.start + 1;
        }
        ranges.extend(included(text, from..code.end));
        Some(ranges)
    }
}

/// Moves the range that `of` gives of each of `entries`, ascending, through `splices`.
fn follow<T>(splices: &[Splice], entries: &mut [T], of: fn(&mut T) -> &mut Range<usize>) {
    let (mut starts, mut ends) = (Mapper::new(splices), Mapper::new(splices));
    for entry in entries.iter_mut() {
        let range = of(entry);
        let start = starts.start(range.start);
        *range = start..ends.end(range.end).max(start);
    }
}

/// The range that `of` gives of each entry that only one of `new` and `old`, both ascending, has.
fn apart<T: PartialEq>(new: &[T], old: &[T], of: fn(&T) -> &Range<usize>) -> Vec<Range<usize>> {
    let mut apart = Vec::new();
    let (mut new, mut old) = (new.iter().peekable(), old.iter().peekable());
    loop {
        let next = match (new.peek(), old.peek()) {
            (Some(a), Some(b)) if a == b => {
                old.next();
                new.next();
                continue;
            }
            (Some(a), Some(b)) if of(a).start <= of(b).start => new.next(),
            (_, Some(_)) => old.next(),
            (_, None) => new.next(),
        };
        let Some(entry) = next else {
            return apart;
        };
        apart.push(of(entry).clone());
    }
}

impl Document {
    /// Reads a lexer's or a parser's file in one pass, as [`Self::read_org`] reads Org.
    pub(super) fn read_lexyacc(&mut self, watch: &Stopwatch) -> Option<Parsed> {
        let limit = match self.lexyacc {
            None => self.limits.0,
            Some(_) => self.limits.1,
        };
        let file = match self.language {
            Language::Ocamllex => File::Lexer,
            _ => File::Parser,
        };
        let whole: String = self.text.chunks().collect();
        let table = Table(lexyacc::read(&whole, file));
        let mut spent = Spent::default();
        spent.add(watch);
        if spent.total() >= limit {
            return Some(self.fail(Failure::TooSlow));
        }
        match &self.lexyacc {
            Some(old) => {
                let changed = (table.changed(old).into_iter())
                    .map(|range| lines(&self.text, range, self.max_piece));
                self.pending.add(changed.collect::<Vec<_>>());
            }
            None => self.pending.all(self.highlights.len()),
        }
        self.lexyacc = Some(table);
        self.current = true;
        None
    }

    /// Paints `piece` from the table, with the pieces of OCaml it meets, each whole; and says what range it painted, as
    /// [`Self::highlight_org`] does.
    pub(super) fn highlight_lexyacc(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        // Never: it is called only for a document with a table.
        let Some(table) = &self.lexyacc else {
            return (piece, Piece::Limit);
        };
        let (mut widened, mut blocks) = (piece.clone(), Vec::new());
        let mut texts: Vec<NestedText> = Vec::new();
        for code in table.code_in(&piece) {
            if self.slow.holds(code.start) {
                self.slow.met.push(code.clone());
                continue;
            }
            let runs_on = code.end > piece.end;
            let alone = code.start < piece.start || (code.start == piece.start && runs_on);
            if !alone && runs_on {
                widened.end = code.start;
                break;
            }
            let Some(ranges) = table.read_in(&self.text, code) else {
                continue;
            };
            if alone {
                widened = code.clone();
            }
            texts.push((ranges, Language::Ocaml));
            blocks.push(code.clone());
            if alone {
                break;
            }
        }
        if let Some(kind) = super::vue::untried(&self.text, &texts, queries) {
            queries.prepare(kind);
            return (piece, Piece::Compiled);
        }
        let mut captures = Vec::new();
        for (word, token) in table.words_in(&widened) {
            captures.push(Capture {
                range: word.clone(),
                layer: 0,
                pattern: 0,
                class: Some(class(*token)),
            });
        }
        // Whole, whatever OCaml's grammar takes the number or the name in it for.
        let kept: Vec<_> = (table.words_in(&widened))
            .filter(|(_, token)| *token == Token::Variable)
            .map(|(word, _)| word.clone())
            .collect();
        let defuns = defuns(&table.0, &widened);
        let at = (widened.clone(), 2);
        if let Some(outcome) =
            self.highlight_nested(queries, (texts, &blocks), at, deadline, &mut captures)
        {
            return (widened, outcome);
        }
        let runs = paint_around(&self.text, widened.clone(), captures, &kept);
        (widened, Piece::Done(runs, blocks, Some(defuns)))
    }
}

/// The rules and the named patterns that meet `piece`, in order.
fn defuns(read: &Read, piece: &Range<usize>) -> Vec<Defun> {
    let first = (read.items).partition_point(|item| item.range.end <= piece.start);
    (read.items[first..].iter())
        .take_while(|item| item.range.start < piece.end)
        .map(|item| Defun {
            range: item.range.clone(),
            name: item.name.clone(),
            kind: if item.is_pattern {
                DefunKind::Constant
            } else {
                DefunKind::Function
            },
        })
        .collect()
}

/// What a word is drawn as.
fn class(token: Token) -> Highlight {
    match token {
        Token::Comment => Highlight::Comment,
        Token::String => Highlight::String,
        Token::Keyword => Highlight::Keyword,
        Token::Name => Highlight::Function,
        Token::Variable => Highlight::Macro,
        Token::Type => Highlight::Type,
    }
}

#[cfg(test)]
mod tests;
