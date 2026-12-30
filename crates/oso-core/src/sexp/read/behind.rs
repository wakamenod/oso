//! The reader that goes backward (ADR 0190), as [`super::Ahead`] does forward.
//!
//! Must not depend on: `window` or `word`; it reads text and runs over a display snapshot.

use std::ops::Range;

use super::words::{self, Word};
use super::{Read, Token, around, extends, has_tags, is_closer, is_opener, is_symbol, kind_of};
use crate::motion::{SEEK_COST, WalkBudget};
use crate::sexp::lex;
use crate::sexp::lines::LexBehind;
use crate::sexp::part::{Mark, marks};
use crate::sexp::{Kind, ScanError, Syntax, Table, Within, charge};
use crate::syntax::RunsBefore;

/// Where runs come from going backward.
enum RunsBehind<'a> {
    Plain,
    Highlighted(RunsBefore<'a>),
    Lexed(Box<LexBehind<'a>>),
}

/// A reader going backward.
pub(in crate::sexp) struct Behind<'a, 'b> {
    table: Table,
    pieces: Box<dyn Iterator<Item = &'a str> + 'a>,
    /// What is left of the piece at hand, read from its end.
    piece: &'a str,
    pos: usize,
    limit: usize,
    confined: bool,
    runs: RunsBehind<'a>,
    run: (Range<usize>, Kind),
    /// The character after `pos`, if known.
    after: Option<char>,
    /// The piece of a Blade template it reads in, until it leaves it.
    within: Option<Within>,
    /// A Blade template's pieces, the next one back last.
    marks: Vec<(Range<usize>, Mark)>,
    budget: &'b mut WalkBudget,
}

impl<'a, 'b> Behind<'a, 'b> {
    /// A reader from `from` back to the buffer's start, or to the start of the string or
    /// comment that holds it.
    pub(in crate::sexp) fn new(
        syntax: &Syntax<'a>,
        from: usize,
        budget: &'b mut WalkBudget,
    ) -> Result<Self, ScanError> {
        let syntax = &syntax.at(from, budget)?;
        let display = syntax.display;
        let bounds = syntax.bounds();
        let marks = marks(syntax, budget)?;
        let (limit, confined, runs) = match around(syntax, from, budget)? {
            Some((range, _)) => (range.start, true, RunsBehind::Plain),
            None => {
                let runs = match syntax.highlights {
                    Some(highlights) => RunsBehind::Highlighted(highlights.runs_before(from)),
                    None if lex::lexes(syntax.table) => {
                        let lexed = LexBehind::new(display, syntax.table, bounds.clone(), from);
                        RunsBehind::Lexed(Box::new(lexed))
                    }
                    None => RunsBehind::Plain,
                };
                (bounds.start, syntax.within.is_some(), runs)
            }
        };
        let within = syntax.within.filter(|_| limit == bounds.start);
        let after = if words::has_brackets(syntax.table) {
            // Whether it starts inside a word.
            (display.text_in(from..display.len())).find_map(|piece| piece.chars().next())
        } else if has_tags(syntax.table) && from < display.len() {
            let (_, end) = display.cluster_at(from);
            display
                .text_in(from..end.max(from))
                .find_map(|piece| piece.chars().next())
        } else {
            None
        };
        Ok(Self {
            table: syntax.table,
            pieces: Box::new(display.text_before(from)),
            piece: "",
            pos: from,
            limit,
            confined,
            runs,
            run: (from..from, Kind::Code),
            after,
            within,
            marks,
            budget,
        })
    }

    fn charge(&mut self, bytes: usize) -> Result<(), ScanError> {
        charge(self.budget, bytes)
    }

    /// The character before `pos`.
    fn peek(&mut self) -> Option<char> {
        while self.piece.is_empty() {
            self.piece = self.pieces.next()?;
        }
        self.piece.chars().next_back()
    }

    fn bump(&mut self, c: char) {
        self.piece = &self.piece[..self.piece.len() - c.len_utf8()];
        self.pos -= c.len_utf8();
        self.after = Some(c);
    }

    /// What the byte before `pos` is.
    fn kind(&mut self) -> Result<Kind, ScanError> {
        while self.pos <= self.run.0.start {
            let next = match &mut self.runs {
                RunsBehind::Plain => None,
                RunsBehind::Highlighted(runs) => runs
                    .next()
                    .map(|(range, highlight)| (range, kind_of(highlight))),
                RunsBehind::Lexed(lexed) => match lexed.next() {
                    Some((run, cost)) => {
                        charge(self.budget, cost)?;
                        Some(run)
                    }
                    None => None,
                },
            };
            self.run = next.unwrap_or((0..self.pos, Kind::Code));
        }
        Ok(if self.pos <= self.run.0.end {
            self.run.1
        } else {
            Kind::Code
        })
    }

    /// Passes the text back to `start`.
    fn skip_to(&mut self, start: usize) {
        while self.pos > start {
            if self.peek().is_none() {
                return;
            }
            let take = (self.pos - start).min(self.piece.len());
            let mut cut = self.piece.len() - take;
            while !self.piece.is_char_boundary(cut) {
                cut -= 1;
            }
            self.pos -= self.piece.len() - cut;
            self.piece = &self.piece[..cut];
        }
        self.after = None;
    }

    /// Passes the rest of the atom that ends with `last`, and returns its word, read backward.
    fn rest_of_atom(&mut self, last: char) -> Result<Word, ScanError> {
        let mut word = Word::new(last);
        // A Blade directive's name ends one too.
        while self.pos > self.limit && !self.at_mark() && self.kind()? == Kind::Code {
            match self.peek() {
                Some(c) if is_symbol(self.table, c) || extends(c) => {
                    self.charge(c.len_utf8())?;
                    self.bump(c);
                    word.push(c);
                }
                _ => break,
            }
        }
        Ok(word)
    }
}

impl Behind<'_, '_> {
    /// Whether a piece of a Blade template ends here.
    fn at_mark(&self) -> bool {
        (self.marks.iter().rev().map(|(range, _)| range.end))
            .find(|&end| end <= self.pos)
            .is_some_and(|end| end == self.pos)
    }

    /// What it comes to here of a Blade template's pieces, now behind it: the start of the one it reads
    /// in, or the one that ends here.
    fn mark(&mut self) -> Result<Option<Mark>, ScanError> {
        if let Some(within) = self.within
            && self.pos <= self.limit
        {
            self.within = None;
            self.skip_to(within.outer_start);
            self.limit = self.pos;
            return Ok(Some(Mark::Leave));
        }
        while let Some((range, mark)) = self.marks.last() {
            if self.pos > range.end {
                break;
            }
            let (start, mark, here) = (range.start, *mark, self.pos == range.end);
            self.marks.pop();
            if here {
                self.charge((self.pos - start).min(SEEK_COST))?;
                self.skip_to(start);
                return Ok(Some(mark.back()));
            }
        }
        Ok(None)
    }
}

impl Read for Behind<'_, '_> {
    fn token(&mut self) -> Result<Token, ScanError> {
        loop {
            if let Some(mark) = self.mark()? {
                match mark.token() {
                    Some(token) => return Ok(token),
                    None => continue,
                }
            }
            if self.pos <= self.limit {
                return Ok(Token::End);
            }
            let kind = self.kind()?;
            if kind != Kind::Code {
                let start = self.run.0.start.max(self.limit);
                self.charge((self.pos - start).min(SEEK_COST))?;
                self.skip_to(start);
                if kind == Kind::Str {
                    return Ok(Token::Atom);
                }
                continue;
            }
            let Some(c) = self.peek() else {
                return Ok(Token::End);
            };
            self.charge(c.len_utf8())?;
            let mut after = self.after;
            self.bump(c);
            // A mark goes with the character it follows.
            let mut base = c;
            while extends(base) && self.pos > self.limit && self.kind()? == Kind::Code {
                let Some(b) = self.peek() else { break };
                self.charge(b.len_utf8())?;
                after = Some(base);
                self.bump(b);
                base = b;
            }
            if is_closer(self.table, base) {
                return Ok(Token::Enter);
            }
            if is_opener(self.table, base, after) {
                return Ok(Token::Leave);
            }
            if is_symbol(self.table, base) {
                // One with a mark on its last letter is no such word, as going forward.
                let whole =
                    !self.confined && base == c && !after.is_some_and(|c| is_symbol(self.table, c));
                let word = self.rest_of_atom(base)?;
                return Ok(match word.bracket(self.table, true).filter(|_| whole) {
                    Some(true) => Token::Leave,
                    Some(false) => Token::Enter,
                    None => Token::Atom,
                });
            }
        }
    }

    fn pos(&self) -> usize {
        self.pos
    }

    fn confined(&self) -> bool {
        self.confined
    }
}
