//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other
//!   character belong to a name or a text, so a piece never ends inside a character.
//! - Each step passes at least a byte. Only the start of a statement looks ahead, to its end or the
//!   line's, and what it looked at is then that statement's, so a line is looked at twice at most.

use std::ops::Range;

use super::{Hole, Inside, MAX_HOLES, Place, State, Token};

/// The words that are keywords in an at-rule's head.
const WORDS: &[&[u8]] = &[
    b"and", b"as", b"each", b"else", b"from", b"hide", b"if", b"in", b"not", b"only", b"or",
    b"show", b"through", b"to", b"using", b"with", b"without",
];

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    piece: F,
}

fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'\\') || byte >= 0x80
}

fn name_length(text: &[u8]) -> usize {
    let mut at = 0;
    while let Some(&byte) = text.get(at).filter(|&&byte| in_name(byte)) {
        // An escape takes what follows it, as `\:` in `.sm\:flex`.
        at += if byte == b'\\' { 2 } else { 1 };
    }
    at.min(text.len())
}

fn blanks(text: &[u8]) -> usize {
    (text.iter())
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(text.len())
}

/// What the statement that starts `text` is, as far as its line says.
fn statement(text: &[u8]) -> Place {
    let (mut at, mut inner) = (0, 0_u32);
    let (mut colon, mut spaced, mut last) = (false, false, b' ');
    let mut selects = false;
    while let Some(&byte) = text.get(at) {
        match byte {
            b'"' | b'\'' => at += string_length(&text[at..], byte) - 1,
            b'/' if matches!(text.get(at + 1), Some(b'/' | b'*')) => break,
            b'#' if text.get(at + 1) == Some(&b'{') => {
                inner += 1;
                at += 1;
            }
            b'(' | b'[' => inner += 1,
            b')' | b']' => inner = inner.saturating_sub(1),
            b'}' if inner > 0 => inner -= 1,
            _ if inner > 0 => {}
            // `font: {` nests properties.
            b'{' if last != b':' => return Place::Selector,
            b'{' | b';' | b'}' if colon => return Place::Property,
            b'{' | b';' | b'}' => return Place::Value,
            b':' if !colon => {
                colon = true;
                spaced = text.get(at + 1).is_none_or(u8::is_ascii_whitespace);
            }
            b'&' | b'>' | b'+' | b'~' | b'.' if !colon => selects = true,
            // `a:hover .b`, where `margin:0 .5em` has a number.
            b'.' | b'>' | b'~' => {
                let next = text.get(at + 1);
                selects |= text[at - 1].is_ascii_whitespace()
                    && next.is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b' ');
            }
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            last = byte;
        }
        at += 1;
    }
    if colon && (spaced || !selects && last != b',') {
        Place::Property
    } else {
        Place::Selector
    }
}

/// How long the string that starts `text` is: to its `quote`, or the line's end.
fn string_length(text: &[u8], quote: u8) -> usize {
    let mut at = 1;
    while let Some(&byte) = text.get(at) {
        if byte == quote {
            return at + 1;
        }
        at += if byte == b'\\' { 2 } else { 1 };
    }
    text.len()
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        let line = line.as_bytes();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        Self {
            state,
            line: line.strip_suffix(b"\r").unwrap_or(line),
            at: 0,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Code => self.code(),
                Inside::Comment => self.comment(0),
                Inside::String(quote) => self.string(quote, 0),
            }
        }
        self.end();
    }

    /// Ends with the line what cannot go on past it: a string but after a `\`, and the code in one.
    fn end(&mut self) {
        if self.line.last() == Some(&b'\\') {
            return;
        }
        let ended = (self.state.holes.iter())
            .position(|hole| hole.is_some_and(|hole| hole.quote.is_some()));
        if let Some(ended) = ended {
            if let Some(hole) = self.state.holes[ended] {
                self.state.place = hole.place;
                self.state.brackets = hole.brackets;
            }
            self.state.holes[ended..].fill(None);
            self.state.inside = Inside::Code;
        }
        if matches!(self.state.inside, Inside::String(_)) {
            self.state.inside = Inside::Code;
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
            (self.piece)(start..self.at, token);
        }
    }

    /// The comment at hand, whose first `opened` bytes are its sign.
    fn comment(&mut self, opened: usize) {
        let rest = self.rest();
        let end = rest[opened..].windows(2).position(|part| part == b"*/");
        self.state.inside = if end.is_some() {
            Inside::Code
        } else {
            Inside::Comment
        };
        let len = end.map_or(rest.len(), |end| opened + end + 2);
        self.give(len, Token::Comment);
    }

    /// The string at hand, whose first `at` bytes are its quote, up to its end, a `#{`, or the line's.
    fn string(&mut self, quote: u8, mut at: usize) {
        let rest = self.rest();
        while let Some(&byte) = rest.get(at) {
            if byte == quote {
                self.state.inside = Inside::Code;
                return self.give(at + 1, Token::String);
            }
            if rest[at..].starts_with(b"#{") && self.opens_hole(Some(quote)) {
                self.give(at, Token::String);
                return self.give(2, Token::Interpolation);
            }
            at += if byte == b'\\' { 2 } else { 1 };
        }
        self.state.inside = Inside::String(quote);
        self.give(rest.len(), Token::String);
    }

    /// Goes into a `#{`, if it is not too deep.
    fn opens_hole(&mut self, quote: Option<u8>) -> bool {
        let state = &mut *self.state;
        let Some(free) = state.holes.iter_mut().find(|hole| hole.is_none()) else {
            return false;
        };
        *free = Some(Hole {
            quote,
            place: state.place,
            brackets: state.brackets,
        });
        state.place = Place::Value;
        state.brackets = 0;
        state.inside = Inside::Code;
        true
    }

    /// The `}` at hand, if it ends a `#{`.
    fn ends_hole(&mut self) -> bool {
        let last = (0..MAX_HOLES)
            .rev()
            .find(|&at| self.state.holes[at].is_some());
        let Some(hole) = last.and_then(|at| self.state.holes[at].take()) else {
            return false;
        };
        self.state.place = hole.place;
        self.state.brackets = hole.brackets;
        if let Some(quote) = hole.quote {
            self.state.inside = Inside::String(quote);
        }
        true
    }

    fn code(&mut self) {
        self.at += blanks(self.rest());
        let rest = self.rest();
        let Some(&first) = rest.first() else {
            return;
        };
        let second = rest.get(1).copied();
        match (first, second) {
            (b'/', Some(b'/')) => return self.give(rest.len(), Token::Comment),
            (b'/', Some(b'*')) => return self.comment(2),
            (b'}', _) => {
                if self.ends_hole() {
                    return self.give(1, Token::Interpolation);
                }
                self.state.depth = self.state.depth.saturating_sub(1);
                self.state.starts();
                return self.give(1, Token::Close(self.state.depth));
            }
            (b'{', _) if !self.state.is_in_hole() => {
                let depth = self.state.depth;
                self.state.depth = depth.saturating_add(1);
                self.state.starts();
                return self.give(1, Token::Open(depth));
            }
            (b';', _) if !self.state.is_in_hole() => {
                self.state.starts();
                return self.give(1, Token::Semicolon);
            }
            _ => {}
        }
        // `navbar` in `.#{$prefix}navbar`, and `-item` in `&-item`.
        let glued = self.at > 0
            && matches!(self.line[self.at - 1], b'}' | b'&')
            && self.state.place != Place::Start;
        if self.state.place == Place::Start {
            self.state.place = match first {
                b'@' | b'$' => Place::Head,
                _ => statement(rest),
            };
        }
        match first {
            b'"' | b'\'' => {
                self.state.inside = Inside::String(first);
                self.string(first, 1);
            }
            b'#' if second == Some(b'{') && self.opens_hole(None) => {
                self.give(2, Token::Interpolation);
            }
            b'(' | b'[' => {
                self.state.brackets = self.state.brackets.saturating_add(1);
                self.give(1, Token::Sign);
            }
            b')' | b']' => {
                self.state.brackets = self.state.brackets.saturating_sub(1);
                self.give(1, Token::Sign);
            }
            b'@' => self.at_rule(),
            b'$' => self.give(1 + name_length(&rest[1..]), Token::Variable),
            b':' if self.state.brackets == 0
                && matches!(self.state.place, Place::Property | Place::Head) =>
            {
                self.state.place = Place::Value;
                self.give(1, Token::Sign);
            }
            _ => match self.state.place {
                Place::Selector => self.selector(first, glued),
                Place::Property => self.property(first),
                _ => self.value(first, second),
            },
        }
    }

    /// An `@word`, and what its head holds.
    fn at_rule(&mut self) {
        let len = 1 + name_length(&self.rest()[1..]);
        self.state.place = match &self.rest()[1..len] {
            b"mixin" | b"function" | b"include" => Place::Names,
            b"extend" | b"at-root" | b"nest" => Place::Selector,
            b"keyframes" => Place::Names,
            _ => Place::Words,
        };
        self.give(len, Token::Keyword);
    }

    /// A piece of a selector; `glued` is one right after a `#{…}` or a `&`.
    fn selector(&mut self, first: u8, glued: bool) {
        let rest = self.rest();
        let named = |from: usize| from + name_length(&rest[from..]);
        match first {
            b'.' | b'#' | b'%' => self.give(named(1), Token::Class),
            b':' => {
                let signs = if rest.get(1) == Some(&b':') { 2 } else { 1 };
                self.give(named(signs), Token::Class);
            }
            b'0'..=b'9' => self.number(),
            _ if in_name(first) && (glued || self.state.brackets > 0) => {
                self.give(named(0), Token::Class)
            }
            _ if in_name(first) => self.give(named(0), Token::Tag),
            _ => self.give(1, Token::Sign),
        }
    }

    fn property(&mut self, first: u8) {
        let len = if in_name(first) {
            name_length(self.rest())
        } else {
            0
        };
        match len {
            0 => self.give(1, Token::Sign),
            len => self.give(len, Token::Property),
        }
    }

    fn number(&mut self) {
        let digits = |byte: &u8| !(byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'%'));
        let len = self.rest().iter().position(digits);
        self.give(len.unwrap_or(self.rest().len()), Token::Number);
    }

    fn value(&mut self, first: u8, second: Option<u8>) {
        let rest = self.rest();
        let digit = |byte: Option<u8>| byte.is_some_and(|byte| byte.is_ascii_digit());
        if first.is_ascii_digit() || first == b'.' && digit(second) {
            return self.number();
        }
        if first == b'#' {
            return self.give(1 + name_length(&rest[1..]), Token::Number);
        }
        if first == b'!' && second != Some(b'=') {
            return self.give(1 + name_length(&rest[1..]), Token::Keyword);
        }
        // `-$x` and `-1px` are signs before a value.
        if !in_name(first)
            || first == b'-' && !second.is_some_and(|byte| in_name(byte) && !byte.is_ascii_digit())
        {
            return self.give(1, Token::Sign);
        }
        let len = name_length(rest);
        let (name, after) = rest.split_at(len);
        let follows = after[blanks(after)..].first();
        let token = if after.first() == Some(&b'(') {
            if name == b"url" && !matches!(after.get(1), Some(b'"' | b'\'' | b'$' | b'#')) {
                self.give(len, Token::Call);
                self.give(1, Token::Sign);
                let address = self.rest().iter().position(|byte| *byte == b')');
                return self.give(address.unwrap_or(self.rest().len()), Token::String);
            }
            Token::Call
        } else if self.state.place == Place::Names && self.state.brackets == 0 {
            // `@include a.b`: the last of the names.
            if after.first() == Some(&b'.') {
                Token::Name
            } else {
                Token::Call
            }
        } else if name.starts_with(b"--") || self.state.brackets > 0 && follows == Some(&b':') {
            Token::Property
        } else if matches!(name, b"true" | b"false" | b"null") {
            Token::Constant
        } else if self.state.place == Place::Words && WORDS.contains(&name) {
            Token::Keyword
        } else {
            Token::Name
        };
        self.give(len, token);
        if self.state.place == Place::Names && token == Token::Call && self.state.brackets == 0 {
            self.state.place = Place::Words;
        }
    }
}
