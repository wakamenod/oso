//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other character belong to
//!   a name or a text, so a piece never ends inside a character.
//! - Each step passes at least a byte. Only a line's first name looks ahead, for the `{` of a block.

use std::hash::{DefaultHasher, Hasher as _};
use std::ops::Range;

use super::{Hole, Inside, MAX_HOLES, MAX_WORD, State, Token, Word};

const KEYWORDS: &[&[u8]] = &[b"else", b"endfor", b"endif", b"for", b"if", b"in"];

/// What stands before the place at hand, on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// Nothing: an attribute or a block starts here.
    Start,
    /// A block's word, and its labels.
    Head,
    Dot,
    Other,
}

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    before: Before,
    /// The heredoc that starts on the next line.
    next: Option<Word>,
    piece: F,
}

fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-') || byte >= 0x80
}

fn starts_name(byte: u8) -> bool {
    in_name(byte) && !byte.is_ascii_digit() && byte != b'-'
}

/// Where the bytes that `is` holds for end, at the start of `text`.
fn run(text: &[u8], is: impl Fn(u8) -> bool) -> usize {
    (text.iter())
        .position(|&byte| !is(byte))
        .unwrap_or(text.len())
}

fn blanks(text: &[u8]) -> usize {
    run(text, |byte| byte.is_ascii_whitespace())
}

/// Whether a block's labels and its `{` follow a name.
fn heads(mut text: &[u8]) -> bool {
    loop {
        text = &text[blanks(text)..];
        match text.first() {
            Some(b'{') => return true,
            Some(b'"') => {
                let end = run(&text[1..], |byte| byte != b'"');
                text = text.get(end + 2..).unwrap_or_default();
            }
            Some(&byte) if starts_name(byte) => text = &text[run(text, in_name)..],
            _ => return false,
        }
    }
}

/// Whether a name with `after` behind it is given a value: by a `=`, which no `==` or `=>` is, or by a `:`.
fn is_assigned(after: &[u8]) -> bool {
    let follows = &after[blanks(after)..];
    match (follows.first(), follows.get(1)) {
        (Some(b'='), next) => !matches!(next, Some(b'=' | b'>')),
        (Some(b':'), next) => next != Some(&b':'),
        _ => false,
    }
}

/// As [`super::starts_block`].
pub(super) fn starts_block(text: &[u8]) -> bool {
    text.first().is_some_and(|&byte| starts_name(byte)) && heads(&text[run(text, in_name)..])
}

impl Word {
    fn of(text: &[u8]) -> Self {
        let (kept, rest) = text.split_at(text.len().min(MAX_WORD));
        let mut bytes = [0; MAX_WORD];
        bytes[..kept.len()].copy_from_slice(kept);
        let mut hasher = DefaultHasher::new();
        hasher.write(rest);
        Self {
            bytes,
            rest: hasher.finish(),
            len: text.len(),
        }
    }

    fn is(&self, text: &[u8]) -> bool {
        text.len() == self.len && Self::of(text) == *self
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
            before: Before::Start,
            next: None,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if let Inside::Heredoc(word) = self.state.inside
            && word.is(self.line.trim_ascii())
        {
            self.at = blanks(self.line);
            self.state.inside = Inside::Code;
            self.give(word.len, Token::Heredoc);
            return;
        }
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Code => self.code(),
                Inside::Comment => self.comment(0),
                Inside::Quoted => self.string(None, 0),
                Inside::Heredoc(word) => self.string(Some(word), 0),
            }
        }
        self.end();
    }

    /// Ends with the line what cannot go on past it: a quoted string, and the code in one.
    fn end(&mut self) {
        let ended = (self.state.holes.iter())
            .position(|hole| hole.is_some_and(|hole| hole.heredoc.is_none()));
        if let Some(ended) = ended {
            self.state.holes[ended..].fill(None);
            self.state.inside = Inside::Code;
        }
        if self.state.inside == Inside::Quoted {
            self.state.inside = Inside::Code;
        }
        if let Some(word) = self
            .next
            .take()
            .filter(|_| self.state.inside == Inside::Code)
        {
            self.state.inside = Inside::Heredoc(word);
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
        self.give(
            end.map_or(rest.len(), |end| opened + end + 2),
            Token::Comment,
        );
    }

    /// The string at hand, whose first `at` bytes are its quote, up to its end, a `${` or `%{`, or the line's end.
    fn string(&mut self, heredoc: Option<Word>, mut at: usize) {
        let rest = self.rest();
        while let Some(&byte) = rest.get(at) {
            let quoted = heredoc.is_none();
            if quoted && byte == b'"' {
                self.state.inside = Inside::Code;
                self.before = if self.before == Before::Head {
                    Before::Head
                } else {
                    Before::Other
                };
                let token = if self.before == Before::Head {
                    Token::Label
                } else {
                    Token::String
                };
                return self.give(at + 1, token);
            }
            let sign = matches!(byte, b'$' | b'%');
            if sign && rest.get(at + 1) == Some(&byte) && rest.get(at + 2) == Some(&b'{') {
                // `$${` is text.
                at += 3;
            } else if sign && rest.get(at + 1) == Some(&b'{') && self.opens_hole(heredoc) {
                self.give(at, Token::String);
                let trims = self.rest().get(2) == Some(&b'~');
                self.give(2 + usize::from(trims), Token::Interpolation);
                self.before = Before::Other;
                return;
            } else {
                at += if quoted && byte == b'\\' { 2 } else { 1 };
            }
        }
        self.give(rest.len(), Token::String);
        self.state.inside = heredoc.map_or(Inside::Quoted, Inside::Heredoc);
    }

    /// Goes into a `${` or `%{`, if it is not too deep.
    fn opens_hole(&mut self, heredoc: Option<Word>) -> bool {
        let Some(free) = self.state.holes.iter_mut().find(|hole| hole.is_none()) else {
            return false;
        };
        *free = Some(Hole {
            heredoc,
            brackets: 0,
        });
        self.state.inside = Inside::Code;
        true
    }

    /// The innermost `${…}` the code is in.
    fn hole(&mut self) -> Option<&mut Option<Hole>> {
        (0..MAX_HOLES)
            .rev()
            .find(|&at| self.state.holes[at].is_some())
            .map(|at| &mut self.state.holes[at])
    }

    fn opens(&mut self) {
        let inside = match self.hole() {
            Some(Some(hole)) => {
                hole.brackets = hole.brackets.saturating_add(1);
                None
            }
            _ => Some(self.state.depth),
        };
        match inside {
            Some(depth) => {
                self.state.depth = depth.saturating_add(1);
                self.give(1, Token::Open(depth));
            }
            None => self.give(1, Token::Sign),
        }
    }

    fn closes(&mut self, sign: u8) {
        if let Some(hole) = self.hole() {
            match hole {
                Some(Hole {
                    brackets: 0,
                    heredoc,
                }) if sign == b'}' => {
                    let inside = heredoc.map_or(Inside::Quoted, Inside::Heredoc);
                    *hole = None;
                    self.state.inside = inside;
                    return self.give(1, Token::Interpolation);
                }
                Some(open) => open.brackets = open.brackets.saturating_sub(1),
                None => {}
            }
            return self.give(1, Token::Sign);
        }
        self.state.depth = self.state.depth.saturating_sub(1);
        self.give(1, Token::Close(self.state.depth));
    }

    fn code(&mut self) {
        self.at += blanks(self.rest());
        let rest = self.rest();
        let Some(&first) = rest.first() else {
            return;
        };
        let second = rest.get(1).copied();
        let before = self.before;
        if first == b'#' || first == b'/' && second == Some(b'/') {
            return self.give(rest.len(), Token::Comment);
        }
        if first == b'/' && second == Some(b'*') {
            return self.comment(2);
        }
        match first {
            b'"' => {
                self.state.inside = Inside::Quoted;
                return self.string(None, 1);
            }
            b'{' | b'[' | b'(' => {
                // What follows a `{` on its line starts an attribute, and what follows a `(` or `[` none.
                self.opens();
                self.before = if first == b'{' {
                    Before::Start
                } else {
                    Before::Other
                };
                return;
            }
            b'}' | b']' | b')' => {
                self.closes(first);
                self.before = Before::Other;
                return;
            }
            b'~' if second == Some(b'}') && self.state.is_in_hole() => {
                // `~}` ends one too.
                self.give(1, Token::Interpolation);
                return;
            }
            b'<' if second == Some(b'<') && !self.state.is_in_hole() && self.next.is_none() => {
                self.before = Before::Other;
                return self.heredoc();
            }
            b',' => {
                self.give(1, Token::Sign);
                // `{ a = 1, b = 2 }`.
                self.before = Before::Start;
                return;
            }
            b'.' => {
                self.give(1, Token::Sign);
                self.before = Before::Dot;
                return;
            }
            _ => {}
        }
        self.before = Before::Other;
        if first.is_ascii_digit() {
            let len = run(rest, |byte| byte.is_ascii_alphanumeric() || byte == b'.');
            self.give(len, Token::Number);
        } else if starts_name(first) {
            self.name(before);
        } else {
            self.give(1, Token::Sign);
        }
    }

    /// The `<<` at hand, which starts a heredoc if a word follows.
    fn heredoc(&mut self) {
        let rest = self.rest();
        let sign = if rest.get(2) == Some(&b'-') { 3 } else { 2 };
        let len = run(&rest[sign..], in_name);
        self.next = (len > 0).then(|| Word::of(&rest[sign..sign + len]));
        match self.next {
            Some(_) => self.give(sign + len, Token::Heredoc),
            None => self.give(1, Token::Sign),
        }
    }

    /// The name at hand, with what stood before it.
    fn name(&mut self, before: Before) {
        let rest = self.rest();
        let len = run(rest, in_name);
        let (name, after) = rest.split_at(len);
        let starts_line = self.at == blanks(self.line) && !self.state.is_in_hole();
        let token = match before {
            Before::Dot => Token::Attribute,
            Before::Head => {
                self.before = Before::Head;
                Token::Label
            }
            Before::Start if is_assigned(after) => Token::Key,
            Before::Start if starts_line && heads(after) => {
                self.before = Before::Head;
                Token::Block
            }
            _ if after.first() == Some(&b'(') => Token::Call,
            _ if matches!(name, b"true" | b"false" | b"null") => Token::Constant,
            _ if KEYWORDS.contains(&name) => Token::Keyword,
            _ => Token::Name,
        };
        self.give(len, token);
    }
}
