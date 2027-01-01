//! Reading a buffer's text a token at a time, forward or backward, with what each run of it is
//! (ADR 0190): code, a string or a comment, as the highlights or the lexed lines tell.
//!
//! Must not depend on: `window` or `word`; it reads text and runs over a display snapshot.
//!
//! A reader passes space, punctuation and comments, and gives the next string or run of symbol
//! characters as one atom, and each bracket alone. A mark goes with what it follows, so a token
//! ends at a display cluster's end. In OCaml some words are brackets (`words`, ADR 0378). Every byte
//! of code read costs one from the budget, and a string or comment passed costs what it holds, at
//! most a seek.

use std::ops::Range;

use super::lex::{self, LINE_MAX};
use super::lines::LexAhead;
use super::part::{Mark, marks};
use super::{Kind, ScanError, Syntax, Table, Within, charge};
use crate::display_map::cell::is_mark;
use crate::motion::{SEEK_COST, WalkBudget};
use crate::syntax::{Highlight, Runs};

mod behind;
mod words;

pub(super) use behind::Behind;
use words::Word;

/// What a reader found, in its own direction: going backward, a closer is entered and an
/// opener left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// A string or a run of symbol characters, now behind the reader.
    Atom,
    /// A bracket that goes one level in.
    Enter,
    /// A bracket that goes one level out.
    Leave,
    /// The end of what it may read.
    End,
}

impl Mark {
    /// What a reader finds in it: nothing in a comment.
    fn token(self) -> Option<Token> {
        match self {
            Self::Enter => Some(Token::Enter),
            Self::Leave => Some(Token::Leave),
            Self::Atom => Some(Token::Atom),
            Self::Comment => None,
        }
    }
}

/// A reader in either direction.
pub(super) trait Read {
    fn token(&mut self) -> Result<Token, ScanError>;

    /// Where it is.
    fn pos(&self) -> usize;

    /// Whether it reads inside a string or a comment, whose ends are a containing
    /// expression's.
    fn confined(&self) -> bool;
}

/// What highlighting calls a run.
fn kind_of(highlight: Option<Highlight>) -> Kind {
    match highlight {
        Some(Highlight::String) => Kind::Str,
        Some(Highlight::Comment) => Kind::Comment,
        _ => Kind::Code,
    }
}

fn is_symbol(table: Table, c: char) -> bool {
    c.is_alphanumeric()
        || c == '_'
        || match table {
            Table::Script
            | Table::Dart
            | Table::Java
            | Table::Groovy
            | Table::Php
            | Table::Perl => c == '$',
            Table::Css
            | Table::Scss
            | Table::Terraform
            | Table::Graphql
            | Table::Html
            | Table::Blade
            | Table::BladeHtml
            | Table::Yaml
            | Table::Cabal => c == '-',
            // `with-test`, `conf-g++` (ADR 0378).
            Table::Opam => matches!(c, '-' | '+'),
            // `@x`, `$x`, and names that end in `?` or `!` (ADR 0192).
            Table::Ruby => matches!(c, '@' | '$' | '?' | '!'),
            // `x'` and `foldl'` (ADR 0375), and `'a` (ADR 0378).
            Table::Haskell | Table::Ocaml | Table::Lexyacc => c == '\'',
            // `--flag`, `$x`, `run.sh` (ADR 0192).
            Table::Shell | Table::Makefile | Table::Dockerfile | Table::Just => {
                matches!(c, '-' | '$' | '.')
            }
            // `public_name`, `%{lib:a}`, `../a.ml`, `@check`, `copy_files#` (ADR 0378).
            Table::Dune => matches!(
                c,
                '-' | '.' | '/' | '+' | '@' | '#' | ':' | '=' | '<' | '>' | '*' | '!' | '?' | '\\'
            ),
            // `use-package`, `my/f`, `1+`, `string=`, `?a`, `\,` (ADR 0228).
            Table::Lisp => matches!(
                c,
                '-' | '+'
                    | '*'
                    | '/'
                    | '<'
                    | '>'
                    | '='
                    | '!'
                    | '?'
                    | '$'
                    | '%'
                    | '&'
                    | ':'
                    | '^'
                    | '~'
                    | '.'
                    | '@'
                    | '\\'
            ),
            _ => false,
        }
}

/// Whether a tag's `<` and `>` are brackets.
fn has_tags(table: Table) -> bool {
    matches!(table, Table::Html | Table::Blade | Table::BladeHtml)
}

pub(super) fn is_closer(table: Table, c: char) -> bool {
    matches!(c, ')' | ']' | '}') || (has_tags(table) && c == '>')
}

/// Whether `c` opens a bracket, `next` the character after it: in HTML, a `<` that starts a
/// tag, a comment or a doctype.
pub(super) fn is_opener(table: Table, c: char, next: Option<char>) -> bool {
    matches!(c, '(' | '[' | '{')
        || (has_tags(table)
            && c == '<'
            && next.is_some_and(|n| n.is_alphabetic() || matches!(n, '/' | '!' | '?')))
}

/// Whether `c` may extend the cluster before it: only a character past ASCII may.
fn extends(c: char) -> bool {
    !c.is_ascii() && is_mark(c)
}

/// The string or comment whose text holds `offset` past its first byte, with what it is: a
/// reader that starts there reads only inside it.
pub(super) fn around(
    syntax: &Syntax<'_>,
    offset: usize,
    budget: &mut WalkBudget,
) -> Result<Option<(Range<usize>, Kind)>, ScanError> {
    let syntax = &syntax.at(offset, budget)?;
    charge(budget, SEEK_COST)?;
    if let Some(highlights) = syntax.highlights {
        return Ok(highlights
            .run_at(offset)
            .map(|(range, highlight)| (range, kind_of(highlight)))
            .filter(|(range, kind)| *kind != Kind::Code && range.start < offset));
    }
    let bounds = syntax.bounds();
    if !lex::lexes(syntax.table) || offset == bounds.start {
        return Ok(None);
    }
    let display = syntax.display;
    let mut start = offset;
    let mut back = Vec::new();
    'back: for piece in display.text_before(offset) {
        for &b in piece.as_bytes().iter().rev() {
            if b == b'\n' || start == bounds.start {
                break 'back;
            }
            if back.len() == LINE_MAX {
                // What was read is charged, so that many cursors on a long line stop at the
                // budget (ADR 0218).
                charge(budget, back.len())?;
                return Ok(None);
            }
            back.push(b);
            start -= 1;
        }
    }
    back.reverse();
    let mut line = back;
    'ahead: for piece in display.text_in(offset..bounds.end) {
        for &b in piece.as_bytes() {
            if line.len() == LINE_MAX {
                charge(budget, line.len())?;
                return Ok(None);
            }
            line.push(b);
            if b == b'\n' {
                break 'ahead;
            }
        }
    }
    charge(budget, line.len())?;
    let mut runs = Vec::new();
    lex::lex(syntax.table, &line, start, &mut runs);
    Ok(runs
        .into_iter()
        .find(|(range, kind)| *kind != Kind::Code && range.start < offset && offset < range.end))
}

/// Where runs come from going forward.
enum RunsAhead<'a> {
    /// All code.
    Plain,
    Highlighted(Runs<'a>),
    Lexed(Box<LexAhead<'a>>),
}

/// A reader going forward.
pub(super) struct Ahead<'a, 'b> {
    table: Table,
    pieces: std::iter::Peekable<Box<dyn Iterator<Item = &'a str> + 'a>>,
    /// What is left of the piece at hand.
    piece: &'a str,
    pos: usize,
    limit: usize,
    confined: bool,
    runs: RunsAhead<'a>,
    /// The run that holds `pos`, once looked up.
    run: (Range<usize>, Kind),
    /// The piece of a Blade template it reads in, until it leaves it.
    within: Option<Within>,
    /// Where it starts, if that is inside a word.
    mid_word: Option<usize>,
    /// A Blade template's pieces, the next one last.
    marks: Vec<(Range<usize>, Mark)>,
    budget: &'b mut WalkBudget,
}

impl<'a, 'b> Ahead<'a, 'b> {
    /// A reader from `from` to the buffer's end, or to the end of the string or comment that
    /// holds it.
    pub(super) fn new(
        syntax: &Syntax<'a>,
        from: usize,
        budget: &'b mut WalkBudget,
    ) -> Result<Self, ScanError> {
        let syntax = &syntax.at(from, budget)?;
        let display = syntax.display;
        let bounds = syntax.bounds();
        let mut marks = marks(syntax, budget)?;
        marks.reverse();
        let (limit, confined, runs) = match around(syntax, from, budget)? {
            Some((range, _)) => (range.end, true, RunsAhead::Plain),
            None => {
                let runs =
                    match syntax.highlights {
                        Some(highlights) => {
                            RunsAhead::Highlighted(highlights.runs(from..display.len()))
                        }
                        None if lex::lexes(syntax.table) => RunsAhead::Lexed(Box::new(
                            LexAhead::new(display, syntax.table, bounds.clone(), from, budget)?,
                        )),
                        None => RunsAhead::Plain,
                    };
                (bounds.end, syntax.within.is_some(), runs)
            }
        };
        let within = syntax.within.filter(|_| limit == bounds.end);
        let before = if words::has_brackets(syntax.table) {
            (display.text_before(from)).find_map(|piece| piece.chars().next_back())
        } else {
            None
        };
        let pieces: Box<dyn Iterator<Item = &'a str> + 'a> =
            Box::new(display.text_in(from..within.map_or(limit, |within| within.outer_end)));
        Ok(Self {
            table: syntax.table,
            pieces: pieces.peekable(),
            piece: "",
            pos: from,
            limit,
            confined,
            runs,
            run: (from..from, Kind::Code),
            within,
            mid_word: (before.is_some_and(|c| is_symbol(syntax.table, c))).then_some(from),
            marks,
            budget,
        })
    }

    fn charge(&mut self, bytes: usize) -> Result<(), ScanError> {
        charge(self.budget, bytes)
    }

    /// The character at `pos`.
    fn peek(&mut self) -> Option<char> {
        while self.piece.is_empty() {
            self.piece = self.pieces.next()?;
        }
        self.piece.chars().next()
    }

    /// The character after the one at `pos`.
    fn peek_second(&mut self) -> Option<char> {
        let mut chars = self.piece.chars();
        chars.next();
        chars
            .next()
            .or_else(|| self.pieces.peek().and_then(|piece| piece.chars().next()))
    }

    fn bump(&mut self, c: char) {
        self.piece = &self.piece[c.len_utf8()..];
        self.pos += c.len_utf8();
    }

    /// What the byte at `pos` is.
    fn kind(&mut self) -> Result<Kind, ScanError> {
        while self.pos >= self.run.0.end {
            let next = match &mut self.runs {
                RunsAhead::Plain => None,
                RunsAhead::Highlighted(runs) => runs
                    .next()
                    .map(|(range, highlight)| (range, kind_of(highlight))),
                RunsAhead::Lexed(lexed) => match lexed.next() {
                    Some((run, cost)) => {
                        charge(self.budget, cost)?;
                        Some(run)
                    }
                    None => None,
                },
            };
            self.run = next.unwrap_or((self.pos..usize::MAX, Kind::Code));
        }
        Ok(if self.pos >= self.run.0.start {
            self.run.1
        } else {
            Kind::Code
        })
    }

    /// Passes the text up to `end`.
    fn skip_to(&mut self, end: usize) {
        while self.pos < end {
            if self.peek().is_none() {
                return;
            }
            let mut take = (end - self.pos).min(self.piece.len());
            while !self.piece.is_char_boundary(take) {
                take += 1;
            }
            self.piece = &self.piece[take..];
            self.pos += take;
        }
    }

    /// Passes the marks after a token, which are its cluster's.
    fn marks(&mut self) -> Result<(), ScanError> {
        while self.pos < self.limit && self.kind()? == Kind::Code {
            match self.peek() {
                Some(c) if extends(c) => {
                    self.charge(c.len_utf8())?;
                    self.bump(c);
                }
                _ => break,
            }
        }
        Ok(())
    }

    /// Passes the rest of the atom that starts with `first`, and returns its word.
    fn rest_of_atom(&mut self, first: char) -> Result<Word, ScanError> {
        let mut word = Word::new(first);
        while self.pos < self.limit && self.kind()? == Kind::Code {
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

impl Ahead<'_, '_> {
    /// What it comes to here of a Blade template's pieces, now behind it: the end of the one it reads in,
    /// or the one that starts here.
    fn mark(&mut self) -> Result<Option<Mark>, ScanError> {
        if let Some(within) = self.within
            && self.pos >= self.limit
        {
            self.within = None;
            if within.outer_end == self.pos {
                return Ok(None);
            }
            self.skip_to(within.outer_end);
            self.limit = self.pos;
            return Ok(Some(Mark::Leave));
        }
        while let Some((range, mark)) = self.marks.last() {
            if self.pos < range.start {
                break;
            }
            let (end, mark, here) = (range.end, *mark, self.pos == range.start);
            self.marks.pop();
            if here {
                self.charge((end - self.pos).min(SEEK_COST))?;
                self.skip_to(end);
                return Ok(Some(mark));
            }
        }
        Ok(None)
    }

    /// The next character of code and where it is, passing strings and comments as
    /// [`Read::token`] does: `None` at the end of what it may read.
    pub(super) fn code_char(&mut self) -> Result<Option<(usize, char)>, ScanError> {
        loop {
            if self.pos >= self.limit {
                return Ok(None);
            }
            if self.kind()? != Kind::Code {
                let end = self.run.0.end.min(self.limit);
                self.charge((end - self.pos).min(SEEK_COST))?;
                self.skip_to(end);
                continue;
            }
            let Some(c) = self.peek() else {
                return Ok(None);
            };
            self.charge(c.len_utf8())?;
            let at = self.pos;
            self.bump(c);
            return Ok(Some((at, c)));
        }
    }
}

impl Read for Ahead<'_, '_> {
    fn token(&mut self) -> Result<Token, ScanError> {
        loop {
            if let Some(mark) = self.mark()? {
                match mark.token() {
                    Some(token) => return Ok(token),
                    None => continue,
                }
            }
            if self.pos >= self.limit {
                return Ok(Token::End);
            }
            let kind = self.kind()?;
            if kind != Kind::Code {
                let end = self.run.0.end.min(self.limit);
                self.charge((end - self.pos).min(SEEK_COST))?;
                self.skip_to(end);
                if kind == Kind::Str {
                    return Ok(Token::Atom);
                }
                continue;
            }
            let Some(c) = self.peek() else {
                return Ok(Token::End);
            };
            self.charge(c.len_utf8())?;
            if is_closer(self.table, c) {
                self.bump(c);
                self.marks()?;
                return Ok(Token::Leave);
            }
            let next = if c == '<' { self.peek_second() } else { None };
            if is_opener(self.table, c, next) {
                self.bump(c);
                self.marks()?;
                return Ok(Token::Enter);
            }
            let whole = self.mid_word != Some(self.pos) && !self.confined;
            self.bump(c);
            if is_symbol(self.table, c) {
                let word = self.rest_of_atom(c)?;
                return Ok(match word.bracket(self.table, false).filter(|_| whole) {
                    Some(true) => Token::Enter,
                    Some(false) => Token::Leave,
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
