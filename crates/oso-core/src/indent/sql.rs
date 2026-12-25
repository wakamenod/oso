//! SQL's indentation rules (ADR 0348), over the pieces `crate::sql` reads: strings, comments and
//! `$tag$`s, the brackets, `CASE`, and the blocks of a routine's body.
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - A statement starts at its block's column, 0 outside any, and `;` ends it, or what
//!   `DELIMITER` named.
//! - A query's clause words (`words::is_clause`) go at its statement's column, and any other line
//!   that goes on with a statement one level in. So do the queries of `FOR … IN`, `RETURN QUERY`,
//!   `OPEN` and a cursor, whose clauses are one level in from it.
//! - A bracket that ends its line takes what it holds one level in from its line, and its closer
//!   goes back there. One with more after it lines up what it holds with that, and its closer with
//!   the bracket. A query in one is a statement of its own.
//! - `CASE` and, in a routine or a `$tag$` body, `BEGIN`, `IF`, the loops, a `DECLARE` alone on its
//!   line and `EXCEPTION`'s handlers take what they hold one level in.
//! - A line inside a string, a block comment or `COPY`'s data keeps its indentation.

mod blocks;
mod frames;
mod words;

use std::ops::Range;

use frames::{Frame, Kind, Last, Statement, With};
pub(crate) use words::starts_with_closing_word;
use words::{Lower, is_block_word, is_clause, is_query};

use super::pass::{Columns, Head, Lexer, MAX_DEPTH, is_word_byte, measure};
use super::{Answer, Settings};
use crate::sql::{State, Token};

#[derive(Clone)]
pub(super) struct Sql {
    settings: Settings,
    state: State,
    open: Vec<Frame>,
    /// Brackets and blocks open past [`MAX_DEPTH`].
    deeper: usize,
    /// How many of `open` hold statements: a routine's body is open while there is one.
    bodies: usize,
    /// The statement at hand outside any frame.
    top: Statement,
}

/// The line being read, as far as its pieces need it.
struct Reading<'a> {
    text: &'a str,
    columns: Columns<'a>,
    indent: usize,
    /// Whether nothing but comments came before on the line.
    first: bool,
    /// Whether the line starts with a clause's word.
    clause: bool,
    /// The column of the bracket that the piece before opened.
    bracket: Option<usize>,
}

/// How a line starts: its first piece and what the word after it is.
#[derive(Clone, Copy, Default)]
struct Start<'a> {
    token: Option<Token>,
    text: &'a str,
    word: Lower,
    next: Lower,
}

impl<'a> Start<'a> {
    /// How `text` starts where the lines before leave `state`.
    fn of(mut state: State, text: &'a str) -> Self {
        let mut start = Self::default();
        let mut read = 0;
        state.read(text, |range, token| {
            if token == Token::Comment {
                return;
            }
            let piece = &text[range];
            match read {
                0 => {
                    start.token = Some(token);
                    start.text = piece;
                    start.word = Lower::of(piece, token);
                }
                1 => start.next = Lower::of(piece, token),
                _ => {}
            }
            read += 1;
        });
        start
    }

    fn is_clause(&self) -> bool {
        is_clause(self.word.as_str(), self.next.as_str())
    }
}

impl Lexer for Sql {
    const MORE: &'static [&'static str] = super::pass::OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            open: Vec::new(),
            deeper: 0,
            bodies: 0,
            top: Statement::default(),
        }
    }

    /// `CREATE` at a line's start, but not that of a schema's elements or a body's, which are
    /// indented, and `DELIMITER`, as what ends a statement may have changed there.
    fn is_anchor(line: &[u8]) -> bool {
        let is = |word: &[u8]| {
            line.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
                && line.get(word.len()).is_none_or(|&byte| !is_word_byte(byte))
        };
        matches!(line.first(), Some(b'c' | b'C' | b'd' | b'D'))
            && (is(b"create") || is(b"delimiter"))
    }

    fn is_inside(&self) -> bool {
        self.state.is_inside()
    }

    fn is_in_comment(&self) -> bool {
        self.state.is_in_comment()
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if words::opens(line) {
            column = column.saturating_add(size);
        }
        if words::closes(head) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn line(&mut self, text: &str, indent: usize) {
        let mut state = self.state;
        let lead = measure(text, self.settings.tab_width());
        let start = if state.is_kept() || lead.blank {
            Start::default()
        } else {
            Start::of(state, &text[lead.bytes..])
        };
        if start.token.is_some() {
            self.statement_mut().line_starts();
        }
        let mut reading = Reading {
            text,
            columns: Columns::new(text, lead.bytes, indent, self.settings.tab_width()),
            indent,
            first: true,
            clause: self.is_clause(&start),
            bracket: None,
        };
        state.read(text, |range, token| self.piece(&mut reading, range, token));
        self.state = state;
        self.line_ends();
    }

    fn answer(&self, head: &Head, _new: bool) -> Option<Answer> {
        if self.state.is_kept() {
            return Some(Answer::Keep);
        }
        let text = head.text();
        // A character cut at the head's end belongs to a piece that no rule reads.
        let text = match std::str::from_utf8(text) {
            Ok(text) => text,
            Err(error) => std::str::from_utf8(&text[..error.valid_up_to()]).unwrap_or(""),
        };
        let start = Start::of(self.state, text);
        if start.token == Some(Token::Directive) {
            return Some(Answer::Column(0));
        }
        if self.deeper > 0 {
            return None;
        }
        Some(Answer::Column(self.place(&start)))
    }
}

impl Sql {
    fn size(&self) -> usize {
        self.settings.indent_size()
    }

    /// The statement, or a bracket's element, at hand.
    fn statement(&self) -> &Statement {
        self.open.last().map_or(&self.top, |frame| &frame.statement)
    }

    fn statement_mut(&mut self) -> &mut Statement {
        match self.open.last_mut() {
            Some(frame) => &mut frame.statement,
            None => &mut self.top,
        }
    }

    fn kind(&self) -> Option<Kind> {
        self.open.last().map(|frame| frame.kind)
    }

    /// Where a statement that starts here goes.
    fn next_statement(&self) -> usize {
        self.open.last().map_or(0, |frame| frame.next(self.size()))
    }

    /// Whether a line that starts with `start` starts a query or a clause of one.
    fn is_clause(&self, start: &Start<'_>) -> bool {
        let (word, statement) = (start.word.as_str(), self.statement());
        if statement.begun {
            statement.query.is_some() && start.is_clause()
        } else {
            is_query(word)
        }
    }

    /// Where a line that starts with `start` goes.
    fn place(&self, start: &Start<'_>) -> usize {
        let top = self.open.last();
        if start.text == ")"
            && let Some(at) = self.innermost_bracket()
        {
            return self.open[at].close;
        }
        if start.token == Some(Token::DollarQuote)
            && let Some(at) = self.innermost(|kind| kind == Kind::Tag)
        {
            return self.open[at].close;
        }
        if let Some(column) = self.block_word(start.word.as_str()) {
            return column;
        }
        let statement = self.statement();
        if !statement.begun {
            return self.next_statement();
        }
        if let Some(frame) = top {
            match frame.kind {
                Kind::List => return self.element(frame, start),
                Kind::Case => return frame.body.saturating_add(self.size()),
                Kind::If if frame.condition => return frame.body,
                _ => {}
            }
        }
        if start.is_clause() || statement.starts_query(start.word.as_str()) {
            let then = statement.last == Last::Then;
            if let Some(column) = self.clause_column(start.word.as_str()).filter(|_| !then) {
                return column;
            }
        }
        let column = statement.query.unwrap_or(statement.column);
        if statement.with == With::SameLine && statement.last == Last::Comma {
            return column;
        }
        column.saturating_add(self.size())
    }

    /// Where the clause that `word` starts goes, if the statement has a query, or gets one by it.
    fn clause_column(&self, word: &str) -> Option<usize> {
        let statement = self.statement();
        if statement.merge && !matches!(word, "using" | "on" | "when" | "returning") {
            return None;
        }
        statement.query.or_else(|| {
            statement
                .starts_query(word)
                .then(|| statement.query_column(self.size()))
        })
    }

    /// Where a line that starts with `word` goes, if the word opens, parts or closes the block it
    /// is in.
    fn block_word(&self, word: &str) -> Option<usize> {
        if !is_block_word(word) {
            return None;
        }
        let frame = self.open.last();
        let statement = self.statement();
        if word == "end" {
            return self.innermost(Kind::has_end).map(|at| self.open[at].close);
        }
        if word == "begin" && statement.routine {
            return Some(statement.column);
        }
        if matches!(word, "loop" | "do") && statement.repeats {
            return Some(statement.column);
        }
        if matches!(word, "when" | "using") && statement.merge {
            return Some(statement.column);
        }
        let frame = frame?;
        let between = !statement.begun;
        match (frame.kind, word) {
            (Kind::Case, "when" | "else") => Some(frame.body),
            (Kind::Arms, "when" | "else") if between || frame.condition => Some(frame.body),
            (Kind::Block, "when") if between && frame.handlers => Some(frame.body),
            (Kind::Block, "exception") | (Kind::Loop, "until") if between => Some(frame.close),
            (Kind::Declare, "begin") if between => Some(frame.close),
            (Kind::If, "else" | "elsif" | "elseif") if between => Some(frame.close),
            (Kind::If, "then") if frame.condition => Some(frame.close),
            _ => None,
        }
    }

    /// Where a line that goes on with an element of the bracket `frame` goes: with an operator or
    /// a clause between, with the elements, and otherwise one level in from them.
    fn element(&self, frame: &Frame, start: &Start<'_>) -> usize {
        let word = start.word.as_str();
        let operator = start.token == Some(Token::Punctuation) && start.text != "("
            || matches!(word, "and" | "or" | "xor")
            || start.is_clause();
        if operator || frame.statement.last == Last::Operator {
            frame.body
        } else {
            frame.body.saturating_add(self.size())
        }
    }

    /// The innermost frame of a kind that `is` holds for, not past the `$tag$` this is in.
    fn innermost(&self, is: impl Fn(Kind) -> bool) -> Option<usize> {
        for (at, frame) in self.open.iter().enumerate().rev() {
            if is(frame.kind) {
                return Some(at);
            }
            if frame.kind == Kind::Tag {
                break;
            }
        }
        None
    }

    /// The bracket that a `)` closes: the innermost, past a `CASE` with no `END`.
    fn innermost_bracket(&self) -> Option<usize> {
        let at = self
            .open
            .iter()
            .rposition(|frame| frame.kind != Kind::Case)?;
        self.open[at].kind.is_bracket().then_some(at)
    }

    fn push(&mut self, kind: Kind, close: usize) {
        if self.deeper > 0 || self.open.len() >= MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
            return;
        }
        let body = if kind == Kind::Tag {
            close
        } else {
            close.saturating_add(self.size())
        };
        self.bodies += usize::from(kind.is_body());
        self.open.push(Frame::new(kind, close, body));
    }

    /// Closes the frame at `at` and those in it.
    fn close(&mut self, at: usize) {
        let closed = self.open.drain(at..);
        let bodies = closed.filter(|frame| frame.kind.is_body()).count();
        self.bodies -= bodies;
    }

    /// Reads one piece of a line.
    fn piece(&mut self, line: &mut Reading<'_>, range: Range<usize>, token: Token) {
        if matches!(token, Token::Comment | Token::Data) {
            return;
        }
        let text = line.text;
        let piece = &text[range.clone()];
        let first = std::mem::replace(&mut line.first, false);
        let bracket = line.bracket.take();
        if matches!(token, Token::Terminator | Token::Directive) {
            self.open.clear();
            (self.deeper, self.bodies) = (0, 0);
            self.top = Statement::default();
            return;
        }
        if self.deeper > 0 {
            let word = Lower::of(piece, token);
            match (piece, word.as_str()) {
                ("(", _) | (_, "begin" | "case") => self.deeper = self.deeper.saturating_add(1),
                (")", _) | (_, "end") => self.deeper -= 1,
                _ => {}
            }
            return;
        }
        // More after a bracket on its line: what it holds lines up with that, and its closer with
        // the bracket.
        if let Some(column) = bracket
            && piece != ")"
            && let Some(frame) = self.open.last_mut()
        {
            frame.close = column;
            frame.body = line.columns.at(range.start);
        }
        match piece {
            ";" if token == Token::Punctuation => {
                while self
                    .kind()
                    .is_some_and(|kind| kind.is_bracket() || kind == Kind::Case)
                {
                    self.open.pop();
                }
                *self.statement_mut() = Statement::default();
            }
            "(" => {
                self.begins("", first.then_some(line.indent));
                self.statement_mut().last = Last::Operand;
                self.push(Kind::List, line.indent);
                line.bracket = Some(line.columns.at(range.start));
            }
            ")" => {
                if let Some(at) = self.innermost_bracket() {
                    self.close(at);
                }
                self.statement_mut().last = Last::Operand;
            }
            "," => {
                let list = self.kind() == Some(Kind::List);
                let statement = self.statement_mut();
                statement.begun &= !list;
                statement.last = Last::Comma;
            }
            _ if token == Token::DollarQuote => self.tag(first.then_some(line.indent)),
            _ => {
                let word = Lower::of(piece, token);
                let place = first.then_some(line.indent);
                if word.as_str().is_empty() {
                    self.begins("", place);
                    self.statement_mut().last = if token == Token::Punctuation {
                        Last::Operator
                    } else {
                        Last::Operand
                    };
                } else {
                    self.word(line, word.as_str(), token, place);
                }
            }
        }
    }
}
