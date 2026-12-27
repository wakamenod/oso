//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other
//!   character belong to a name or a text, so a piece never ends inside a character.
//! - Each step passes at least a byte, and what looks ahead does so for what it then passes.

use std::ops::Range;

use super::words::{
    ATTRIBUTES, CONSTANTS, KEYWORDS, KEYWORDS_BEFORE, VALUES, is_all_capitals, is_type,
};
use super::{Brackets, Inside, MAX_BRANCHES, MAX_WORD, State, Token};

/// What stands before the place at hand, on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// A sign or a word a value comes after, or nothing.
    Sign,
    /// A `.` or `->`.
    Dot,
    Value,
}

/// What the words of the line at hand are read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Code,
    /// After `#define` and the like: a name comes that it defines or asks for.
    Defines,
    /// After `#import` and the like: a file's name comes.
    Imports,
    /// After `@property`, up to the end of its `(…)`.
    Property,
    /// After `@selector`, up to the end of its `(…)`.
    Selector,
}

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    before: Before,
    kind: Line,
    /// Whether a `:` outside every bracket came on this line, as one does in a method's name.
    parts: bool,
    piece: F,
}

fn starts_name(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$') || byte >= 0x80
}

fn name_length(text: &[u8]) -> usize {
    if text.first().is_some_and(|&byte| starts_name(byte)) {
        (text.iter())
            .position(|&byte| !(starts_name(byte) || byte.is_ascii_digit()))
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

/// Whether the line goes on with the next: it ends with `\`.
fn goes_on(line: &[u8]) -> bool {
    line.trim_ascii_end().ends_with(b"\\")
}

impl Brackets {
    fn open(&mut self, square: bool) -> u32 {
        let depth = self.depth;
        self.depth = depth.saturating_add(1);
        self.squares = self.squares << 1 | u64::from(square);
        depth
    }

    fn close(&mut self) -> u32 {
        self.depth = self.depth.saturating_sub(1);
        self.squares >>= 1;
        self.depth
    }

    fn in_square(self) -> bool {
        self.depth > 0 && self.squares & 1 == 1
    }
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        Self {
            state,
            line: line.as_bytes(),
            at: 0,
            before: Before::Sign,
            kind: Line::Code,
            parts: false,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if self.state.inside == Inside::Code && !self.state.directive {
            self.starts();
        }
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Code => self.code(),
                Inside::Comment => self.comment(0),
                Inside::String(quote) => self.string(quote, 0),
                Inside::Raw(word, len) => self.raw(word, len, 0),
            }
        }
        self.state.directive &= goes_on(self.line);
    }

    /// What only the start of a line can be: a directive, a method's sign or a class's word.
    fn starts(&mut self) {
        let start = blanks(self.line);
        let text = &self.line[start..];
        if text.starts_with(b"#") {
            self.at = start;
            self.directive();
        } else if start == 0 {
            let class = [
                &b"@interface"[..],
                b"@implementation",
                b"@protocol",
                b"@end",
            ];
            if matches!(text, [b'-' | b'+', b' ' | b'\t' | b'(', ..]) {
                // A method's, unless something is open, as a sum over lines.
                if self.state.brackets.depth == 0 {
                    self.give(1, Token::Operator);
                    self.state.method = true;
                }
            } else if class
                .contains(&&text[..(1 + name_length(&text[1.min(text.len())..])).min(text.len())])
            {
                self.state.brackets = Brackets::default();
                self.state.method = false;
            }
        }
    }

    /// The directive at hand, up to what it is about.
    fn directive(&mut self) {
        let rest = self.rest();
        let gap = 1 + blanks(&rest[1..]);
        let len = gap + name_length(&rest[gap..]);
        let word = &rest[gap..len];
        self.give(if word.is_empty() { 1 } else { len }, Token::Directive);
        self.state.directive = true;
        match word {
            b"import" | b"include" | b"include_next" => self.kind = Line::Imports,
            b"define" | b"undef" | b"ifdef" | b"ifndef" | b"elifdef" | b"elifndef" => {
                self.kind = Line::Defines;
            }
            // Prose, whose `'` opens nothing.
            b"error" | b"warning" => self.prose(Token::String),
            b"pragma" => {
                let text = self.rest();
                let gap = blanks(text);
                if &text[gap..gap + name_length(&text[gap..])] == b"mark" {
                    self.at += gap;
                    self.give(4, Token::Directive);
                    self.prose(Token::Comment);
                }
            }
            _ => {}
        }
        self.branch(word);
    }

    /// The rest of the line as `token`.
    fn prose(&mut self, token: Token) {
        self.at += blanks(self.rest());
        self.give(self.rest().trim_ascii_end().len(), token);
        self.at = self.line.len();
    }

    /// Follows the branches of an `#if`: each starts with the brackets the first one did.
    fn branch(&mut self, word: &[u8]) {
        let open = self.state.ifs as usize;
        match word {
            b"if" | b"ifdef" | b"ifndef" => {
                if open < MAX_BRANCHES {
                    self.state.branches[open] = self.state.brackets;
                }
                self.state.ifs = self.state.ifs.saturating_add(1);
            }
            b"else" | b"elif" | b"elifdef" | b"elifndef" => {
                if (1..=MAX_BRANCHES).contains(&open) {
                    self.state.brackets = self.state.branches[open - 1];
                }
            }
            b"endif" => {
                self.state.ifs = self.state.ifs.saturating_sub(1);
                if (1..=MAX_BRANCHES).contains(&open) {
                    self.state.branches[open - 1] = Brackets::default();
                }
            }
            _ => {}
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

    /// The string or the character at hand, whose first `at` bytes are what opens it.
    fn string(&mut self, quote: u8, mut at: usize) {
        let rest = self.rest();
        while at < rest.len() {
            if rest[at] == quote {
                self.give(at + 1, Token::String);
                self.state.inside = Inside::Code;
                self.before = Before::Value;
                return;
            }
            at += if rest[at] == b'\\' { 2 } else { 1 };
        }
        self.state.inside = if goes_on(self.line) {
            Inside::String(quote)
        } else {
            Inside::Code
        };
        self.give(rest.trim_ascii_end().len(), Token::String);
        self.at = self.line.len();
    }

    /// The `R"…(` at hand, whose first `at` bytes open it, up to its `)…"`.
    fn raw(&mut self, word: [u8; MAX_WORD], len: u8, at: usize) {
        let rest = self.rest();
        let word_length = usize::from(len);
        let end = rest[at..].windows(word_length + 2).position(|part| {
            part[0] == b')'
                && part[word_length + 1] == b'"'
                && part[1..=word_length] == word[..word_length]
        });
        if let Some(end) = end {
            self.give(at + end + word_length + 2, Token::String);
            self.state.inside = Inside::Code;
            self.before = Before::Value;
        } else {
            self.state.inside = Inside::Raw(word, len);
            self.give(rest.trim_ascii_end().len(), Token::String);
            self.at = self.line.len();
        }
    }

    /// Reads the string that starts after a prefix of `prefix` bytes, `L"` or `u8R"(`, if one does.
    fn prefixed(&mut self, prefix: usize) -> bool {
        let rest = self.rest();
        let (name, after) = rest.split_at(prefix);
        let Some(&quote @ (b'"' | b'\'')) = after.first() else {
            return false;
        };
        let (is_raw, kind) = match name {
            [kind @ .., b'R'] if quote == b'"' => (true, kind),
            _ => (false, name),
        };
        if !matches!(kind, b"" | b"L" | b"u" | b"U" | b"u8") {
            return false;
        }
        if !is_raw {
            self.string(quote, prefix + 1);
            return true;
        }
        let open = after[1..]
            .iter()
            .take(MAX_WORD + 1)
            .position(|&b| b == b'(');
        let Some(len) = open else {
            return false;
        };
        let mut word = [0; MAX_WORD];
        word[..len].copy_from_slice(&after[1..=len]);
        #[expect(clippy::cast_possible_truncation, reason = "at most MAX_WORD")]
        self.raw(word, len as u8, prefix + len + 2);
        true
    }

    fn code(&mut self) {
        self.at += blanks(self.rest());
        let rest = self.rest();
        let Some(&first) = rest.first() else {
            return;
        };
        // `.5`, where a value may start.
        let digit_after = rest.get(1).is_some_and(u8::is_ascii_digit);
        let fraction = first == b'.' && digit_after && self.before != Before::Value;
        if rest.starts_with(b"//") {
            self.give(rest.trim_ascii_end().len(), Token::Comment);
            self.at = self.line.len();
        } else if rest.starts_with(b"/*") {
            self.comment(2);
        } else if first == b'<' && self.kind == Line::Imports {
            let end = rest.iter().position(|&byte| byte == b'>');
            self.give(
                end.map_or(rest.trim_ascii_end().len(), |end| end + 1),
                Token::String,
            );
        } else if matches!(first, b'"' | b'\'') {
            self.string(first, 1);
        } else if rest.starts_with(b"@\"") {
            self.string(b'"', 2);
        } else if first == b'@' && name_length(&rest[1..]) > 0 {
            self.at_word();
        } else if first.is_ascii_digit() || fraction {
            self.number();
        } else if starts_name(first) {
            self.name();
        } else {
            self.sign(first);
        }
    }

    /// A word with an `@`: a keyword, or a boxed `@YES`.
    fn at_word(&mut self) {
        let name = name_length(&self.rest()[1..]);
        let word = &self.rest()[1..=name];
        self.before = Before::Sign;
        if CONSTANTS.contains(&word) {
            self.give(1 + name, Token::Constant);
            self.before = Before::Value;
            return;
        }
        match word {
            b"property" => self.kind = Line::Property,
            b"selector" => self.kind = Line::Selector,
            _ => {}
        }
        self.give(1 + name, Token::Keyword);
    }

    fn number(&mut self) {
        let rest = self.rest();
        let hex = rest.starts_with(b"0x") || rest.starts_with(b"0X");
        let mut len = 0;
        while let Some(&byte) = rest.get(len) {
            let sign = matches!(byte, b'+' | b'-')
                && len > 0
                && match rest[len - 1] {
                    b'e' | b'E' => !hex,
                    b'p' | b'P' => hex,
                    _ => false,
                };
            // C++'s `1'000`.
            let mark = byte == b'\'' && rest.get(len + 1).is_some_and(u8::is_ascii_hexdigit);
            if !(byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_') || sign || mark) {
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
        if self.prefixed(len) {
            return;
        }
        let (name, after) = rest.split_at(len);
        let next = &after[blanks(after)..];
        let (token, before) = if self.kind == Line::Defines {
            self.kind = Line::Code;
            (Token::Directive, Before::Sign)
        } else if self.says(after) {
            (Token::Call, Before::Value)
        } else if self.before == Before::Dot {
            let token = if after.starts_with(b"(") {
                Token::Call
            } else if is_all_capitals(name) {
                Token::Constant
            } else {
                Token::Property
            };
            (token, Before::Value)
        } else if CONSTANTS.contains(&name) {
            (Token::Constant, Before::Value)
        } else if name == b"__attribute__" || name == b"__has_feature" || self.asks(name) {
            (Token::Directive, Before::Sign)
        } else if self.is_keyword(name, next, after.len() > next.len()) {
            let value = VALUES.contains(&name);
            (
                Token::Keyword,
                if value { Before::Value } else { Before::Sign },
            )
        } else if is_type(name) {
            (Token::Type, Before::Value)
        } else if after.starts_with(b"(") {
            (Token::Call, Before::Value)
        } else if is_all_capitals(name) && name_length(next) == 0 {
            (Token::Constant, Before::Value)
        } else if name[0].is_ascii_uppercase() {
            (Token::Type, Before::Value)
        } else {
            (Token::Name, Before::Value)
        };
        self.give(len, token);
        self.before = before;
    }

    /// Whether the name at hand, before `after`, is a part of a method's name: in a method's head,
    /// in a message or in a `@selector(…)`.
    fn says(&self, after: &[u8]) -> bool {
        if self.kind == Line::Selector {
            return true;
        }
        let part = after.starts_with(b":") && !after.starts_with(b"::");
        let brackets = self.state.brackets;
        if self.state.method && brackets.depth == 0 {
            // `- (id)a:(id)b c:(id)d`, or the whole of `- (void)a`.
            let first = !(self.line[..self.at].trim_ascii_end()).ends_with(b":");
            return part || (first && self.is_whole_name(after));
        }
        // `[a b:c]`, and `[a b]`, but not `a[b]`.
        let apart = self.at > 0 && self.line[self.at - 1].is_ascii_whitespace();
        let ends = after[blanks(after)..].starts_with(b"]");
        brackets.in_square() && (part || (ends && apart && self.before == Before::Value))
    }

    /// Whether the name at hand is that of a method with no arguments: its type is right before it,
    /// or its `-` is.
    fn is_whole_name(&self, after: &[u8]) -> bool {
        let head = self.line[..self.at].trim_ascii_end();
        let starts = matches!(self.line, [b'-' | b'+', ..]);
        let next = &after[blanks(after)..];
        starts
            && !self.parts
            && (head.len() == 1 || head.ends_with(b")"))
            && !next.starts_with(b"(")
    }

    /// Whether `name` asks the preprocessor something, in a directive.
    fn asks(&self, name: &[u8]) -> bool {
        self.state.directive && (name == b"defined" || name.starts_with(b"__has_"))
    }

    /// Whether `name` is a keyword before `next`, which is `apart` from it or right after it.
    fn is_keyword(&self, name: &[u8], next: &[u8], apart: bool) -> bool {
        let in_types = self.state.method && self.state.brackets.depth > 0;
        KEYWORDS.contains(&name)
            || ((self.kind == Line::Property || in_types) && ATTRIBUTES.contains(&name))
            // `for (id a in b)`.
            || (name == b"in" && self.before == Before::Value && apart && !next.starts_with(b"="))
            || (self.before != Before::Value
                && KEYWORDS_BEFORE.contains(&name)
                && ((apart && name_length(next) > 0) || matches!(next, [b'<' | b':', ..]))
                && !next.starts_with(b"::"))
    }

    fn sign(&mut self, first: u8) {
        let rest = self.rest();
        let (token, before) = match first {
            b'(' | b'[' | b'{' => {
                if first == b'{' && self.state.brackets.depth == 0 && !self.state.directive {
                    self.state.method = false;
                }
                (self.open(first == b'['), Before::Sign)
            }
            b')' | b']' | b'}' => {
                if matches!(self.kind, Line::Property | Line::Selector) {
                    self.kind = Line::Code;
                }
                let value = first != b'}';
                (
                    self.close(),
                    if value { Before::Value } else { Before::Sign },
                )
            }
            b';' => {
                if self.state.brackets.depth == 0 {
                    self.state.method = false;
                }
                (Token::Semicolon, Before::Sign)
            }
            b',' => (Token::Comma, Before::Sign),
            b'.' if !rest.starts_with(b"..") => (Token::Operator, Before::Dot),
            b'=' if rest.get(1) != Some(&b'=') && !self.ends_sign() => {
                (Token::Equals, Before::Sign)
            }
            b'-' if rest.starts_with(b"->") => {
                self.give(2, Token::Operator);
                self.before = Before::Dot;
                return;
            }
            _ => {
                self.parts |= first == b':' && self.state.brackets.depth == 0;
                (Token::Operator, Before::Sign)
            }
        };
        self.give(1, token);
        self.before = before;
    }

    /// Whether the `=` at hand is the end of a sign, as in `==` or `+=`.
    fn ends_sign(&self) -> bool {
        self.at > 0 && b"=!<>+-*/%&|^~".contains(&self.line[self.at - 1])
    }

    /// Goes into a bracket. A directive's count for nothing, as a macro may open one alone.
    fn open(&mut self, square: bool) -> Token {
        if self.state.directive {
            return Token::Operator;
        }
        Token::Open(self.state.brackets.open(square))
    }

    fn close(&mut self) -> Token {
        if self.state.directive {
            return Token::Operator;
        }
        Token::Close(self.state.brackets.close())
    }
}
