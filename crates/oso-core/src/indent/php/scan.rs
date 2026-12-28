//! Reading one line of a PHP file (ADR 0366): the `<?php` and `?>` it holds, and in the code the
//! brackets it opens and closes, its strings, heredocs and comments, and where statements end.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward, so a line costs its length,
//! but for a `}` or an `endif`, which looks past the pieces of PHP that hold nothing.
//!
//! - A `?>` ends the code in a `//` or `#` comment too, but not in a string or a `/* */` comment. It ends
//!   a statement, as a `;` does.
//! - In a `"` string, a heredoc's aside, a `{$` holds code up to its `}`, whose quotes end nothing.

use super::super::pass::{MAX_DEPTH, is_word_byte};
use super::{BLOCK_WORDS, END_WORDS, Inside, Kind, Next, Open, Php, WORD_BYTES, Word, is_one_of};

/// The words before a condition's `(`, or a list of what is looped over: a body follows its `)`.
const CONDITIONS: [&[u8]; 8] = [
    b"if", b"elseif", b"while", b"for", b"foreach", b"switch", b"catch", b"declare",
];

impl Word {
    /// The heredoc's word that `rest`, after a `<<<`, starts, if nothing but the word is there. It reads
    /// forward, and past the word only where one is, so that a line full of `<<<` costs its length.
    fn after(rest: &[u8]) -> Option<Self> {
        let rest = rest.trim_ascii_start();
        let quote = rest.first().filter(|byte| matches!(byte, b'"' | b'\''));
        let rest = &rest[usize::from(quote.is_some())..];
        let (word, after) = rest.split_at(word_len(rest));
        let after = match quote {
            Some(quote) => after.strip_prefix(std::slice::from_ref(quote))?,
            None => after,
        };
        let whole = !word.is_empty() && after.trim_ascii_start().is_empty();
        whole.then(|| Self::of(word))
    }

    fn of(word: &[u8]) -> Self {
        let mut bytes = [0; WORD_BYTES];
        let kept = word.len().min(WORD_BYTES);
        bytes[..kept].copy_from_slice(&word[..kept]);
        Self {
            bytes,
            len: word.len(),
        }
    }

    /// Where the heredoc ends on `line`, if it does: past its word, which starts the line.
    fn end(self, line: &[u8]) -> Option<usize> {
        let start = line
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        let len = line[start..]
            .iter()
            .take_while(|&&byte| is_word_byte(byte))
            .count();
        (Self::of(&line[start..start + len]) == self).then_some(start + len)
    }
}

impl Php {
    /// Reads a line, `line` without its line break, whose text starts at `lead`, indented to `indent`.
    pub(super) fn lex(&mut self, line: &[u8], lead: usize, indent: usize) {
        let mut at = 0;
        if let Inside::Heredoc(word) = self.inside {
            let Some(end) = word.end(line) else {
                return;
            };
            self.inside = Inside::Code;
            at = end;
        }
        while at < line.len() {
            at = match self.inside {
                Inside::Html => self.html(line, at),
                Inside::Quoted(quote) => self.quoted(line, at, quote),
                Inside::Comment { .. } => match find(&line[at..], b"*/") {
                    Some(end) => {
                        self.inside = Inside::Code;
                        at + end + 2
                    }
                    None => line.len(),
                },
                // Set at a line's end alone.
                Inside::Heredoc(_) => line.len(),
                Inside::Code => self.code(line, at, indent.saturating_add(at.saturating_sub(lead))),
            };
        }
    }

    /// Reads the HTML from `at` up to a `<?php`, `<?=` or `<?`, but not `<?xml`, and past it.
    fn html(&mut self, line: &[u8], at: usize) -> usize {
        let Some(tag) = find(&line[at..], b"<?") else {
            return line.len();
        };
        let after = at + tag + 2;
        let word = line[after..]
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
        if line[after..after + word].eq_ignore_ascii_case(b"xml") {
            return after;
        }
        self.inside = Inside::Code;
        self.push(Open::new(Kind::Piece, self.opens_at));
        let php = line[after..after + word].eq_ignore_ascii_case(b"php");
        let echo = usize::from(line.get(after) == Some(&b'='));
        after + if php { word } else { echo }
    }

    /// Leaves the code at a `?>`: the piece at hand goes, if nothing in it is open.
    fn leave(&mut self) {
        self.inside = Inside::Html;
        self.end();
        if self.deeper > 0 {
            return;
        }
        if self.open.len() > 1
            && self
                .open
                .last()
                .is_some_and(|open| open.kind == Kind::Piece)
        {
            self.open.pop();
            self.end();
        }
    }

    /// Ends the statement at hand.
    fn end(&mut self) {
        if let Some(open) = self.open.last_mut().filter(|_| self.deeper == 0) {
            open.end();
        }
    }

    fn push(&mut self, open: Open) {
        if self.deeper > 0 || self.open.len() == MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
        } else {
            self.braces += usize::from(open.kind == Kind::Brace);
            self.open.push(open);
        }
    }

    /// Reads one token of code from `at`, at `column`.
    fn code(&mut self, line: &[u8], at: usize, column: usize) -> usize {
        let rest = &line[at..];
        match rest[0] {
            b' ' | b'\t' | b'\r' => return at + 1,
            b'?' if rest.starts_with(b"?>") => {
                self.leave();
                return at + 2;
            }
            b'/' if rest.starts_with(b"/*") => {
                self.inside = Inside::Comment { column };
                return at + 2;
            }
            b'#' if rest.starts_with(b"#[") => {
                self.token(line, at);
                let mut open = Open::new(Kind::Bracket, self.opens_at);
                open.attribute = true;
                self.push(open);
                return at + 2;
            }
            b'#' | b'/' if rest[0] == b'#' || rest.starts_with(b"//") => {
                return find(rest, b"?>").map_or(line.len(), |end| at + end);
            }
            b'}' | b')' | b']' => {
                self.close(rest[0]);
                return at + 1;
            }
            b';' => {
                self.end();
                return at + 1;
            }
            b',' => {
                if let Some(open) = self.open.last_mut().filter(|open| open.list) {
                    open.end();
                }
                return at + 1;
            }
            b':' if !rest.starts_with(b"::") => {
                self.colon();
                return at + 1;
            }
            _ => {}
        }
        self.token(line, at);
        match rest[0] {
            b'{' | b'(' | b'[' => {
                self.bracket(line, at);
                at + 1
            }
            quote @ (b'"' | b'\'' | b'`') => {
                self.inside = Inside::Quoted(quote);
                at + 1
            }
            b'<' if rest.starts_with(b"<<<") => match Word::after(&rest[3..]) {
                Some(word) => {
                    self.inside = Inside::Heredoc(word);
                    line.len()
                }
                None => at + 3,
            },
            b'$' => at + 1 + word_len(&rest[1..]),
            byte if is_word_byte(byte) => at + self.word(line, at),
            _ if matches!(rest.get(..2), Some(b"&&" | b"||" | b"::" | b"->")) => {
                if let Some(open) = self.open.last_mut() {
                    open.boolean = matches!(rest[0], b'&' | b'|');
                }
                at + 2
            }
            _ => at + 1,
        }
    }

    /// Counts a token at `at` that is no closer and no end: it starts a statement where none is at
    /// hand, or the body of the header before it.
    fn token(&mut self, line: &[u8], at: usize) {
        let opens_at = self.opens_at;
        let switch = self.open[self.around()].switch;
        let Some(open) = self.open.last_mut().filter(|_| self.deeper == 0) else {
            return;
        };
        let rest = &line[at..];
        // An `else if` is one statement, and a header's `{` is its own.
        let body = open.header && rest[0] != b'{' && line[..at].iter().all(u8::is_ascii_whitespace);
        if body {
            open.end();
        }
        open.header = false;
        open.boolean = false;
        if !open.begun {
            open.begun = true;
            open.statement = opens_at;
            let scope = rest[word_len(rest)..].starts_with(b"::");
            open.block = rest[0] == b'{' || is_one_of(rest, &BLOCK_WORDS) && !scope;
            // In a piece of PHP of its own too.
            let label = matches!(open.kind, Kind::Brace | Kind::Colon | Kind::Piece);
            open.label = switch && label && is_one_of(rest, &[b"case", b"default"]);
            open.cases |= open.label;
        }
    }

    /// Reads the word at `at`, and returns its length: what a `(`, `{` or `:` after it belongs to.
    fn word(&mut self, line: &[u8], at: usize) -> usize {
        let len = word_len(&line[at..]);
        let word = &line[at..at + len];
        // `$a->if` and `A::class` are names.
        let name = line[..at].ends_with(b"->") || line[..at].ends_with(b"::");
        if name || self.deeper > 0 {
            return len;
        }
        if is_one_of(word, &END_WORDS) {
            self.close_colon();
            if is_one_of(word, &[b"else", b"elseif"]) {
                self.token(line, at);
            }
        }
        let Some(open) = self.open.last_mut() else {
            return len;
        };
        // Its `(` is next, past blanks: a closure's `use` has one.
        let called = line[at + len..].trim_ascii_start().first() == Some(&b'(');
        if is_one_of(word, &[b"switch"]) {
            open.next = Next::Switch;
        } else if is_one_of(word, &[b"match"]) || is_one_of(word, &[b"use"]) && !called {
            open.next = Next::List;
        }
        open.header = is_one_of(word, &[b"else", b"do", b"try", b"finally"]);
        open.asks = called && is_one_of(word, &CONDITIONS);
        len
    }

    /// Opens the bracket at `at`.
    fn bracket(&mut self, line: &[u8], at: usize) {
        let opens_at = self.opens_at;
        let Some(top) = self.open.last_mut().filter(|_| self.deeper == 0) else {
            self.deeper = self.deeper.saturating_add(1);
            return;
        };
        let kind = match line[at] {
            b'{' => Kind::Brace,
            b'(' => Kind::Paren,
            _ => Kind::Bracket,
        };
        let mut open = Open::new(kind, opens_at);
        if kind == Kind::Brace {
            if top.block {
                open.indent = top.statement;
            }
            open.switch = top.next == Next::Switch;
            open.list = top.next == Next::List;
        }
        if kind == Kind::Paren {
            open.condition = std::mem::take(&mut top.asks);
            // One with no name before it groups what it holds.
            let before = line[..at].trim_ascii_end().last();
            let named = before
                .is_some_and(|&byte| is_word_byte(byte) || matches!(byte, b')' | b']' | b'}'));
            open.aligned = open.condition || !named;
        }
        self.push(open);
    }

    /// Closes what `byte` does: a `}` its block, past a piece of PHP that holds nothing. One that
    /// closes nothing open does nothing.
    fn close(&mut self, byte: u8) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let kind = match byte {
            b'}' => Kind::Brace,
            b')' => Kind::Paren,
            _ => Kind::Bracket,
        };
        let at = match kind {
            Kind::Brace => self.brace(),
            _ => self.open.len().checked_sub(1),
        };
        let Some(at) = at else {
            return;
        };
        let closed = self.open[at];
        if closed.kind != kind {
            return;
        }
        self.open.truncate(at);
        self.braces -= usize::from(kind == Kind::Brace);
        let Some(top) = self.open.last_mut() else {
            return;
        };
        // A closure's or a `match`'s ends no statement.
        if kind == Kind::Brace && top.block || closed.attribute {
            top.end();
        } else {
            top.header = closed.condition;
        }
    }

    /// A `:` ends a label, and after a header opens what goes to its `endif`.
    fn colon(&mut self) {
        let Some(top) = self.open.last_mut().filter(|_| self.deeper == 0) else {
            return;
        };
        if top.label {
            top.end();
        } else if top.header {
            let mut open = Open::new(Kind::Colon, top.statement);
            open.switch = top.next == Next::Switch;
            self.push(open);
        }
    }

    /// Closes what an `if (…):` holds, at its `endif`, `else` or the like.
    fn close_colon(&mut self) {
        let at = self.around();
        if self.open[at].kind == Kind::Colon {
            self.open.truncate(at);
            self.end();
        }
    }

    /// Reads a string that goes on past its line, from `at`, as far as its end or the line's.
    fn quoted(&mut self, line: &[u8], mut at: usize, quote: u8) -> usize {
        while let Some(&byte) = line.get(at) {
            match byte {
                b'\\' => at += 2,
                b'{' if quote != b'\'' && line.get(at + 1) == Some(&b'$') => {
                    at = code_in_string(line, at + 1);
                }
                _ if byte == quote => {
                    self.inside = Inside::Code;
                    return at + 1;
                }
                _ => at += 1,
            }
        }
        line.len()
    }
}

/// Where the code of a `{$` in a string ends, whose `$` is at `at`: past its `}`, or the line's end.
fn code_in_string(line: &[u8], mut at: usize) -> usize {
    let mut depth = 1usize;
    let mut quote = None;
    while let Some(&byte) = line.get(at) {
        match (quote, byte) {
            (Some(_), b'\\') => at += 1,
            (Some(open), _) if byte == open => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'{') => depth += 1,
            (None, b'}') if depth == 1 => return at + 1,
            (None, b'}') => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    line.len()
}

fn word_len(text: &[u8]) -> usize {
    text.iter().take_while(|&&byte| is_word_byte(byte)).count()
}

fn find(text: &[u8], what: &[u8]) -> Option<usize> {
    text.windows(what.len()).position(|found| found == what)
}
