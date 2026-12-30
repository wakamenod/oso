//! OCaml's indentation rules (ADR 0378), as `ocamlformat` writes: one level in for what a word such as `=`,
//! `then` or `struct` opens, the body of a `match` arm two levels in from its `|`, and what follows an `in`
//! or a `;` under what stands before.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A construct has the column of the line it starts, or, further along a line, of what is around it. So a
//!   `|` after `let f = function` goes one level in from the `let`.
//! - An arm's body follows the arms already in its `match`: one level where they have one.
//! - What is in a bracket lines up with the first thing after the bracket, or goes one level in if the
//!   bracket ends its line.
//! - After `if … then … else` on one line, an early way out, the next line keeps the column.
//! - Nothing in OCaml ends a statement for sure, so after what may be complete a new line keeps the column of
//!   the line before. A line with text there goes on with the statement, one level in.
//! - A line inside a string or a comment keeps its indentation.

mod open;
mod parts;
mod place;
mod words;

use open::{Frame, Kind};
pub(crate) use words::starts_with_closing_word;
use words::{Token, character, is_directive, is_word, next_token};

use super::pass::{Columns, HEAD_BYTES, Head, Lexer, MAX_DEPTH, lead as lead_of};
use super::{Answer, Settings};

/// A string that goes on past its line.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Text {
    /// One of `"`.
    Str,
    /// One that ends with `|`, this name and `}`.
    Quoted(Vec<u8>),
}

/// What the code before leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// An opener, or the end of a statement: another starts.
    Fresh,
    /// What another operand must follow.
    Operator,
    /// The same, and it goes to this column if it starts a line.
    Value(usize),
    /// A label, whose value goes to this column if it starts a line.
    Label(usize),
    /// What may be complete.
    Operand,
}

/// A token's place.
#[derive(Clone, Copy)]
struct At {
    column: usize,
    /// Whether it starts its line.
    first: bool,
    /// Its line's indentation.
    indent: usize,
}

pub(super) struct Ocaml {
    settings: Settings,
    /// How many comments are open.
    comments: usize,
    /// The string the line ended in, in a comment or not.
    text: Option<Text>,
    /// The file's items first, at column 0, and never taken out.
    open: Vec<Frame>,
    /// Whether more was open than [`MAX_DEPTH`], until the next item at the line's start.
    lost: bool,
    before: Before,
    /// The number of the line at hand, counted from the anchor.
    line: usize,
    /// The indentation of the last line that is not blank.
    last: usize,
    /// The column that line stood at before the command moved it.
    stood: usize,
    /// Whether the token before is an operator that starts its line.
    leads: bool,
    /// What was open where the line at hand started with an argument's label, if it did.
    label: Option<usize>,
}

impl Lexer for Ocaml {
    const MORE: &'static [&'static str] = super::pass::OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            comments: 0,
            text: None,
            open: vec![Frame::new(Kind::Items, 0, 0, 0)],
            lost: false,
            before: Before::Fresh,
            line: 0,
            last: 0,
            stood: 0,
            leads: false,
            label: None,
        }
    }

    fn is_anchor(line: &[u8]) -> bool {
        const WORDS: &[&[u8]] = &[
            b"let",
            b"type",
            b"module",
            b"val",
            b"open",
            b"include",
            b"exception",
            b"external",
            b"class",
        ];
        // The `let` of an expression that is not indented, if the line is short enough to tell.
        let local = line.len() < HEAD_BYTES && line.trim_ascii_end().ends_with(b" in");
        !local && WORDS.iter().any(|word| is_word(line, word))
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        const OPENERS: &[&[u8]] = &[
            b"struct", b"sig", b"object", b"begin", b"do", b"then", b"else",
        ];
        let size = settings.indent_size();
        let line = line.trim_ascii_end();
        let word = line
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_lowercase());
        let word = &line[line.len() - word.count()..];
        let opens = OPENERS.contains(&word)
            || line.ends_with(b" =")
            || line.ends_with(b"->")
            || matches!(line.last(), Some(b'(' | b'[' | b'{'));
        let closes = matches!(head.first(), Some(b')' | b']' | b'}'))
            || is_word(head, b"end")
            || is_word(head, b"done");
        let column = column.saturating_add(if opens { size } else { 0 });
        column.saturating_sub(if closes { size } else { 0 })
    }

    fn is_inside(&self) -> bool {
        self.comments > 0 || self.text.is_some()
    }

    fn is_in_comment(&self) -> bool {
        self.comments > 0
    }

    fn line(&mut self, text: &str, indent: usize) {
        self.line += 1;
        let bytes = text.as_bytes();
        let lead = bytes
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        if bytes[lead..].iter().all(|&byte| byte == b'\r') {
            return;
        }
        if !self.is_inside() && is_directive(bytes) {
            return;
        }
        self.stood = lead_of([text], self.settings.tab_width()).1;
        self.leads = false;
        self.label = None;
        let mut columns = Columns::new(text, lead, indent, self.settings.tab_width());
        let mut at = if self.is_inside() { 0 } else { lead };
        self.last = indent;
        let mut first = !self.is_inside();
        while at < bytes.len() {
            if self.is_inside() {
                at = self.pass_text(bytes, at);
                continue;
            }
            if matches!(bytes[at], b' ' | b'\t' | b'\r') {
                at += 1;
                continue;
            }
            let place = At {
                column: columns.at(at),
                first,
                indent,
            };
            at += self.token(&bytes[at..], place);
            first = false;
        }
        self.end_of_line();
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.text.is_some() {
            return Some(Answer::Keep);
        }
        if self.comments > 0 {
            return Some(head.in_comment(new, None, self.last));
        }
        if self.lost {
            return None;
        }
        let text = head.text();
        if head.is_flush() && is_directive(text) {
            return Some(Answer::Keep);
        }
        if text.is_empty() {
            return Some(Answer::Column(match self.before {
                Before::Operand => self.last,
                Before::Value(column) | Before::Label(column) => column,
                _ => self.top().next(),
            }));
        }
        let column = self.column_of(text);
        // The first arm's body stands where its author put it, if that is one level in.
        let top = self.top();
        let size = self.settings.indent_size();
        if !new && self.is_first_body() && head.column() == top.stood + size {
            return Some(Answer::Column(top.column + size));
        }
        Some(column.map_or(Answer::Keep, Answer::Column))
    }
}

/// Where the string `text` starts inside of ends, or none if it goes on.
fn end_of_string(text: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(byte) = text.get(at) {
        match byte {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
    None
}

/// Where the quoted string named `id` that `text` starts inside of ends, or none if it goes on.
fn end_of_quoted(text: &[u8], id: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(bar) = text[at..].iter().position(|&byte| byte == b'|') {
        at += bar + 1;
        let rest = &text[at..];
        if rest.starts_with(id) && rest.get(id.len()) == Some(&b'}') {
            return Some(at + id.len() + 1);
        }
    }
    None
}

impl Ocaml {
    fn top(&self) -> &Frame {
        &self.open[self.open.len() - 1]
    }

    fn top_mut(&mut self) -> &mut Frame {
        let last = self.open.len() - 1;
        &mut self.open[last]
    }

    /// Reads on in the string or the comment the text at `at` is in, and gives where it stopped.
    fn pass_text(&mut self, bytes: &[u8], at: usize) -> usize {
        let rest = &bytes[at..];
        if let Some(text) = &self.text {
            let end = match text {
                Text::Str => end_of_string(rest),
                Text::Quoted(id) => end_of_quoted(rest, id),
            };
            let Some(end) = end else {
                return bytes.len();
            };
            self.text = None;
            return at + end;
        }
        if rest.starts_with(b"*)") {
            self.comments -= 1;
            return at + 2;
        }
        // A comment holds comments, strings and characters, and what else is in it says nothing.
        at + match rest[0] {
            b'(' | b'"' | b'{' => self.opens_text(rest).unwrap_or(1),
            b'\'' => character(rest),
            _ => 1,
        }
    }

    /// Opens the comment or the string `text` starts with, if it does, and gives its opener's length.
    fn opens_text(&mut self, text: &[u8]) -> Option<usize> {
        match next_token(text) {
            Token::Comment => {
                self.comments += 1;
                Some(2)
            }
            Token::Str => {
                self.text = Some(Text::Str);
                Some(1)
            }
            Token::Quoted { len, id } => {
                self.text = Some(Text::Quoted(text[id..len - 1].to_vec()));
                Some(len)
            }
            _ => None,
        }
    }

    /// The nearest frame that is `wanted`, not past what holds the code at hand.
    fn nearest(&self, wanted: impl Fn(Kind) -> bool) -> Option<usize> {
        for (at, frame) in self.open.iter().enumerate().rev() {
            if wanted(frame.kind) {
                return Some(at);
            }
            if frame.kind.holds() {
                return None;
            }
        }
        None
    }

    /// The nearest frame that is `wanted`, whatever is open in it.
    fn innermost(&self, wanted: impl Fn(Kind) -> bool) -> Option<usize> {
        self.open.iter().rposition(|frame| wanted(frame.kind))
    }

    /// The items the code at hand is among, if one can start here.
    fn items(&self) -> Option<usize> {
        let at = self.nearest(|kind| kind == Kind::Items)?;
        let after = at + 1 == self.open.len() && self.before == Before::Fresh;
        (after || self.before == Before::Operand).then_some(at)
    }

    /// Whether the line at hand starts the body of the first arm of its `match` to have one of its own.
    fn is_first_body(&self) -> bool {
        let top = self.top();
        top.kind == Kind::Arm
            && top.content.is_none()
            && self.open[self.open.len() - 2].width.is_none()
    }

    fn push(&mut self, kind: Kind, column: usize, body: usize) {
        if self.open.len() >= MAX_DEPTH {
            self.lost = true;
            return;
        }
        self.open.push(Frame::new(kind, column, body, self.line));
    }

    /// Reads the token `text` starts with, at `at`, and gives its length.
    fn token(&mut self, text: &[u8], at: At) -> usize {
        let token = next_token(text);
        if self.lost {
            return self.opens_text(text).unwrap_or(match token {
                Token::Word(len) | Token::Other(len) => len,
                _ => 1,
            });
        }
        match token {
            Token::Comment => return self.opens_text(text).unwrap_or(1),
            Token::Str | Token::Quoted { .. } => {
                self.operand(at);
                return self.opens_text(text).unwrap_or(1);
            }
            Token::Word(len) => {
                self.word(&text[..len], at);
                return len;
            }
            Token::Other(len) => {
                self.other(&text[..len], at);
                return len;
            }
            Token::Open(len) | Token::Attribute(len) => {
                self.bracket(len, at);
                return len;
            }
            Token::Close(len) => {
                if let Some(bracket) = self.innermost(|kind| kind == Kind::Bracket) {
                    self.open.truncate(bracket);
                }
                self.before = Before::Operand;
                return len;
            }
            Token::Semicolon => {
                self.leave_conditions();
                self.before = Before::Fresh;
            }
            Token::End => {
                if let Some(items) = self.nearest(|kind| kind == Kind::Items) {
                    self.open.truncate(items + 1);
                }
                self.before = Before::Fresh;
                return 2;
            }
            Token::Comma => {
                // `if a then b, c else …` is one `if`; `else b, c` ends it.
                if self.top().kind == Kind::Else {
                    self.leave_conditions();
                }
                self.before = Before::Operator;
            }
            Token::Bar => self.bar(at),
            Token::Arrow => {
                self.arrow();
                return 2;
            }
            Token::Equals(len) => {
                self.equals(at);
                return len;
            }
            Token::Colon => self.colon(),
            Token::Operator(len) => {
                self.start(at);
                self.leads = at.first;
                if at.first {
                    self.top_mut().operand = None;
                }
                self.before = Before::Operator;
                return len;
            }
        }
        1
    }
}
