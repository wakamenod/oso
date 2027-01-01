//! Reads what is text in Perl: quoted texts, heredocs and POD.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's text.

use std::hash::{DefaultHasher, Hasher as _};
use std::ops::Range;

use super::reader::Reader;
use super::words::{blanks, in_name, run, starts_name};
use super::{Before, Heredoc, Inside, MOST_HEREDOCS, Quote, Token};

/// What closes `open`, if it is a bracket.
fn closer(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => return None,
    })
}

fn hash(word: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(word);
    hasher.finish().max(1)
}

impl<F: FnMut(Range<usize>, Token)> Reader<'_, F> {
    pub(super) fn heredoc(&mut self) {
        let Heredoc { word, indented } = self.state.heredocs[0];
        let lead = if indented { blanks(self.line) } else { 0 };
        if hash(&self.line[lead..]) == word {
            self.state.heredocs.rotate_left(1);
            self.state.heredocs[MOST_HEREDOCS - 1] = Heredoc::default();
            return self.rest(Token::Heredoc);
        }
        self.rest(Token::String);
    }

    /// Reads the line as POD's, if it is.
    pub(super) fn pod(&mut self) -> bool {
        let word = self
            .line
            .strip_prefix(b"=")
            .map(|rest| &rest[..run(rest, in_name)]);
        let word = word.filter(|word| word.first().is_some_and(|&byte| byte.is_ascii_alphabetic()));
        // In an open pattern or a `format`, and after an operator, only POD's own words are.
        let known = word.is_some_and(|word| {
            word.starts_with(b"head")
                || matches!(
                    word,
                    b"pod"
                        | b"cut"
                        | b"over"
                        | b"item"
                        | b"back"
                        | b"begin"
                        | b"end"
                        | b"for"
                        | b"encoding"
                )
        });
        if !self.state.pod {
            if word.is_none()
                || !(known
                    || (self.state.inside == Inside::Code && self.state.before == Before::Start))
            {
                return false;
            }
            if self.state.inside != Inside::Code {
                self.state.inside = Inside::Code;
            }
            // POD stands where a statement may start.
            (self.state.pod, self.state.before) = (true, Before::Start);
        }
        match word {
            Some(b"cut") => {
                self.state.pod = false;
                self.rest(Token::Pod);
            }
            Some([b'h', b'e', b'a', b'd', level @ b'1'..=b'6']) => {
                let level = level - b'0';
                self.give(6, Token::Pod);
                self.rest(Token::Heading(level));
            }
            _ => self.rest(Token::Pod),
        }
        true
    }

    /// Reads a quoted text on from `from`, its start where it goes on, as far as its end or the line's.
    pub(super) fn quoted(&mut self, mut quote: Quote, from: usize) {
        if from == self.at {
            // It goes on from a line before.
            self.at += blanks(&self.line[self.at..]);
        }
        let mut chars = self.text[from..].char_indices();
        while let Some((at, c)) = chars.next() {
            if c == '\\' {
                chars.next();
            } else if c == quote.close {
                if quote.depth > 0 {
                    quote.depth -= 1;
                    continue;
                }
                let mut end = from + at + c.len_utf8();
                if quote.more > 0 && quote.open.is_none() {
                    // The next part starts where this one ends: `s/a/b/`.
                    quote.more -= 1;
                    continue;
                }
                if quote.more > 0 {
                    self.state.inside = Inside::Parts(quote);
                } else {
                    if quote.flags {
                        end += run(&self.line[end..], |byte| byte.is_ascii_alphabetic());
                    }
                    self.state.inside = Inside::Code;
                    self.state.before = Before::Value;
                }
                return self.give(end - self.at, Token::String);
            } else if Some(c) == quote.open {
                quote.depth += 1;
            }
        }
        self.state.inside = Inside::Text(quote);
        self.rest_of_text();
    }

    fn rest_of_text(&mut self) {
        let lead = blanks(&self.line[self.at..]);
        self.at += lead;
        self.give(self.line.len() - self.at, Token::String);
    }

    /// The next part of a text, after blanks and comments: `s{a} {b}`.
    pub(super) fn next_part(&mut self, mut quote: Quote) {
        self.at += blanks(&self.line[self.at..]);
        let Some(open) = self.text[self.at..].chars().next() else {
            return;
        };
        if open == '#' {
            return self.rest(Token::Comment);
        }
        (quote.open, quote.close) = match closer(open) {
            Some(close) => (Some(open), close),
            None => (None, open),
        };
        (quote.depth, quote.more) = (0, quote.more.saturating_sub(1));
        self.quoted(quote, self.at + open.len_utf8());
    }

    /// Starts the quoted text whose opening quote is at `at`, and which has `more` parts after its first.
    pub(super) fn quote(&mut self, at: usize, more: u8, flags: bool, pattern: bool) {
        let Some(open) = self.text[at..].chars().next() else {
            return self.give(at - self.at, Token::Sign);
        };
        let close = closer(open);
        let quote = Quote {
            close: close.unwrap_or(open),
            open: close.map(|_| open),
            depth: 0,
            more,
            flags,
            pattern,
        };
        self.quoted(quote, at + open.len_utf8());
    }

    /// Reads the `<<"WORD"` that `rest` starts with, if it is one.
    pub(super) fn starts_heredoc(&mut self, rest: &[u8]) -> bool {
        let Some(after) = rest.strip_prefix(b"<<") else {
            return false;
        };
        if self.starts == MOST_HEREDOCS {
            return false;
        }
        let indented = after.first() == Some(&b'~');
        let after = &after[usize::from(indented)..];
        // `<< "WORD"` too.
        let lead = blanks(after);
        let quoted = matches!(after.get(lead), Some(b'"' | b'\''));
        let lead = if quoted && !matches!(self.state.before, Before::Value | Before::Brace) {
            lead
        } else {
            0
        };
        let after = &after[lead..];
        // Close after a value it shifts, but for one in a variable: `print $file <<EOF`.
        let value = matches!(self.state.before, Before::Value | Before::Brace);
        let spaced = self.at > 0 && self.line[self.at - 1].is_ascii_whitespace();
        let (len, word) = match after.first() {
            Some(&quote @ (b'"' | b'\'' | b'`')) => {
                let len = run(&after[1..], |byte| byte != quote);
                if 1 + len >= after.len() {
                    return false;
                }
                (len + 2, &after[1..=len])
            }
            Some(&byte) if starts_name(byte) || byte == b'\\' => {
                if value && !spaced {
                    return false;
                }
                let start = usize::from(byte == b'\\');
                let len = run(&after[start..], in_name);
                // `<<name>>` is a template's.
                if len == 0 || after[start + len..].starts_with(b">>") {
                    return false;
                }
                (start + len, &after[start..start + len])
            }
            _ => return false,
        };
        self.heredocs[self.starts] = Heredoc {
            word: hash(word),
            indented,
        };
        self.starts += 1;
        self.give(2 + usize::from(indented) + lead + len, Token::Heredoc);
        self.state.before = Before::Value;
        true
    }

    /// Reads `q`, `s` and their kin with their text, if `word` is one that starts it with `after`.
    pub(super) fn quote_like(&mut self, word: &[u8], after: &[u8], before: Before) -> bool {
        let (parts, flags, pattern) = match word {
            b"q" | b"qq" | b"qw" | b"qx" => (0, false, false),
            b"m" | b"qr" => (0, true, true),
            b"s" | b"tr" | b"y" => (1, true, true),
            _ => return false,
        };
        let lead = blanks(after);
        let Some(&first) = after.get(lead) else {
            // Its text starts on a line below: `$x =~ tr`.
            if before != Before::Match && (word.len() < 2 || before == Before::Start) {
                return false;
            }
            self.give(word.len(), Token::String);
            self.state.inside = Inside::Parts(Quote {
                close: ' ',
                open: None,
                depth: 0,
                more: parts + 1,
                flags,
                pattern,
            });
            return true;
        };
        // `y = 1`, `s => 2`, `(s, 3)`, and a `#` after a blank, which starts a comment.
        let starts = match first {
            // `m,a/b,` with no blank on either side.
            b',' => lead == 0 && !after.get(1).is_none_or(u8::is_ascii_whitespace),
            b';' | b')' => false,
            b'=' => lead == 0 && after.get(1) != Some(&b'>') && after.get(1) != Some(&b' '),
            b'#' => lead == 0,
            byte => !in_name(byte) || byte >= 0x80,
        };
        if starts {
            self.quote(self.at + word.len() + lead, parts, flags, pattern);
        }
        starts
    }
}
