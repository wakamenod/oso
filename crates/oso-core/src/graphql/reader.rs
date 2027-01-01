//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other character stand only in
//!   strings and comments, or are a sign of their own, so a piece never ends inside a character.
//! - Each step passes at least a byte. Only a line's first word looks ahead, for the name of a definition.

use std::ops::Range;

use super::{Arguments, Body, Next, State, Token};

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    /// The piece before, in this line.
    before: Option<Token>,
    piece: F,
}

fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn starts_name(byte: u8) -> bool {
    in_name(byte) && !byte.is_ascii_digit()
}

/// How many bytes at the start of `text` are such as `is` holds for.
fn run(text: &[u8], is: impl Fn(u8) -> bool) -> usize {
    (text.iter())
        .position(|&byte| !is(byte))
        .unwrap_or(text.len())
}

/// The word that `text` starts with, and what comes after it and its blanks.
fn word(text: &[u8]) -> (&[u8], &[u8]) {
    let (word, rest) = text.split_at(run(text, in_name));
    (word, &rest[run(rest, |byte| byte.is_ascii_whitespace())..])
}

/// What the braces of the definition that `word` starts hold, if it starts one.
fn body_of(word: &[u8]) -> Option<Body> {
    Some(match word {
        b"query" | b"mutation" | b"subscription" | b"fragment" => Body::Selection,
        b"type" | b"interface" | b"input" | b"schema" | b"union" | b"scalar" | b"directive"
        | b"extend" => Body::Fields,
        b"enum" => Body::Values,
        _ => return None,
    })
}

/// What comes after the word `word` of a definition.
fn defined_by(word: &[u8]) -> Next {
    match word {
        b"directive" => Next::DefinedDirective,
        _ => Next::Defined,
    }
}

/// As [`super::starts_definition`].
pub(super) fn starts_definition(text: &[u8]) -> bool {
    let (first, after) = word(text);
    let named = || after.first().is_some_and(|&byte| starts_name(byte));
    match first {
        b"schema" => matches!(after.first(), Some(b'{' | b'@')),
        b"directive" => after.first() == Some(&b'@'),
        b"query" | b"mutation" | b"subscription" => {
            named() || matches!(after.first(), Some(b'{' | b'('))
        }
        b"extend" => body_of(word(after).0).is_some(),
        _ => body_of(first).is_some() && named(),
    }
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        let line = line.as_bytes();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        Self {
            state,
            line: line.strip_suffix(b"\r").unwrap_or(line),
            at: 0,
            before: None,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if !self.state.text && self.state.in_definition && starts_definition(self.line) {
            *self.state = State::default();
        }
        while self.at < self.line.len() {
            if self.state.text {
                self.text(0);
            } else {
                self.code();
            }
        }
    }

    fn rest(&self) -> &'a [u8] {
        &self.line[self.at..]
    }

    /// Gives the next `len` bytes as `token`, if there are any.
    fn give(&mut self, len: usize, token: Token) {
        let start = self.at;
        self.at = (start + len).min(self.line.len());
        if self.at > start {
            self.before = Some(token);
            (self.piece)(start..self.at, token);
        }
    }

    /// The `"""` text at hand, whose first `opened` bytes are its sign. A `\"""` in it ends nothing.
    fn text(&mut self, opened: usize) {
        let rest = self.rest();
        let mut at = opened;
        self.state.text = true;
        while at < rest.len() {
            if rest[at..].starts_with(b"\\\"\"\"") {
                at += 4;
            } else if rest[at..].starts_with(b"\"\"\"") {
                at += 3;
                self.state.text = false;
                break;
            } else {
                at += 1;
            }
        }
        self.give(at, Token::String);
    }

    /// The `"…"` at hand, which ends with the line at the latest.
    fn string(&mut self) {
        let rest = self.rest();
        let mut at = 1;
        while at < rest.len() {
            match rest[at] {
                b'\\' => at += 2,
                b'"' => {
                    at += 1;
                    break;
                }
                _ => at += 1,
            }
        }
        // A `\` that ends the line escapes nothing: `give` stops there.
        self.give(at, Token::String);
    }

    fn code(&mut self) {
        let rest = self.rest();
        let first = rest[0];
        match first {
            // A `,` means as much as a blank, but is drawn.
            _ if first.is_ascii_whitespace() => {
                self.at += run(rest, |byte| byte.is_ascii_whitespace());
            }
            b'#' => self.give(rest.len(), Token::Comment),
            b'"' => {
                if rest.starts_with(b"\"\"\"") {
                    self.text(3);
                } else {
                    self.string();
                }
                self.value_ends();
            }
            b'{' | b'[' | b'(' => self.opens(first),
            b'}' | b']' | b')' => self.closes(first),
            b'$' | b'@' => self.marked(first),
            b'.' => {
                let dots = run(rest, |byte| byte == b'.');
                self.give(dots, Token::Sign);
            }
            b':' => {
                let given = self.state.nested > 0 || self.state.arguments == Some(Arguments::Given);
                let typed = self.state.arguments == Some(Arguments::Typed)
                    || self.state.body != Body::Selection;
                self.state.next = match () {
                    () if given => Next::Value,
                    () if typed => Next::Type,
                    // An alias: a field comes.
                    () => Next::Name,
                };
                self.give(1, Token::Sign);
            }
            b'=' => {
                // A union's types, or a default.
                let outside = self.state.depth == 0;
                self.state.next = if outside { Next::Type } else { Next::Value };
                self.give(1, Token::Sign);
            }
            _ if first.is_ascii_digit() || first == b'-' => {
                let digits = |byte: u8| in_name(byte) || matches!(byte, b'.' | b'+' | b'-');
                self.give(run(rest, digits), Token::Number);
                self.value_ends();
            }
            _ if starts_name(first) => self.name(),
            // The whole of a character that has no place here.
            _ => self.give(1 + run(&rest[1..], |byte| byte & 0xC0 == 0x80), Token::Sign),
        }
    }

    /// What comes after a value: in a list another one, and else a name.
    fn value_ends(&mut self) {
        if self.state.next == Next::Value && !self.state.is_in_list() {
            self.state.next = Next::Name;
        }
    }

    fn opens(&mut self, sign: u8) {
        let state = &mut *self.state;
        let depth = state.depth;
        state.depth = depth.saturating_add(1);
        match sign {
            b'(' => {
                let given = match self.before {
                    Some(Token::Directive) => true,
                    Some(Token::Defined) => false,
                    _ => depth > 0 && state.body == Body::Selection,
                };
                state.arguments = Some(if given {
                    Arguments::Given
                } else {
                    Arguments::Typed
                });
                state.next = Next::Name;
            }
            // A type's `[` changes nothing.
            _ if state.next == Next::Value || state.nested > 0 => {
                let list = sign == b'[';
                state.nested = state.nested.saturating_add(1);
                state.lists = state.lists << 1 | u64::from(list);
                state.next = if list { Next::Value } else { Next::Name };
            }
            b'{' => {
                state.in_definition = true;
                state.next = Next::Name;
            }
            _ => {}
        }
        self.give(1, Token::Open(depth));
    }

    fn closes(&mut self, sign: u8) {
        let state = &mut *self.state;
        state.depth = state.depth.saturating_sub(1);
        let depth = state.depth;
        if sign == b')' {
            (state.arguments, state.nested, state.lists) = (None, 0, 0);
            state.next = Next::Name;
        } else if state.nested > 0 {
            state.nested -= 1;
            state.lists >>= 1;
            state.next = if state.is_in_list() {
                Next::Value
            } else {
                Next::Name
            };
        } else if sign == b'}' {
            state.next = Next::Name;
        }
        if depth == 0 && sign == b'}' {
            *state = State::default();
        }
        self.give(1, Token::Close(depth));
    }

    /// The `$name` or `@name` at hand, or the sign alone.
    fn marked(&mut self, sign: u8) {
        let len = 1 + run(&self.rest()[1..], in_name);
        let defines = self.state.next == Next::DefinedDirective;
        let token = match sign {
            _ if len == 1 => Token::Sign,
            b'$' => Token::Variable,
            _ if defines => Token::Defined,
            _ => Token::Directive,
        };
        self.give(len, token);
        if defines {
            self.state.next = Next::Name;
        }
        if sign == b'$' {
            self.value_ends();
        }
    }

    fn name(&mut self) {
        let rest = self.rest();
        let len = run(rest, in_name);
        let name = &rest[..len];
        let token = if self.state.depth == 0 {
            self.outer(name)
        } else {
            self.inner(name)
        };
        self.give(len, token);
    }

    /// The name at hand, outside all brackets.
    fn outer(&mut self, name: &[u8]) -> Token {
        let state = &mut *self.state;
        match state.next {
            // `extend type`, whose word says what the braces hold.
            Next::Defined | Next::DefinedDirective => match body_of(name) {
                Some(body)
                    if self.before == Some(Token::Definition)
                        && self.line[..self.at].trim_ascii() == b"extend" =>
                {
                    state.body = body;
                    state.next = defined_by(name);
                    Token::Definition
                }
                _ => {
                    state.next = Next::Name;
                    Token::Defined
                }
            },
            // `union U = A | B`, then the next definition; `implements A & B` goes on to the `{`.
            _ if body_of(name).is_some() => {
                *state = State {
                    body: body_of(name).unwrap_or_default(),
                    next: defined_by(name),
                    in_definition: true,
                    ..State::default()
                };
                Token::Definition
            }
            _ if name == b"on" => {
                // A fragment's type, or the places of a directive.
                let places = state.body != Body::Selection;
                state.next = if places { Next::Place } else { Next::Type };
                Token::Keyword
            }
            _ if name == b"implements" => {
                state.next = Next::Type;
                Token::Keyword
            }
            _ if name == b"repeatable" => Token::Keyword,
            Next::Place => Token::Constant,
            _ => Token::Type,
        }
    }

    /// The name at hand, in brackets.
    fn inner(&mut self, name: &[u8]) -> Token {
        let state = &mut *self.state;
        match state.next {
            Next::Type => {
                state.next = Next::Name;
                Token::Type
            }
            Next::Value => {
                self.value_ends();
                Token::Constant
            }
            _ if state.nested > 0 || state.arguments.is_some() => Token::Argument,
            _ if state.body == Body::Values => Token::Constant,
            _ if state.body == Body::Selection
                && self.before == Some(Token::Sign)
                && self.line[..self.at].trim_ascii_end().ends_with(b"...") =>
            {
                if name == b"on" {
                    state.next = Next::Type;
                    Token::Keyword
                } else {
                    Token::Fragment
                }
            }
            _ => Token::Field,
        }
    }
}
