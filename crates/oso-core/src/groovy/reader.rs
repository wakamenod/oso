//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other
//!   character belong to a name or a text, so a piece never ends inside a character.
//! - Each step passes at least a byte. What looks ahead does so once for what it then passes, but for
//!   a `/` with none after it on the line, which is found once.

use std::ops::Range;

use super::{Inside, MAX_HOLES, Quote, State, Token};

const KEYWORDS: &[&[u8]] = &[
    b"abstract",
    b"as",
    b"assert",
    b"boolean",
    b"break",
    b"byte",
    b"case",
    b"catch",
    b"char",
    b"class",
    b"continue",
    b"def",
    b"default",
    b"do",
    b"double",
    b"else",
    b"enum",
    b"extends",
    b"final",
    b"finally",
    b"float",
    b"for",
    b"if",
    b"implements",
    b"import",
    b"in",
    b"instanceof",
    b"int",
    b"interface",
    b"long",
    b"native",
    b"new",
    b"package",
    b"private",
    b"protected",
    b"public",
    b"return",
    b"short",
    b"static",
    b"strictfp",
    b"super",
    b"switch",
    b"synchronized",
    b"this",
    b"throw",
    b"throws",
    b"transient",
    b"try",
    b"void",
    b"volatile",
    b"while",
];

/// The words that are keywords only before a name.
const BEFORE_NAMES: &[&[u8]] = &[b"permits", b"record", b"sealed", b"trait", b"var", b"yield"];

/// The keywords between two values: what stands before one is no command.
const BETWEEN: &[&[u8]] = &[
    b"as",
    b"in",
    b"instanceof",
    b"extends",
    b"implements",
    b"throws",
];

/// What stands before the place at hand, on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// Nothing of a statement: one starts here.
    Start,
    /// A sign or a word a value comes after.
    Sign,
    /// A `.`.
    Dot,
    Value,
}

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    before: Before,
    /// Whether no `/` closes a string in the rest of the line.
    no_slash: bool,
    piece: F,
}

fn starts_name(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

fn in_name(byte: u8) -> bool {
    starts_name(byte) || byte.is_ascii_digit()
}

fn name_length(text: &[u8]) -> usize {
    if text.first().is_some_and(|&byte| starts_name(byte)) {
        (text.iter())
            .position(|&byte| !in_name(byte))
            .unwrap_or(text.len())
    } else {
        0
    }
}

fn blanks(text: &[u8]) -> usize {
    (text.iter())
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(text.len())
}

impl Quote {
    fn opens(text: &[u8]) -> Option<(Self, usize)> {
        [
            (&b"'''"[..], Self::TripleSingle),
            (b"\"\"\"", Self::TripleDouble),
            (b"'", Self::Single),
            (b"\"", Self::Double),
            (b"$/", Self::DollarSlash),
        ]
        .into_iter()
        .find(|(sign, _)| text.starts_with(sign))
        .map(|(sign, quote)| (quote, sign.len()))
    }

    fn close(self) -> &'static [u8] {
        match self {
            Self::Single => b"'",
            Self::Double => b"\"",
            Self::TripleSingle => b"'''",
            Self::TripleDouble => b"\"\"\"",
            Self::Slash => b"/",
            Self::DollarSlash => b"/$",
        }
    }

    /// Whether a `$` in it is code.
    fn has_code(self) -> bool {
        !matches!(self, Self::Single | Self::TripleSingle)
    }

    fn goes_on(self) -> bool {
        matches!(
            self,
            Self::TripleSingle | Self::TripleDouble | Self::DollarSlash
        )
    }

    /// How many bytes an escape at the start of `text` takes, or none.
    fn escape(self, text: &[u8]) -> usize {
        let escapes = match self {
            Self::DollarSlash => text.starts_with(b"$$") || text.starts_with(b"$/"),
            Self::Slash => text.starts_with(b"\\/"),
            _ => text[0] == b'\\',
        };
        if escapes { 2.min(text.len()) } else { 0 }
    }
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        Self {
            state,
            line: line.as_bytes(),
            at: 0,
            before: Before::Start,
            no_slash: false,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if self.line.starts_with(b"#!") && self.state.inside == Inside::Code {
            self.give(self.line.trim_ascii_end().len(), Token::Comment);
            return;
        }
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Code => self.code(),
                Inside::Comment => self.comment(0),
                Inside::String(quote) => self.string(quote, 0),
            }
        }
        self.end();
    }

    /// Ends with the line what cannot go on past it: a string on one line, and the code in one.
    fn end(&mut self) {
        let ended = (self.state.holes.iter())
            .position(|hole| hole.is_some_and(|(quote, _)| !quote.goes_on()));
        if let Some(ended) = ended {
            self.state.holes[ended..].fill(None);
            self.state.inside = Inside::Code;
        }
        if matches!(self.state.inside, Inside::String(quote) if !quote.goes_on()) {
            self.state.inside = Inside::Code;
        }
    }

    fn rest(&self) -> &'a [u8] {
        &self.line[self.at..]
    }

    /// Gives the next `len` bytes as `token`, if there are any.
    fn give(&mut self, len: usize, token: Token) {
        let start = self.at;
        self.at += len;
        if len > 0 {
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
        let len = end.map_or(rest.trim_ascii_end().len(), |end| opened + end + 2);
        self.give(len, Token::Comment);
        if end.is_none() {
            self.at = self.line.len();
        }
    }

    /// The string at hand, whose first `at` bytes are its quote, up to its end, a `$` that is code,
    /// or the line's end.
    fn string(&mut self, quote: Quote, mut at: usize) {
        let rest = self.rest();
        while at < rest.len() {
            let text = &rest[at..];
            // `/$` ends one before its `$` can be an escape's.
            if text.starts_with(quote.close()) {
                self.give(at + quote.close().len(), Token::String);
                self.state.inside = Inside::Code;
                self.before = Before::Value;
                return;
            }
            let escape = quote.escape(text);
            if escape > 0 {
                at += escape;
                continue;
            }
            if quote.has_code() && text[0] == b'$' {
                if text.get(1) == Some(&b'{') && self.opens_hole(quote) {
                    self.give(at, Token::String);
                    self.give(2, Token::Interpolation);
                    self.state.inside = Inside::Code;
                    self.before = Before::Start;
                    return;
                }
                // `$a.b`: names alone, without a `$` in them.
                if text
                    .get(1)
                    .is_some_and(|&byte| byte != b'$' && starts_name(byte))
                {
                    self.give(at, Token::String);
                    self.give(1, Token::Interpolation);
                    self.short_code();
                    self.state.inside = Inside::String(quote);
                    return;
                }
            }
            at += 1;
        }
        self.give(rest.trim_ascii_end().len(), Token::String);
        self.at = self.line.len();
        self.state.inside = Inside::String(quote);
    }

    /// The names after a `$` in a string: `a.b`.
    fn short_code(&mut self) {
        let mut token = Token::Name;
        loop {
            let name = (self.rest().iter())
                .position(|&byte| byte == b'$' || !in_name(byte))
                .unwrap_or(self.rest().len());
            self.give(name, token);
            token = Token::Property;
            match self.rest() {
                [b'.', byte, ..] if *byte != b'$' && starts_name(*byte) => {
                    self.give(1, Token::Operator)
                }
                _ => return,
            }
        }
    }

    /// Goes into a `${` of a `quote` string, if it is not too deep.
    fn opens_hole(&mut self, quote: Quote) -> bool {
        match self.state.holes.iter_mut().find(|hole| hole.is_none()) {
            Some(hole) => {
                *hole = Some((quote, 0));
                true
            }
            None => false,
        }
    }

    /// The innermost `${…}` the code is in.
    fn hole(&mut self) -> Option<&mut (Quote, u32)> {
        self.state.holes.iter_mut().rev().find_map(Option::as_mut)
    }

    fn code(&mut self) {
        self.at += blanks(self.rest());
        let rest = self.rest();
        let Some(&first) = rest.first() else {
            return;
        };
        if rest.starts_with(b"//") {
            self.give(rest.trim_ascii_end().len(), Token::Comment);
            self.at = self.line.len();
        } else if rest.starts_with(b"/*") {
            self.comment(2);
        } else if let Some((quote, len)) = Quote::opens(rest) {
            self.string(quote, len);
        } else if first == b'/' && self.opens_slash() {
            self.string(Quote::Slash, 1);
        } else if first == b'@' && rest.get(1).is_some_and(|&byte| starts_name(byte)) {
            self.annotation();
        } else if first.is_ascii_digit() {
            self.number();
        } else if starts_name(first) {
            self.name();
        } else {
            self.sign(first);
        }
    }

    /// Whether the `/` at hand starts a string: a value may stand here, and another closes it.
    fn opens_slash(&mut self) -> bool {
        if !matches!(self.before, Before::Start | Before::Sign) || self.no_slash {
            return false;
        }
        let rest = self.rest();
        let mut at = 1;
        while at < rest.len() {
            match rest[at] {
                b'/' => return true,
                // The string's own escapes, so that it is closed where it is found to be.
                _ => at += Quote::Slash.escape(&rest[at..]).max(1),
            }
        }
        self.no_slash = true;
        false
    }

    fn annotation(&mut self) {
        let rest = self.rest();
        let mut len = 1 + name_length(&rest[1..]);
        if &rest[1..len] == b"interface" {
            self.give(len, Token::Keyword);
            self.before = Before::Sign;
            return;
        }
        while rest.get(len) == Some(&b'.') && name_length(&rest[len + 1..]) > 0 {
            len += 1 + name_length(&rest[len + 1..]);
        }
        self.give(len, Token::Annotation);
        // What it is on starts after it.
        self.before = Before::Start;
    }

    fn number(&mut self) {
        let rest = self.rest();
        let mut len = 0;
        while let Some(&byte) = rest.get(len) {
            let sign = matches!(byte, b'+' | b'-')
                && matches!(rest[len - 1], b'e' | b'E')
                && !rest.starts_with(b"0x")
                && rest.get(len + 1).is_some_and(u8::is_ascii_digit);
            // Not the `..` of `1..5`, nor the `.` of `1.plus`.
            let point = byte == b'.' && rest.get(len + 1).is_some_and(u8::is_ascii_digit);
            if !(byte.is_ascii_alphanumeric() || byte == b'_' || point || sign) {
                break;
            }
            len += 1;
        }
        self.give(len, Token::Number);
        self.before = Before::Value;
    }

    fn name(&mut self) {
        let rest = self.rest();
        let len = name_length(rest);
        let (name, after) = rest.split_at(len);
        let next = &after[blanks(after)..];
        let is_key = after.starts_with(b":") && !after.starts_with(b"::") && name != b"default";
        // Not where it is a type's: `final URL url`, `class DSL {`.
        let is_constant = is_all_capitals(name)
            && !after.starts_with(b"(")
            && !next.starts_with(b"{")
            && name_length(next) == 0;
        let (token, before) = if self.before == Before::Dot {
            let calls = after.starts_with(b"(") || next.starts_with(b"{");
            let token = if calls {
                Token::Call
            } else if is_constant {
                Token::Constant
            } else {
                Token::Property
            };
            (token, Before::Value)
        } else if is_key && self.before != Before::Value {
            (Token::Key, Before::Value)
        } else if matches!(name, b"true" | b"false" | b"null") {
            (Token::Constant, Before::Value)
        } else if KEYWORDS.contains(&name)
            || (BEFORE_NAMES.contains(&name) && after.len() > next.len() && name_length(next) > 0)
        {
            let value = matches!(name, b"this" | b"super");
            (
                Token::Keyword,
                if value { Before::Value } else { Before::Sign },
            )
        } else if after.starts_with(b"(") || next.starts_with(b"{") && !name[0].is_ascii_uppercase()
        {
            (Token::Call, Before::Value)
        } else if is_constant {
            (Token::Constant, Before::Value)
        } else if name[0].is_ascii_uppercase() {
            (Token::Type, Before::Value)
        } else if self.before == Before::Start && after.len() > next.len() && starts_argument(next)
        {
            // `id 'java'`, `apply plugin: 'x'`: a value comes after it.
            (Token::Call, Before::Sign)
        } else {
            (Token::Name, Before::Value)
        };
        self.give(len, token);
        self.before = before;
    }

    fn sign(&mut self, first: u8) {
        let (token, before) = match first {
            b'(' | b'[' | b'{' => (
                self.open(first),
                if first == b'{' {
                    Before::Start
                } else {
                    Before::Sign
                },
            ),
            b')' | b']' | b'}' => {
                if first == b'}' && self.closes_hole() {
                    return;
                }
                (
                    self.close(first),
                    if first == b'}' {
                        Before::Start
                    } else {
                        Before::Value
                    },
                )
            }
            b';' => (Token::Semicolon, Before::Start),
            b',' => (Token::Comma, Before::Sign),
            b'.' if self.rest().get(1) != Some(&b'.') => (Token::Operator, Before::Dot),
            b'=' if !matches!(self.rest().get(1), Some(b'=' | b'~')) && !self.goes_on_sign() => {
                (Token::Equals, Before::Sign)
            }
            b'-' if self.rest().starts_with(b"->") => {
                self.give(2, Token::Operator);
                self.before = Before::Start;
                return;
            }
            b'.' => {
                let dots = self.rest().iter().take_while(|&&byte| byte == b'.').count();
                self.give(dots, Token::Operator);
                self.before = Before::Sign;
                return;
            }
            _ => (Token::Operator, Before::Sign),
        };
        self.give(1, token);
        self.before = before;
    }

    /// Whether the `=` at hand is the end of a sign, as in `==` or `+=`.
    fn goes_on_sign(&self) -> bool {
        self.at > 0 && b"=!<>+-*/%&|^?~".contains(&self.line[self.at - 1])
    }

    /// Goes into a bracket. In a `${…}` only braces count, for its end.
    fn open(&mut self, sign: u8) -> Token {
        if let Some((_, braces)) = self.hole() {
            *braces += u32::from(sign == b'{');
            return Token::Operator;
        }
        let depth = self.state.depth;
        self.state.depth = depth.saturating_add(1);
        Token::Open(depth)
    }

    fn close(&mut self, sign: u8) -> Token {
        if let Some((_, braces)) = self.hole() {
            *braces = braces.saturating_sub(u32::from(sign == b'}'));
            return Token::Operator;
        }
        self.state.depth = self.state.depth.saturating_sub(1);
        Token::Close(self.state.depth)
    }

    /// Goes back to the string whose `${` the `}` at hand ends, if it ends one.
    fn closes_hole(&mut self) -> bool {
        let Some(at) = (0..MAX_HOLES)
            .rev()
            .find(|&at| self.state.holes[at].is_some())
        else {
            return false;
        };
        let Some((quote, 0)) = self.state.holes[at] else {
            return false;
        };
        self.state.holes[at] = None;
        self.give(1, Token::Interpolation);
        self.state.inside = Inside::String(quote);
        true
    }
}

/// Whether `name` is written as a constant's: `MAX_SIZE`, but not `T`.
fn is_all_capitals(name: &[u8]) -> bool {
    let name = &name[name.iter().take_while(|&&b| b == b'_').count()..];
    name.len() > 1
        && name[0].is_ascii_uppercase()
        && (name.iter()).all(|&b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Whether `text` starts what a command without brackets, `id 'java'`, takes: a string, a number or
/// a name, but not a word between two values.
fn starts_argument(text: &[u8]) -> bool {
    let name = name_length(text);
    if name > 0 {
        return !BETWEEN.contains(&&text[..name]);
    }
    match text {
        [b'\'' | b'"', ..] => true,
        [b'/', next, ..] => !next.is_ascii_whitespace() && !matches!(next, b'/' | b'*' | b'='),
        [first, ..] => first.is_ascii_digit(),
        [] => false,
    }
}
