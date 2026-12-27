//! Python's indentation rules (ADR 0347). A line's indentation there is what the program means,
//! so the rules offer a place to a new line and never move one that starts a statement: `TAB`
//! and `DEL` go through the levels it could take instead ([`Places`]).
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A new line goes one level in after a `:` that ends its statement, to the block around after
//!   `return`, `pass`, `break`, `continue` or `raise`, to a comment's column after a comment,
//!   and otherwise where the statement before starts.
//! - In a bracket whose opener ends its line, a line goes one level past the line of the opener,
//!   and the closer back to it; in one with more after its opener, both line up with what comes
//!   first. After a `\`, a line goes one level past its statement.
//! - A line inside a string keeps its indentation.
//! - `else`, `elif`, `except`, `finally` and `case` go with a block that can take them.
//! - A word that only starts a statement, such as `def`, ends a bracket left open before it, so
//!   that one being typed does not take the lines below in.
//! - An f-string is read as any other string: a quote of its own kind inside its `{}`, which
//!   Python takes since 3.12, ends it and another starts, so the two come out even.

mod words;

pub(crate) use words::may_start_with_clause;
use words::{Clause, LEAVING, Str, clause, lead, starts_statement, starts_with_any, string_end};

use super::pass::{
    self, Columns, Head, Lexer, MAX_COLUMN, MAX_DEPTH, is_word_byte, starts_with_word,
};
use super::{Answer, Budget, Settings};
use crate::rope::Rope;

/// What a compound statement is, as far as the clauses after it care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `if` and `elif`.
    If,
    /// `for` and `while`.
    Loop,
    Try,
    Except,
    /// The `else` of a `try`.
    TryElse,
    Match,
    Case,
    /// One no clause goes with, such as `def`.
    Other,
}

impl Kind {
    fn takes(self, clause: Clause) -> bool {
        match clause {
            Clause::Elif => self == Self::If,
            Clause::Else => matches!(self, Self::If | Self::Loop | Self::Except),
            Clause::Except => matches!(self, Self::Try | Self::Except),
            Clause::Finally => matches!(self, Self::Try | Self::Except | Self::TryElse),
            Clause::Case => matches!(self, Self::Match | Self::Case),
        }
    }
}

/// A compound statement around the line at hand, or just before it.
#[derive(Clone, Copy, Debug)]
struct Block {
    indent: usize,
    kind: Kind,
}

/// The statement at hand.
#[derive(Clone, Copy, Debug, Default)]
struct Statement {
    start: usize,
    /// What it is, if it is a compound one.
    kind: Option<Kind>,
    /// Whether it starts with one of [`LEAVING`].
    leaves: bool,
    /// Whether it starts with `match`, a keyword only if a `:` ends the line.
    may_match: bool,
}

/// A bracket still open.
#[derive(Clone, Copy, Debug)]
struct Bracket {
    /// The indentation of its opener's line.
    base: usize,
    /// The column of what follows its opener on the line, if anything does.
    first: Option<usize>,
}

pub(super) struct Python {
    settings: Settings,
    string: Option<Str>,
    brackets: Vec<Bracket>,
    /// Brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// The compound statements a line here could be in or go on with, each deeper than the one
    /// before.
    blocks: Vec<Block>,
    statement: Statement,
    /// Whether the line before ended with `\`.
    continues: bool,
    /// The indentation of the last line that started outside a string.
    base: usize,
    /// The deepest a statement could go here.
    deepest: usize,
    /// Where a new one goes.
    next: usize,
    /// The column of the comment just before, if a comment is.
    comment: Option<usize>,
}

impl Lexer for Python {
    const MORE: &'static [&'static str] = &[",", "+", "-", "*", "/", "%", "&", "|", "="];

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            string: None,
            brackets: Vec::new(),
            deeper: 0,
            blocks: Vec::new(),
            statement: Statement::default(),
            continues: false,
            base: 0,
            deepest: 0,
            next: 0,
            comment: None,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut brackets = std::mem::take(&mut self.brackets);
        let mut blocks = std::mem::take(&mut self.blocks);
        brackets.clear();
        blocks.clear();
        *self = Self {
            brackets,
            blocks,
            ..Self::fresh(settings)
        };
    }

    /// A `def` or a `class` with its name and what follows one: prose in a docstring at the
    /// margin may start with the word alone.
    fn is_anchor(line: &[u8]) -> bool {
        let line = line.strip_prefix(b"async ").unwrap_or(line);
        let (name, after): (_, &[u8]) = if let Some(name) = line.strip_prefix(b"def ") {
            (name, b"([")
        } else if let Some(name) = line.strip_prefix(b"class ") {
            (name, b"([:")
        } else {
            return false;
        };
        let len = name.iter().take_while(|&&byte| is_word_byte(byte)).count();
        len > 0 && name.get(len).is_some_and(|byte| after.contains(byte))
    }

    fn is_inside(&self) -> bool {
        self.string.is_some()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let lead = lead(bytes);
        let mut at = 0;
        if let Some(string) = self.string {
            let (end, open) = string_end(bytes, 0, string);
            if open {
                return;
            }
            self.string = None;
            at = end;
        } else {
            let rest = &bytes[lead..];
            if rest.is_empty() {
                if self.continues {
                    self.finish(false);
                }
                return;
            }
            if rest[0] == b'#' {
                if !self.goes_on() {
                    self.comment = Some(indent);
                }
                return;
            }
            if self.goes_on() && !starts_statement(rest) {
                self.base = indent;
            } else {
                self.begin(indent, rest);
            }
            at = at.max(lead);
        }
        let columns = Columns::new(text, lead, indent, self.settings.tab_width());
        self.scan(bytes, at, columns);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.string.is_some() {
            return Some(Answer::Keep);
        }
        let head = head.text();
        if let Some(place) = self.place_going_on(head) {
            return place.map(Answer::Column);
        }
        // A blank line starts no statement: Org's `RET` asks about the new line so.
        if !new && !head.is_empty() {
            return Some(Answer::Keep);
        }
        let clause = clause(head).and_then(|clause| self.takers(clause).next());
        Some(Answer::Column(clause.unwrap_or_else(|| self.new_line())))
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if matches!(
            line.trim_ascii_end().last(),
            Some(b':' | b'(' | b'[' | b'{')
        ) {
            column = column.saturating_add(size);
        } else if starts_with_any(line, &LEAVING) {
            column = column.saturating_sub(size);
        }
        if matches!(head.first(), Some(b')' | b']' | b'}')) || clause(head).is_some() {
            column = column.saturating_sub(size);
        }
        column
    }
}

impl Python {
    /// Whether the line here goes on with the statement before.
    fn goes_on(&self) -> bool {
        self.continues || self.deeper > 0 || !self.brackets.is_empty()
    }

    /// Starts a statement at `indent` whose text is `rest`.
    fn begin(&mut self, indent: usize, rest: &[u8]) {
        self.brackets.clear();
        self.deeper = 0;
        self.continues = false;
        let mut beside = None;
        while let Some(block) = self.blocks.last().filter(|block| block.indent >= indent) {
            beside = (block.indent == indent).then_some(block.kind);
            self.blocks.pop();
        }
        let after_async = rest.strip_prefix(b"async ").map(<[u8]>::trim_ascii_start);
        let rest = after_async.unwrap_or(rest);
        let is = |word: &[u8]| starts_with_word(rest, word);
        let in_match = self
            .blocks
            .last()
            .is_some_and(|block| block.kind == Kind::Match);
        let kind = match clause(rest) {
            Some(Clause::Elif) => Some(Kind::If),
            Some(Clause::Else) if beside == Some(Kind::Except) => Some(Kind::TryElse),
            Some(Clause::Else | Clause::Finally) => Some(Kind::Other),
            Some(Clause::Except) => Some(Kind::Except),
            Some(Clause::Case) if in_match => Some(Kind::Case),
            _ if is(b"if") => Some(Kind::If),
            _ if is(b"for") || is(b"while") => Some(Kind::Loop),
            _ if is(b"try") => Some(Kind::Try),
            _ => None,
        };
        self.statement = Statement {
            start: indent,
            kind,
            leaves: starts_with_any(rest, &LEAVING),
            may_match: is(b"match"),
        };
        self.base = indent;
    }

    /// Ends the statement at hand; `opens` says whether a `:` ended it.
    fn finish(&mut self, opens: bool) {
        self.continues = false;
        self.comment = None;
        let Statement {
            start,
            kind,
            leaves,
            may_match,
        } = self.statement;
        self.deepest = if opens {
            start.saturating_add(self.settings.indent_size())
        } else {
            start
        };
        self.next = match self.blocks.last() {
            _ if opens || !leaves => self.deepest,
            Some(around) => around.indent,
            None => 0,
        };
        let kind = match kind {
            None if opens && may_match => Some(Kind::Match),
            None if opens => Some(Kind::Other),
            kind => kind,
        };
        if let Some(kind) = kind
            && self.blocks.len() < MAX_DEPTH
        {
            self.blocks.push(Block {
                indent: start,
                kind,
            });
        }
    }

    /// Reads the line's code from `at`, outside a string, and what its end leaves.
    fn scan(&mut self, bytes: &[u8], mut at: usize, mut columns: Columns<'_>) {
        // Whether the last bracket opened has nothing after it yet.
        let mut bare = false;
        let mut last = 0;
        while let Some(&byte) = bytes.get(at) {
            if matches!(byte, b' ' | b'\t') {
                at += 1;
                continue;
            }
            if byte == b'#' {
                break;
            }
            if byte == b'\\' && at + 1 == bytes.len() {
                self.continues = true;
                return;
            }
            if std::mem::take(&mut bare)
                && let Some(bracket) = self.brackets.last_mut()
            {
                bracket.first = Some(columns.at(at));
            }
            last = byte;
            match byte {
                b'"' | b'\'' => {
                    let triple = bytes[at..].starts_with(&[byte; 3]);
                    let string = Str {
                        quote: byte,
                        triple,
                    };
                    let from = at + if triple { 3 } else { 1 };
                    let (end, open) = string_end(bytes, from, string);
                    if open {
                        self.string = Some(string);
                        return;
                    }
                    at = end;
                    continue;
                }
                b'(' | b'[' | b'{' if self.brackets.len() < MAX_DEPTH => {
                    self.brackets.push(Bracket {
                        base: self.base,
                        first: None,
                    });
                    bare = true;
                }
                b'(' | b'[' | b'{' => self.deeper += 1,
                b')' | b']' | b'}' if self.deeper > 0 => self.deeper -= 1,
                b')' | b']' | b'}' => {
                    self.brackets.pop();
                }
                _ => {}
            }
            at += 1;
        }
        self.continues = false;
        if !self.goes_on() {
            self.finish(last == b':');
        }
    }

    /// Where a line that starts with `head` goes if it goes on with the statement before, or
    /// none inside where the brackets are too deep to tell; none outside if it does not.
    #[expect(
        clippy::option_option,
        reason = "whether it goes on, and whether the rules can tell where"
    )]
    fn place_going_on(&self, head: &[u8]) -> Option<Option<usize>> {
        if !self.goes_on() || starts_statement(head) {
            return None;
        }
        if self.deeper > 0 {
            return Some(None);
        }
        let size = self.settings.indent_size();
        let Some(bracket) = self.brackets.last() else {
            return Some(Some(self.statement.start.saturating_add(size)));
        };
        let closes = matches!(head.first(), Some(b')' | b']' | b'}'));
        Some(Some(match bracket.first {
            Some(first) => first,
            None if closes => bracket.base,
            None => bracket.base.saturating_add(size),
        }))
    }

    /// Where a new line that starts no clause goes: the column of a comment just before, if a
    /// statement could be there and the one before opens no block.
    fn new_line(&self) -> usize {
        match self.comment {
            Some(column) if self.deepest == self.statement.start && column <= self.deepest => {
                column
            }
            _ => self.next,
        }
    }

    /// The columns where a block can take `clause`, from the innermost out.
    fn takers(&self, clause: Clause) -> impl Iterator<Item = usize> {
        let size = self.settings.indent_size();
        let mut beside_case = false;
        let blocks = self.blocks.iter().rev();
        blocks.filter_map(move |block| {
            // A `match` whose `case` is above has its place.
            let placed = std::mem::replace(&mut beside_case, block.kind == Kind::Case);
            match block.kind {
                kind if !kind.takes(clause) => None,
                Kind::Match if placed => None,
                Kind::Match => Some(block.indent.saturating_add(size)),
                _ => Some(block.indent),
            }
        })
    }

    /// The columns a statement here could take: the deepest, then each block's around, then 0.
    fn levels(&self) -> Vec<usize> {
        let around = self.blocks.iter().rev().map(|block| block.indent);
        let mut levels = vec![self.deepest];
        levels.extend(around.filter(|&indent| indent < self.deepest));
        levels.push(0);
        levels.dedup();
        levels
    }

    /// What a line that starts with `head` could take, or none if the rules cannot tell.
    fn places(&self, head: &[u8]) -> Option<Places> {
        if self.string.is_some() {
            return None;
        }
        let mut places = Places::default();
        match self.place_going_on(head) {
            Some(place) => {
                let place = place?;
                places.stops.push(place);
                places.levels.push(place);
                places.levels.push(self.statement.start);
                let around = self.blocks.iter().rev().map(|block| block.indent);
                places.levels.extend(around);
                places.levels.push(0);
            }
            None => {
                if let Some(clause) = clause(head) {
                    places.clause = self.takers(clause).collect();
                }
                places.levels = self.levels();
                places.stops.clone_from(if places.clause.is_empty() {
                    &places.levels
                } else {
                    &places.clause
                });
            }
        }
        for columns in [&mut places.stops, &mut places.levels, &mut places.clause] {
            columns.retain(|&column| column <= MAX_COLUMN);
        }
        Some(places)
    }
}

/// The columns one line could take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Places {
    /// Those `TAB` cycles it through, the deepest first: one in a bracket or after a `\`.
    pub(crate) stops: Vec<usize>,
    /// Those `DEL` goes back through, whatever the line starts with.
    pub(crate) levels: Vec<usize>,
    /// If it starts with `else` or another clause's word, those of the blocks that can take it,
    /// the nearest first.
    pub(crate) clause: Vec<usize>,
}

/// The places of each of `rows`, ascending, in one pass: none inside a string, or past the
/// reach or the budget.
pub(super) fn places(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Places>> {
    let mut pass = None;
    rows.iter()
        .map(|&row| {
            let at = rope.line_start(row);
            let mut reached =
                pass::pass_at::<Python>(rope, settings, at, pass.take(), false, budget)?;
            let head = reached.head(settings, budget);
            let places = head.and_then(|head| reached.lexer.places(head.text()));
            pass = Some(reached);
            places
        })
        .collect()
}
