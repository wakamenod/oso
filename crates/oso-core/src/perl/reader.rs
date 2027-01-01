//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's text.
//!
//! - It works on bytes: every sign that means something is ASCII, but for a quote's own, which is any character.
//! - Each step passes at least a byte. A `/` looks for its end on the line, once: if it has none, no later one on the line
//!   has one either.

use std::ops::Range;

use super::words::{
    BUILT_IN, KEYWORDS, MORE_KEYWORDS, VALUES, among, blanks, in_name, name_len, run, starts_name,
};
use super::{Before, Heredoc, Inside, State, Token};

pub(super) struct Reader<'a, F> {
    pub(super) state: &'a mut State,
    pub(super) line: &'a [u8],
    pub(super) text: &'a str,
    pub(super) at: usize,
    /// How many heredocs the line starts, and which.
    pub(super) starts: usize,
    pub(super) heredocs: [Heredoc; super::MOST_HEREDOCS],
    /// Whether a `/` was found to have no end on the line.
    no_pattern: bool,
    /// The word before, of `use` and `package`.
    names_package: bool,
    piece: F,
}

/// As [`super::starts_definition`].
pub(super) fn starts_definition(text: &[u8]) -> bool {
    let rest = [&b"sub"[..], b"package"]
        .iter()
        .find_map(|word| text.strip_prefix(*word));
    rest.is_some_and(|rest| {
        blanks(rest) > 0
            && rest[blanks(rest)..]
                .first()
                .is_some_and(|&byte| starts_name(byte))
    })
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        let text = line.strip_suffix('\n').unwrap_or(line);
        let text = text.strip_suffix('\r').unwrap_or(text);
        Self {
            state,
            line: text.as_bytes(),
            text,
            at: 0,
            starts: 0,
            heredocs: Default::default(),
            no_pattern: false,
            names_package: false,
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if self.state.heredocs[0].word != 0 {
            return self.heredoc();
        }
        let holds = match self.state.inside {
            Inside::Code => false,
            Inside::Text(quote) | Inside::Parts(quote) => !quote.pattern,
            Inside::Format => false,
        };
        if !holds && self.pod() {
            return;
        }
        if self.state.ended {
            return self.rest(Token::Pod);
        }
        if self.state.inside == Inside::Format {
            if self.line == b"." {
                self.state.inside = Inside::Code;
            }
            return self.rest(Token::String);
        }
        if self.state.inside != Inside::Code && !holds && starts_definition(self.line) {
            self.state.inside = Inside::Code;
        }
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Text(quote) => self.quoted(quote, self.at),
                Inside::Parts(quote) => self.next_part(quote),
                Inside::Code => self.code(),
                Inside::Format => return self.rest(Token::String),
            }
        }
        let (starts, heredocs) = (self.starts, self.heredocs);
        self.state.heredocs[..starts].copy_from_slice(&heredocs[..starts]);
    }

    pub(super) fn rest(&mut self, token: Token) {
        let lead = blanks(&self.line[self.at..]);
        self.at += lead;
        self.give(self.line.len() - self.at, token);
    }

    pub(super) fn give(&mut self, len: usize, token: Token) {
        if len > 0 {
            (self.piece)(self.at..self.at + len, token);
            self.at += len;
        }
    }

    fn code(&mut self) {
        self.at += blanks(&self.line[self.at..]);
        let rest = &self.line[self.at..];
        let Some(&byte) = rest.first() else {
            return;
        };
        let value = matches!(self.state.before, Before::Value | Before::Brace);
        match byte {
            b'#' => self.rest(Token::Comment),
            b'"' | b'\'' | b'`' => self.quote(self.at, 0, false, false),
            b'$' | b'@' => self.variable(),
            b'%' | b'&' | b'*' if !value && self.is_sigil(rest) => self.variable(),
            b'0'..=b'9' => self.number(),
            b'.' if !value && rest.get(1).is_some_and(u8::is_ascii_digit) => self.number(),
            b'/' if self.starts_pattern() => self.quote(self.at, 0, true, true),
            b'<' if self.starts_heredoc(rest) => {}
            b'<' if !value => self.handle(rest),
            b'{' => {
                let depth = self.state.depth;
                self.state.depth = depth.saturating_add(1);
                self.give(1, Token::Open(depth));
                self.state.before = Before::Start;
            }
            b'}' => {
                self.state.depth = self.state.depth.saturating_sub(1);
                self.give(1, Token::Close(self.state.depth));
                self.state.before = Before::Brace;
            }
            b'(' | b'[' => {
                self.give(1, Token::Open(self.state.depth));
                self.state.before = Before::Operator;
            }
            b')' | b']' => {
                self.give(1, Token::Close(self.state.depth));
                self.state.before = Before::Value;
            }
            _ if starts_name(byte) => self.word(rest),
            b'-' if rest.get(1).is_some_and(u8::is_ascii_alphabetic)
                && !rest.get(2).is_some_and(|&byte| in_name(byte))
                && !value =>
            {
                // `-e $file`, and `-s`, which starts no `s/…/`; or the name `-x` before a `=>`.
                self.give(2, Token::Function);
                self.state.before = Before::Operator;
            }
            _ => self.sign(rest),
        }
    }

    /// Whether the `%`, `&` or `*` that `rest` starts with is a variable's, where a value is to come.
    fn is_sigil(&self, rest: &[u8]) -> bool {
        // After a name only if it stands close to what follows alone: `print %h`, and `a % b`.
        let next = rest.get(1).copied().unwrap_or(b' ');
        let blank_before = self.at == 0 || self.line[self.at - 1].is_ascii_whitespace();
        let glob = rest[0] == b'*'
            && next.is_ascii_punctuation()
            && matches!(rest.get(2), Some(b' ' | b'\t' | b';'));
        (glob
            || starts_name(next)
            || matches!(next, b'$' | b'{' | b':' | b'+' | b'-' | b'^' | b'!'))
            && (self.state.before != Before::Name || blank_before)
            && !(rest[0] == b'&' && next == b'&')
    }

    fn sign(&mut self, rest: &[u8]) {
        let two = &rest[..rest.len().min(2)];
        let (len, before) = match two {
            b"=~" | b"!~" => (2, Before::Match),
            b"->" => (2, Before::Arrow),
            b"++" | b"--" => (
                2,
                if self.state.before == Before::Value {
                    Before::Value
                } else {
                    Before::Operator
                },
            ),
            b"=>" | b"==" | b"!=" | b"<=" | b">=" | b"&&" | b"||" | b"//" | b"**" | b"::"
            | b"<<" | b">>" | b".." => (2, Before::Operator),
            [b';', ..] => (1, Before::Start),
            _ => (
                self.text[self.at..]
                    .chars()
                    .next()
                    .map_or(1, char::len_utf8),
                Before::Operator,
            ),
        };
        self.names_package &= rest[0] != b';';
        self.give(len, Token::Sign);
        self.state.before = before;
    }

    fn number(&mut self) {
        let rest = &self.line[self.at..];
        let mut len = run(rest, |byte| byte.is_ascii_alphanumeric() || byte == b'_');
        // `1.5`, and `1..5`.
        if rest.get(len) == Some(&b'.') && rest.get(len + 1) != Some(&b'.') {
            len += 1 + run(&rest[len + 1..], |byte| {
                byte.is_ascii_alphanumeric() || byte == b'_'
            });
        }
        if rest[..len].ends_with(b"e")
            && matches!(rest.get(len), Some(b'-' | b'+'))
            && !rest.starts_with(b"0x")
        {
            len += 1 + run(&rest[len + 1..], |byte| byte.is_ascii_digit());
        }
        // `3.14.1`, a version.
        self.give(len.max(1), Token::Number);
        self.state.before = Before::Value;
    }

    /// Reads a variable from its `$`, `@`, `%`, `&` or `*`.
    fn variable(&mut self) {
        let rest = &self.line[self.at..];
        let sigil = rest[0];
        let mut len = run(rest, |byte| byte == b'$');
        if len == 0 {
            len = 1 + run(&rest[1..], |byte| byte == b'$');
        }
        let after = &rest[len..];
        let next = after.first().copied();
        let more = match next {
            Some(b'#')
                if sigil == b'$'
                    && after
                        .get(1)
                        .is_some_and(|&byte| byte == b'{' || byte == b'$' || starts_name(byte)) =>
            {
                // `$#x`, `$#{…}`, `$#$x`.
                1 + run(&after[1..], |byte| byte == b'$')
                    + name_len(&after[1 + run(&after[1..], |byte| byte == b'$')..])
            }
            Some(byte) if in_name(byte) || after.starts_with(b"::") => {
                if byte.is_ascii_digit() {
                    run(after, |byte| byte.is_ascii_digit())
                } else {
                    name_len(after)
                }
            }
            Some(b'{') => {
                // `${name}` and `${^NAME}`; any other holds code.
                let start = 1 + usize::from(after.get(1) == Some(&b'^'));
                let inner = name_len(&after[start..]);
                if inner > 0 && after.get(start + inner) == Some(&b'}') {
                    start + inner + 1
                } else {
                    0
                }
            }
            Some(b'^') if after.get(1).is_some_and(u8::is_ascii_uppercase) => 2,
            // `$$` alone is the process's number; `$&`, `$'`, `$/` and the like are variables too.
            Some(byte) if sigil == b'$' && len == 1 && byte.is_ascii_punctuation() => 1,
            Some(b'-' | b'+' | b'!') if matches!(sigil, b'@' | b'%') && len == 1 => 1,
            Some(byte) if sigil == b'*' && byte.is_ascii_punctuation() && byte != b'{' => 1,
            _ => 0,
        };
        let code = next == Some(b'{') && more == 0;
        let len = len + more;
        self.give(
            len,
            if len == 1 && !code && sigil != b'$' {
                Token::Sign
            } else {
                Token::Variable
            },
        );
        self.state.before = if code {
            Before::Operator
        } else {
            Before::Value
        };
    }

    /// Whether the `/` at hand starts a pattern.
    fn starts_pattern(&mut self) -> bool {
        match self.state.before {
            Before::Start | Before::Operator | Before::Match => true,
            Before::Value | Before::Arrow => false,
            // After a block's `}` at a line's start a statement starts; else it is a hash's or an index's.
            Before::Brace => false,
            Before::Name if !self.before_looks_like_a_pattern() => false,
            Before::Name | Before::Word => self.ends_on_line(),
        }
    }

    /// Whether, after a name, the `/` stands as a pattern's does: blanks before it, and none after.
    fn before_looks_like_a_pattern(&self) -> bool {
        let before = self.at > 0 && self.line[self.at - 1].is_ascii_whitespace();
        let after = self
            .line
            .get(self.at + 1)
            .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'=');
        before && after
    }

    /// Whether the `/` at hand has another after it on the line, outside a `[…]`'s escapes.
    fn ends_on_line(&mut self) -> bool {
        if self.no_pattern {
            return false;
        }
        let mut at = self.at + 1;
        while let Some(&byte) = self.line.get(at) {
            match byte {
                b'\\' => at += 2,
                b'/' => return true,
                _ => at += 1,
            }
        }
        self.no_pattern = true;
        false
    }

    /// Reads `<STDIN>`, `<$file>`, `<*.c>` or a `<` alone.
    fn handle(&mut self, rest: &[u8]) {
        let inner = run(&rest[1..], |byte| {
            in_name(byte)
                || matches!(
                    byte,
                    b'$' | b':'
                        | b'*'
                        | b'.'
                        | b'/'
                        | b'~'
                        | b'-'
                        | b'{'
                        | b'}'
                        | b'['
                        | b']'
                        | b'?'
                )
        });
        if rest.get(1 + inner) == Some(&b'>') && self.state.before != Before::Value {
            self.give(inner + 2, Token::Constant);
            self.state.before = Before::Value;
        } else {
            self.sign(rest);
        }
    }

    /// Reads a name, and what its word starts.
    fn word(&mut self, rest: &[u8]) {
        let mut len = name_len(rest);
        // `Old'name`, as `Old::name` was written; `eq'a'` is a word and a string.
        if rest[0].is_ascii_uppercase()
            && rest.get(len) == Some(&b'\'')
            && rest.get(len + 1).is_some_and(|&byte| starts_name(byte))
        {
            len += 1 + name_len(&rest[len + 1..]);
        }
        let word = &rest[..len];
        let after = &rest[len..];
        let next = &after[blanks(after)..];
        let before = std::mem::replace(&mut self.state.before, Before::Word);
        let names_package = std::mem::take(&mut self.names_package);
        let arrow = next.starts_with(b"=>");
        if before == Before::Arrow {
            self.state.before = Before::Value;
            return self.give(len, Token::Function);
        }
        // `{word}` alone is a key.
        let braced = self.at > 0
            && self.line[..self.at].trim_ascii_end().ends_with(b"{")
            && next.starts_with(b"}");
        if arrow || (braced && !word.contains(&b':')) {
            self.state.before = Before::Value;
            return self.give(len, Token::Key);
        }
        if names_package {
            self.state.before = Before::Value;
            return self.give(len, Token::Package);
        }
        if (word == b"__END__" || word == b"__DATA__") && self.at == 0 {
            self.give(len, Token::Keyword);
            self.state.ended = true;
            self.state.before = Before::Start;
            return self.rest(Token::Pod);
        }
        if self.quote_like(word, after, before) {
            return;
        }
        self.plain_word(word, after, before);
    }

    /// Reads `word`, which starts no text and is no key, with `after` behind it, and `before` what came last.
    fn plain_word(&mut self, word: &[u8], after: &[u8], before: Before) {
        let (len, next) = (word.len(), &after[blanks(after)..]);
        // `v1.2.3`.
        if word[0] == b'v'
            && word.len() > 1
            && word[1..].iter().all(u8::is_ascii_digit)
            && before != Before::Start
        {
            let more = run(after, |byte| byte.is_ascii_digit() || byte == b'.');
            self.state.before = Before::Value;
            return self.give(len + more, Token::Number);
        }
        if word.contains(&b':') {
            let called = next.starts_with(b"(");
            self.state.before = Before::Name;
            return self.give(len, if called { Token::Function } else { Token::Type });
        }
        // A block's `}` ends a statement.
        let starts = matches!(before, Before::Start | Before::Brace);
        match word {
            b"sub" | b"method" if before != Before::Operator || word == b"sub" => {
                return self.sub(word, after);
            }
            b"package" | b"class" | b"role"
                if starts && next.first().is_some_and(|&byte| starts_name(byte)) =>
            {
                self.names_package = true;
                return self.give(len, Token::Definition);
            }
            b"use" | b"no" | b"require" => {
                self.give(len, Token::Keyword);
                let lead = blanks(after);
                let name = name_len(next);
                if next.first().is_some_and(|&byte| starts_name(byte)) {
                    self.at += lead;
                    self.give(name, Token::Type);
                }
                self.state.before = Before::Operator;
                return;
            }
            b"format" if starts && is_format(next) => {
                self.give(len, Token::Keyword);
                self.rest(Token::Sign);
                self.state.inside = Inside::Format;
                self.state.before = Before::Start;
                return;
            }
            [b'_', b'_', ..] => {
                self.state.before = Before::Value;
                return self.give(len, Token::Constant);
            }
            _ => {}
        }
        self.known_word(word, next, before);
    }

    /// Reads `word`, which starts nothing that it knows of, by the lists of words and by how it is written.
    fn known_word(&mut self, word: &[u8], next: &[u8], before: Before) {
        // `x` repeats after a value, and is a name elsewhere: `x3` after one too.
        if before == Before::Value && word[0] == b'x' && word[1..].iter().all(u8::is_ascii_digit) {
            self.give(1, Token::Keyword);
            return;
        }
        let keyword = among(&KEYWORDS, word) || (among(&MORE_KEYWORDS, word) && word != b"x");
        let built_in = among(&BUILT_IN, word);
        self.state.before = if VALUES.contains(&word) {
            Before::Value
        } else if word == b"split" {
            Before::Match
        } else if keyword || built_in {
            Before::Word
        } else {
            Before::Name
        };
        let token = if keyword {
            Token::Keyword
        } else if built_in || next.starts_with(b"(") {
            Token::Function
        } else if !word[0].is_ascii_uppercase() {
            // A call with no brackets, or a label: no one can tell.
            Token::Sign
        } else if word.iter().any(u8::is_ascii_lowercase) {
            Token::Type
        } else {
            Token::Constant
        };
        self.give(word.len(), token);
    }

    /// Reads `sub`, its name, and its prototype, which holds no variable.
    fn sub(&mut self, word: &[u8], after: &[u8]) {
        let lead = blanks(after);
        let name = name_len(&after[lead..]);
        if name == 0 || lead == 0 || !starts_name(after[lead]) {
            self.give(word.len(), Token::Keyword);
            self.at += lead;
        } else {
            self.give(word.len(), Token::Definition);
            self.at += lead;
            self.give(name, Token::Defined);
            self.at += blanks(&self.line[self.at..]);
        }
        let rest = &self.line[self.at..];
        if rest.first() == Some(&b'(') {
            let inner = run(&rest[1..], |byte| {
                matches!(
                    byte,
                    b'$' | b'@'
                        | b'%'
                        | b'&'
                        | b'*'
                        | b';'
                        | b'\\'
                        | b'['
                        | b']'
                        | b'+'
                        | b'_'
                        | b' '
                )
            });
            if rest.get(1 + inner) == Some(&b')') {
                self.give(inner + 2, Token::Sign);
            }
        }
        self.state.before = Before::Operator;
    }
}

/// Whether `next`, after `format`, names one and ends with its `=`.
fn is_format(next: &[u8]) -> bool {
    let name = name_len(next);
    next[name..].trim_ascii() == b"="
}
