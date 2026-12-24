//! A Dockerfile's indentation rules (ADR 0349) and the reader they need: which lines go on with
//! an instruction, and which are a heredoc's.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it reads the text itself.
//!
//! - An instruction is at column 0. The first line it goes on over is one level in, and each new
//!   one after that takes the indentation of the line before.
//! - An existing line that an instruction goes on over moves only from column 0: a deeper one is
//!   how the person lines up its shell code.
//! - A comment between such lines, and a heredoc's text, keep their indentation.
//! - What `# escape=` names in the file's first lines joins lines in place of `\`. So the rules read
//!   from the file's start, and past [`super::LINE_LOOKBACK`] a line gets the fallback's answer.

use super::pass::{Head, Lexer};
use super::{Answer, Settings};

/// The most heredocs one instruction's lines may open, and the most bytes of a heredoc's name:
/// past either, the rules cannot tell where the text ends.
const MAX_HEREDOCS: usize = 16;
const MAX_NAME: usize = 64;

/// The instructions that take heredocs.
const HEREDOC_INSTRUCTIONS: [&[u8]; 3] = [b"RUN", b"COPY", b"ADD"];

/// A heredoc opened, whose text has not ended.
struct Heredoc {
    name: Vec<u8>,
    /// Opened with `<<-`: TABs before its name's line do not count.
    strips: bool,
}

pub(super) struct Dockerfile {
    settings: Settings,
    /// Whether the lines so far are all parser directives.
    directives: bool,
    /// What joins a line to the next at its end: `\`, or a backtick.
    escape: u8,
    /// Whether the line here goes on with an instruction.
    goes_on: bool,
    /// The indentation of the last line the instruction went on over, if there was one.
    before: Option<usize>,
    /// Whether the instruction takes heredocs, and the quote open at the end of its lines so far.
    takes_heredocs: bool,
    quote: Option<u8>,
    /// The heredocs whose text is still to end, the first one's here unless a line goes on.
    heredocs: Vec<Heredoc>,
    /// The indentation of a heredoc's line before.
    text: usize,
    /// Whether a heredoc's end cannot be told.
    lost: bool,
}

impl Lexer for Dockerfile {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            directives: true,
            escape: b'\\',
            goes_on: false,
            before: None,
            takes_heredocs: false,
            quote: None,
            heredocs: Vec::new(),
            text: 0,
            lost: false,
        }
    }

    const HAS_ANCHORS: bool = false;

    fn is_anchor(_line: &[u8]) -> bool {
        false
    }

    fn is_inside(&self) -> bool {
        self.goes_on || self.in_heredoc()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let line = text
            .as_bytes()
            .strip_suffix(b"\r")
            .unwrap_or(text.as_bytes());
        if self.in_heredoc() {
            self.heredoc_line(line, indent);
            return;
        }
        let body = line.trim_ascii();
        if std::mem::take(&mut self.directives)
            && let Some((name, value)) = directive(body)
        {
            self.directives = true;
            if name.eq_ignore_ascii_case(b"escape") && matches!(value, b"\\" | b"`") {
                self.escape = value[0];
            }
            return;
        }
        // Neither ends an instruction that goes on.
        if body.is_empty() || body[0] == b'#' {
            return;
        }
        if self.goes_on {
            self.before = Some(indent);
        } else {
            self.before = None;
            self.quote = None;
            self.takes_heredocs = takes_heredocs(body);
        }
        self.goes_on = match body {
            [.., before, last] => *last == self.escape && *before != self.escape,
            [last] => *last == self.escape,
            [] => false,
        };
        if self.takes_heredocs {
            self.open_heredocs(&body[..body.len() - usize::from(self.goes_on)]);
        }
        self.text = 0;
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.lost {
            return None;
        }
        if self.in_heredoc() {
            return Some(if new {
                Answer::Column(self.text)
            } else {
                Answer::Keep
            });
        }
        if !self.goes_on {
            return Some(Answer::Column(0));
        }
        let level = self.settings.indent_size();
        let next = self.before.unwrap_or(level);
        Some(match head.first() {
            _ if new => Answer::Column(next),
            None => Answer::Column(next),
            Some(b'#') => Answer::Keep,
            Some(_) if head.is_flush() => Answer::Column(level),
            Some(_) => Answer::Keep,
        })
    }
}

impl Dockerfile {
    /// Whether the line here is a heredoc's: its text starts after the instruction's last line.
    fn in_heredoc(&self) -> bool {
        !self.goes_on && !self.heredocs.is_empty()
    }

    fn heredoc_line(&mut self, line: &[u8], indent: usize) {
        let Some(open) = self.heredocs.first() else {
            return;
        };
        let tabs = if open.strips {
            line.iter().take_while(|&&byte| byte == b'\t').count()
        } else {
            0
        };
        if line[tabs..] == open.name {
            self.heredocs.remove(0);
            self.text = 0;
        } else if !line.trim_ascii().is_empty() {
            self.text = indent;
        }
    }

    /// Notes the heredocs that `line`, one of an instruction's, opens: words such as `<<EOF`,
    /// `<<-"EOF"` or `3<<EOF`, outside quotes.
    fn open_heredocs(&mut self, line: &[u8]) {
        let mut at = 0;
        let mut starts_word = true;
        while let Some(&byte) = line.get(at) {
            if let Some(quote) = self.quote {
                at += 1 + usize::from(byte == b'\\' && quote == b'"');
                if byte == quote {
                    self.quote = None;
                }
                continue;
            }
            if starts_word && let Some((open, length)) = heredoc(&line[at..]) {
                if self.heredocs.len() == MAX_HEREDOCS || open.name.len() > MAX_NAME {
                    self.lost = true;
                    return;
                }
                self.heredocs.push(open);
                at += length;
                continue;
            }
            match byte {
                b'\'' | b'"' => self.quote = Some(byte),
                b'\\' => at += 1,
                _ => {}
            }
            starts_word = byte.is_ascii_whitespace();
            at += 1;
        }
    }
}

/// The heredoc that the word `text` starts with opens, and the word's length.
fn heredoc(text: &[u8]) -> Option<(Heredoc, usize)> {
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let rest = text[digits..].strip_prefix(b"<<")?;
    let strips = rest.first() == Some(&b'-');
    let word = &rest[usize::from(strips)..];
    let length = word
        .iter()
        .position(u8::is_ascii_whitespace)
        .unwrap_or(word.len());
    let word = &word[..length];
    let name = match word {
        [quote @ (b'\'' | b'"'), name @ .., last] if quote == last => name,
        _ => word,
    };
    let plain = !name.is_empty() && !name.iter().any(|byte| matches!(byte, b'<' | b'\'' | b'"'));
    plain.then(|| {
        let open = Heredoc {
            name: name.to_vec(),
            strips,
        };
        (open, digits + 2 + usize::from(strips) + length)
    })
}

/// Whether `body`, an instruction's first line, takes heredocs: `ONBUILD RUN` does as `RUN` does.
fn takes_heredocs(body: &[u8]) -> bool {
    let mut words = body
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    let mut word = words.next().unwrap_or_default();
    if word.eq_ignore_ascii_case(b"ONBUILD") {
        word = words.next().unwrap_or_default();
    }
    HEREDOC_INSTRUCTIONS
        .iter()
        .any(|name| word.eq_ignore_ascii_case(name))
}

/// The name and the value of the parser directive `body` is, as `# escape=` followed by a backtick.
fn directive(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = body.strip_prefix(b"#")?;
    let equals = rest.iter().position(|&byte| byte == b'=')?;
    let (name, value) = (rest[..equals].trim_ascii(), rest[equals + 1..].trim_ascii());
    let word = !name.is_empty() && name.iter().all(u8::is_ascii_alphanumeric);
    (word && !value.is_empty()).then_some((name, value))
}

#[cfg(test)]
mod tests;
