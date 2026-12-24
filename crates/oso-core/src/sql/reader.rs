//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other
//!   character belong to a word, so a piece never ends inside a character.
//! - Each step passes at least a byte, and looks ahead only within the line, past blanks.

use std::ops::Range;

use super::words::{self, Class, Word};
use super::{Copying, Defines, Inside, LONGEST_WORD, Naming, Short, State, Token};

/// Reads one line.
pub(super) struct Reader<'a, F> {
    pub(super) state: &'a mut State,
    pub(super) line: &'a [u8],
    pub(super) at: usize,
    pub(super) piece: F,
}

fn starts_word(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80
}

fn in_word(byte: u8) -> bool {
    starts_word(byte) || byte.is_ascii_digit()
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    /// The byte `ahead` past where it is, or 0 past the line's end.
    fn peek(&self, ahead: usize) -> u8 {
        self.line.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn rest(&self) -> &'a [u8] {
        &self.line[self.at..]
    }

    /// Passes the bytes that `part` holds for.
    fn pass(&mut self, part: impl Fn(u8) -> bool) {
        let len = self.rest().iter().take_while(|&&byte| part(byte)).count();
        self.at += len;
    }

    /// Gives what lies between `start` and where it is, if anything does.
    fn give(&mut self, start: usize, token: Token) {
        if start < self.at {
            (self.piece)(start..self.at, token);
        }
    }

    /// A row of `COPY`'s data, or the `\.` that ends it.
    pub(super) fn data(&mut self) {
        self.at = self.line.len();
        if self.line == br"\." {
            self.state.copying = Copying::None;
            self.give(0, Token::Punctuation);
        } else {
            self.give(0, Token::Data);
        }
    }

    /// The pieces of a line of code, from what the line before left open.
    pub(super) fn code(&mut self) {
        loop {
            match self.state.inside {
                Inside::Code => {}
                Inside::Comment => self.comment(self.at),
                Inside::Quoted { token, .. } => self.quoted(self.at, token),
            }
            self.pass(|byte| byte.is_ascii_whitespace());
            if self.at == self.line.len() {
                return;
            }
            self.one();
        }
    }

    /// One piece of code, which starts here.
    fn one(&mut self) {
        let start = self.at;
        if self.state.delimiter.starts(self.rest()) {
            self.at += self.state.delimiter.as_bytes().len();
            self.state.end_statement();
            return self.give(start, Token::Terminator);
        }
        match self.peek(0) {
            b'-' if self.peek(1) == b'-' => self.line_comment(start),
            b'#' if !matches!(self.peek(1), b'>' | b'-' | b'#' | b'=') => self.line_comment(start),
            b'/' if self.peek(1) == b'*' => {
                self.at += 2;
                self.state.inside = Inside::Comment;
                self.comment(start);
            }
            b'\'' => self.open_quote(start, false),
            b'"' | b'`' => self.open_name(start),
            b'$' => self.dollar(start),
            byte if byte.is_ascii_digit() => {
                self.pass(|byte| in_word(byte) || byte == b'.');
                self.state.after_dot = false;
                self.give(start, Token::Number);
            }
            b'.' if self.peek(1).is_ascii_digit() && !self.state.after_dot => {
                self.at += 1;
                self.pass(in_word);
                self.give(start, Token::Number);
            }
            b':' | b'@' | b'?' => self.parameter(start),
            byte if starts_word(byte) => self.word(start),
            byte => {
                // Both signs of PostgreSQL's `##` at once: the second starts no comment.
                self.at += usize::from(byte == b'#');
                self.sign(start, byte);
            }
        }
    }

    /// Whether the open tag's closing starts here.
    fn closes_tag(&self) -> bool {
        self.peek(0) == b'$' && self.state.tag.starts(self.rest())
    }

    /// To the line's end, or the open tag's closing.
    fn line_comment(&mut self, start: usize) {
        while self.at < self.line.len() && !self.closes_tag() {
            self.at += 1;
        }
        self.give(start, Token::Comment);
    }

    /// A block comment, open since `start`: to the first `*/`.
    fn comment(&mut self, start: usize) {
        while self.at < self.line.len() {
            if self.closes_tag() {
                self.state.inside = Inside::Code;
                break;
            }
            if self.peek(0) == b'*' && self.peek(1) == b'/' {
                self.at += 2;
                self.state.inside = Inside::Code;
                break;
            }
            self.at += 1;
        }
        self.give(start, Token::Comment);
    }

    /// A string, whose opening `'` is here.
    fn open_quote(&mut self, start: usize, escapes: bool) {
        self.at += 1;
        self.state.after_dot = false;
        self.state.begun = true;
        self.state.inside = Inside::Quoted {
            quote: b'\'',
            escapes,
            token: Token::String,
        };
        self.quoted(start, Token::String);
    }

    /// A name in quotes, whose opening quote is here.
    fn open_name(&mut self, start: usize) {
        let quote = self.peek(0);
        self.at += 1;
        // `"schema"."table"`: the table's name is still to come.
        let closes = self.rest().iter().position(|&byte| byte == quote);
        let schema = closes.is_some_and(|at| self.peek(at + 1) == b'.');
        let state = &mut *self.state;
        state.after_dot = false;
        state.begun = true;
        let token = if state.naming == Naming::Part {
            state.naming = Naming::Named;
            Token::DefinitionName
        } else if !schema && std::mem::take(&mut state.table_next) {
            Token::Table
        } else {
            Token::QuotedName
        };
        state.inside = Inside::Quoted {
            quote,
            escapes: false,
            token,
        };
        self.quoted(start, token);
    }

    /// The text of a string or a name, open since `start`: to its quote, which two of stand for
    /// one, or the open tag's closing.
    fn quoted(&mut self, start: usize, token: Token) {
        let Inside::Quoted { quote, escapes, .. } = self.state.inside else {
            return;
        };
        while self.at < self.line.len() {
            if self.closes_tag() {
                self.state.inside = Inside::Code;
                break;
            }
            let byte = self.peek(0);
            let mut closes = byte == quote;
            if closes && self.peek(1) == quote {
                self.at += 2;
                continue;
            }
            // `\'` escapes the quote if a word or another quote follows; else the string may be
            // PostgreSQL's, where a `\` stands for itself, and ends here.
            if byte == b'\\' && quote != b'`' {
                let after = self.peek(2);
                closes = self.peek(1) == quote && !escapes && !in_word(after) && after != quote;
                // A `$` may start the open tag's closing, which no `\` keeps from it.
                if closes || (escapes && self.peek(1) != b'$') || self.peek(1) == quote {
                    self.at = (self.at + 1).min(self.line.len() - 1);
                }
            }
            self.at += 1;
            if closes {
                self.state.inside = Inside::Code;
                break;
            }
        }
        self.give(start, token);
    }

    /// `$tag$`, `$1`, or a `$` alone.
    fn dollar(&mut self, start: usize) {
        if self.closes_tag() {
            self.at += self.state.tag.as_bytes().len();
            self.state.tag = Short::default();
            self.state.depth = 0;
            self.state.begun = true;
            return self.give(start, Token::DollarQuote);
        }
        self.at += 1;
        self.state.after_dot = false;
        if self.peek(0).is_ascii_digit() {
            self.pass(|byte| byte.is_ascii_digit());
            return self.give(start, Token::Parameter);
        }
        if !self.state.tag.is_empty() {
            return self.give(start, Token::Punctuation);
        }
        self.pass(|byte| in_word(byte) && byte < 0x80);
        if self.peek(0) == b'$'
            && let Some(tag) = Short::new(&self.line[start..=self.at])
        {
            self.at += 1;
            self.state.tag = tag;
            // Its code starts a statement of its own.
            self.state.begun = false;
            self.state.naming = Naming::None;
            return self.give(start, Token::DollarQuote);
        }
        let token = if self.at > start + 1 {
            Token::Parameter
        } else {
            Token::Punctuation
        };
        self.give(start, token);
    }

    /// `:name`, `@name`, `@@name` or `?`; but `::` and `:=` are signs.
    fn parameter(&mut self, start: usize) {
        let first = self.peek(0);
        self.at += 1;
        self.state.after_dot = false;
        if first == b':' && matches!(self.peek(0), b':' | b'=') {
            self.at += 1;
            return self.give(start, Token::Punctuation);
        }
        if first == b'@' && self.peek(0) == b'@' {
            self.at += 1;
        }
        let name = self.at;
        self.pass(in_word);
        let token = if self.at > name || first == b'?' {
            Token::Parameter
        } else {
            Token::Punctuation
        };
        self.give(start, token);
    }

    /// Any other sign, a `;` among them.
    fn sign(&mut self, start: usize, byte: u8) {
        self.at += 1;
        let state = &mut *self.state;
        state.after_dot = byte == b'.';
        match byte {
            b';' if state.delimiter.is_empty() && state.tag.is_empty() && state.depth == 0 => {
                state.end_statement();
                return self.give(start, Token::Terminator);
            }
            b';' => {
                state.begun = false;
                state.after_end = false;
                state.table_next = false;
                state.in_from = false;
                state.naming = Naming::None;
            }
            b'.' if state.naming == Naming::Named => state.naming = Naming::Part,
            b'.' => {}
            _ => {
                state.begun = true;
                state.table_next &= matches!(byte, b'(' | b',');
                // `FROM a, b`; but not past a bracket, or an `=` of a join's.
                state.in_from &= byte == b',';
                state.table_next |= state.in_from;
                if state.naming == Naming::Named {
                    state.naming = Naming::None;
                }
            }
        }
        self.give(start, Token::Punctuation);
    }

    /// A word: a name, a known word, or the letter before a string.
    fn word(&mut self, start: usize) {
        // A `$` goes on with a name, but not where it may close a tag or end a statement.
        let dollars = self.state.tag.is_empty() && self.state.delimiter.is_empty();
        self.pass(|byte| in_word(byte) || (byte == b'$' && dollars));
        let mut lower = [0; LONGEST_WORD];
        let word = match lower.get_mut(..self.at - start) {
            Some(lower) => {
                lower.copy_from_slice(&self.line[start..self.at]);
                lower.make_ascii_lowercase();
                std::str::from_utf8(lower).unwrap_or("")
            }
            None => "",
        };
        if self.peek(0) == b'\'' && matches!(word, "e" | "b" | "x" | "n") {
            return self.open_quote(start, word == "e");
        }
        let first = !std::mem::replace(&mut self.state.begun, true);
        if std::mem::take(&mut self.state.after_dot) {
            let token = self.after_dot();
            return self.give(start, token);
        }
        if first && word == "delimiter" && self.line[..start].is_empty() && self.delimiter() {
            return self.give(start, Token::Directive);
        }
        let token = match words::find(word) {
            Some(known) => self.known(known, first),
            None => self.name(),
        };
        self.copying(word, first);
        self.give(start, token);
    }

    /// The name after a `.`.
    fn after_dot(&mut self) -> Token {
        if self.state.naming == Naming::Part {
            self.state.naming = Naming::Named;
            Token::DefinitionName
        } else if self.peek(0) == b'(' {
            self.state.table_next = false;
            Token::Function
        } else if self.state.table_next && self.peek(0) != b'.' {
            self.state.table_next = false;
            Token::Table
        } else {
            Token::Member
        }
    }

    /// A word that is not a known one.
    fn name(&mut self) -> Token {
        self.state.after_end = false;
        match self.state.naming {
            Naming::Part => {
                self.state.naming = Naming::Named;
                return Token::DefinitionName;
            }
            Naming::Named => self.state.naming = Naming::None,
            Naming::Made | Naming::None => {}
        }
        // Of `schema.table`, the last part is the table's.
        if self.state.table_next && self.peek(0) == b'.' {
            return Token::Name;
        }
        let table = std::mem::take(&mut self.state.table_next);
        let blanks = self
            .rest()
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        // `INSERT INTO t (a)` names a table, and `FROM f(a)` a function.
        match self.peek(blanks) {
            b'(' if blanks == 0 || !table => Token::Function,
            _ if table => Token::Table,
            _ => Token::Name,
        }
    }

    /// A known word: what it is here, and what it changes; `first` if it starts a statement.
    fn known(&mut self, word: &Word, first: bool) -> Token {
        if self.state.routine {
            self.block(word.text);
        }
        let state = &mut *self.state;
        // A statement in a body starts after these.
        if (state.depth > 0 || !state.tag.is_empty())
            && matches!(word.text, "begin" | "then" | "else" | "loop" | "do")
        {
            state.begun = false;
        }
        // Another keyword ends a `FROM`'s list; a type's word may be a table's name or alias.
        state.in_from = word.text == "from"
            || (state.in_from && (word.text == "as" || word.class == Class::Type));
        if state.naming == Naming::Named {
            state.naming = Naming::None;
        }
        if first && word.text == "create" {
            state.naming = Naming::Made;
            return Token::Create;
        }
        if let (Naming::Made, Some(defines)) = (state.naming, word.defines) {
            state.naming = Naming::Part;
            state.routine |=
                state.tag.is_empty() && matches!(defines, Defines::Routine | Defines::Trigger);
            return Token::Defines(defines);
        }
        // `CREATE INDEX ON t` has no name; a type's word, or `domain`, may be one.
        if state.naming == Naming::Part {
            if word.text == "on" {
                state.naming = Naming::None;
            } else if word.class == Class::Type || word.defines.is_some() {
                state.naming = Naming::Named;
                return Token::DefinitionName;
            }
        }
        if state.table_next && self.line.get(self.at) == Some(&b'.') {
            return Token::Name;
        }
        if state.table_next && word.class == Class::Type {
            state.table_next = false;
            return Token::Table;
        }
        state.table_next =
            word.table_next || matches!(word.defines, Some(Defines::Table | Defines::View));
        if word.function && self.peek(0) == b'(' {
            return Token::Function;
        }
        match word.class {
            Class::Keyword => Token::Keyword,
            Class::Type => Token::Type,
            Class::Constant => Token::Constant,
        }
    }

    /// Counts a routine's blocks at the word `word`.
    fn block(&mut self, word: &str) {
        let after_end = std::mem::take(&mut self.state.after_end);
        let state = &mut *self.state;
        match word {
            "begin" => state.depth = state.depth.saturating_add(1),
            "case" if !after_end && state.depth > 0 => state.depth = state.depth.saturating_add(1),
            "end" => {
                state.after_end = true;
                let rest = self.rest().trim_ascii_start();
                let len = rest.iter().take_while(|&&byte| in_word(byte)).count();
                // These end what does not count.
                let other = [&b"if"[..], b"loop", b"while", b"repeat", b"for"]
                    .iter()
                    .any(|name| rest[..len].eq_ignore_ascii_case(name));
                if !other {
                    self.state.depth = self.state.depth.saturating_sub(1);
                }
            }
            _ => {}
        }
    }

    /// MySQL's `DELIMITER`, which its client reads to the next blank: false if it names nothing
    /// that fits, and is a word like any other.
    fn delimiter(&mut self) -> bool {
        let rest = self.rest();
        let blanks = rest.len() - rest.trim_ascii_start().len();
        let named = rest.trim_ascii_start();
        let len = named
            .iter()
            .take_while(|byte| !byte.is_ascii_whitespace())
            .count();
        let named = &named[..len];
        let Some(delimiter) = Short::new(named).filter(|_| len > 0 && named.is_ascii()) else {
            return false;
        };
        self.at += blanks + len;
        self.state.end_statement();
        self.state.delimiter = if named == b";" {
            Short::default()
        } else {
            delimiter
        };
        true
    }

    /// Follows a `COPY … FROM stdin` at the word `word`.
    fn copying(&mut self, word: &str, first: bool) {
        let state = &mut *self.state;
        match (state.copying, word) {
            (Copying::None, "copy") if first && state.tag.is_empty() => {
                state.copying = Copying::Statement;
            }
            (Copying::Statement, "stdin") => state.copying = Copying::Stdin,
            _ => {}
        }
    }
}
