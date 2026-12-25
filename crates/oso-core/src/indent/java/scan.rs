//! Reading one line of Java (ADR 0356): the brackets it opens and closes, its strings, text
//! blocks and comments, and what each token leaves for the line after it.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward.

use super::super::pass::{Columns, MAX_DEPTH, is_word_byte, starts_with_word};
use super::{After, Inside, Java, Join, Kind, Last, Next, Open};

/// A line as it is read.
struct Text<'a> {
    bytes: &'a [u8],
    columns: Columns<'a>,
    indent: usize,
}

/// Where the string or character opened before `at` by `quote` ends: past its closing quote, or
/// at the line's end.
fn string_end(line: &[u8], mut at: usize, quote: u8) -> usize {
    while let Some(&byte) = line.get(at) {
        at += 1;
        match byte {
            b'\\' => at += 1,
            _ if byte == quote => break,
            _ => {}
        }
    }
    at.min(line.len())
}

/// How long the word or number `rest` starts with is: a number with its fraction.
fn word_len(rest: &[u8]) -> usize {
    let word = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|&&byte| is_word_byte(byte) || byte == b'$')
            .count()
    };
    let len = word(0);
    let digit = |at: usize| rest.get(at).is_some_and(u8::is_ascii_digit);
    if digit(0) && rest.get(len) == Some(&b'.') && digit(len + 1) {
        return len + 1 + word(len + 1);
    }
    len
}

impl Java {
    /// Reads a line, `text` without its line break, indented to `indent`.
    pub(super) fn lex(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        let lead = bytes
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        let mut line = Text {
            bytes,
            columns: Columns::new(text, lead, indent, self.settings.tab_width()),
            indent,
        };
        let mut at = lead;
        while at < bytes.len() {
            at = match self.inside {
                Inside::Comment { .. } => self.comment(bytes, at),
                Inside::Text { opens_at } => self.text_block(bytes, at, opens_at),
                Inside::Code => self.code(&mut line, at),
            };
        }
    }

    /// Reads a block comment on from `at`, as far as its end or the line's.
    fn comment(&mut self, line: &[u8], at: usize) -> usize {
        match line[at..].windows(2).position(|pair| pair == b"*/") {
            Some(end) => {
                self.inside = Inside::Code;
                at + end + 2
            }
            None => line.len(),
        }
    }

    /// Reads a text block on from `at`, as far as its end or the line's.
    fn text_block(&mut self, line: &[u8], mut at: usize, opens_at: usize) -> usize {
        while let Some(&byte) = line.get(at) {
            match byte {
                b'\\' => at += 2,
                b'"' if line[at..].starts_with(b"\"\"\"") => {
                    self.inside = Inside::Code;
                    self.opens_at = opens_at;
                    return at + 3;
                }
                _ => at += 1,
            }
        }
        line.len()
    }

    /// Reads code from `at`, one token.
    fn code(&mut self, line: &mut Text<'_>, at: usize) -> usize {
        let bytes = line.bytes;
        let rest = &bytes[at..];
        let byte = rest[0];
        if matches!(byte, b' ' | b'\t' | b'\r') {
            return at + 1;
        }
        if rest.starts_with(b"//") {
            return bytes.len();
        }
        if rest.starts_with(b"/*") {
            let column = line.columns.at(at);
            self.inside = Inside::Comment { column };
            return at + 2;
        }
        if self.deeper == 0 {
            self.begin(rest, line.indent);
        }
        match byte {
            b'"' if rest.starts_with(b"\"\"\"") => {
                self.inside = Inside::Text {
                    opens_at: self.opens_at,
                };
                self.text_at = self.levels(line.indent, 2);
                self.set_last(Last::Operand);
                return at + 3;
            }
            b'"' | b'\'' => {
                self.set_last(Last::Operand);
                return string_end(bytes, at + 1, byte);
            }
            b'(' | b'[' | b'{' => {
                self.open_bracket(byte);
                return at + 1;
            }
            b')' | b']' | b'}' => {
                self.close_bracket();
                return at + 1;
            }
            _ => {}
        }
        if is_word_byte(byte) || byte == b'$' {
            // The only word with a `-` in it.
            let len = if starts_with_word(rest, b"non-sealed") {
                b"non-sealed".len()
            } else {
                word_len(rest)
            };
            if self.deeper == 0 {
                self.word(&rest[..len]);
            }
            return at + len;
        }
        if self.deeper > 0 {
            return at + 1;
        }
        if rest.starts_with(b"->") {
            self.arrow();
            return at + 2;
        }
        if rest.starts_with(b"::") {
            self.set_last(Last::GoesOn);
            return at + 2;
        }
        self.punctuation(byte);
        at + 1
    }

    /// Before a token, the first of `rest`: the first of its line starts or goes on with a
    /// statement there, and one after a statement's end or a header starts one on the same line.
    fn begin(&mut self, rest: &[u8], indent: usize) {
        let depth = self.open.len();
        let opens_at = self.opens_at;
        let head = !std::mem::replace(&mut self.started, true);
        let Some(top) = self.open.last() else {
            return;
        };
        let (last, label) = (top.last, top.is_label(rest));
        let block = rest[0] == b'{';
        let join = match last {
            _ if head => self.join(top, rest),
            _ if matches!(rest[0], b'}' | b')' | b']') => return,
            Last::BlockEnd if matches!(rest[0], b';' | b',') => return,
            Last::Header if block => return,
            Last::Start | Last::BlockEnd => match self.owner() {
                Some(column) if starts_with_word(rest, b"else") => Join::Else(column),
                _ => Join::Start,
            },
            Last::Header => Join::Body,
            _ => return,
        };
        let from = if head { indent } else { opens_at };
        match join {
            // The statement before ended, and no `else` came: none can any more.
            Join::Start => {
                while self.ifs.last().is_some_and(|&(at, _)| at >= depth) {
                    self.ifs.pop();
                }
            }
            Join::Else(_) => {
                self.ifs.pop();
            }
            Join::Body => {}
            Join::Close | Join::With | Join::In => return,
        }
        if let Some(top) = self.open.last_mut() {
            top.start(from, label);
        }
    }

    fn set_last(&mut self, last: Last) {
        if self.deeper == 0
            && let Some(top) = self.open.last_mut()
        {
            top.last = last;
        }
    }

    fn push(&mut self, open: Open) {
        if self.deeper > 0 || self.open.len() > MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
        } else {
            self.open.push(open);
        }
    }

    fn open_bracket(&mut self, byte: u8) {
        let opens_at = self.opens_at;
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let next = top.next;
        let open = match byte {
            b'(' => {
                if next == Next::Control {
                    top.next = Next::Nothing;
                }
                let after = match top.last {
                    Last::Annotation => After::Annotation,
                    _ if next == Next::Control => After::Header,
                    _ => After::Operand,
                };
                Open::new(Kind::Paren, opens_at, after)
            }
            b'[' => Open::new(Kind::Bracket, opens_at, After::Square),
            _ => {
                top.next = Next::Nothing;
                let own = top.has_statements() && !top.value;
                let elements = match top.last {
                    Last::Default => true,
                    Last::GoesOn | Last::Square => !own,
                    Last::Start => !top.has_statements(),
                    _ => false,
                };
                if elements {
                    Open::new(Kind::Array, opens_at, After::Operand)
                } else {
                    let (indent, after) = if own {
                        (top.statement, After::BlockEnd)
                    } else {
                        (opens_at, After::Operand)
                    };
                    let mut open = Open::new(Kind::Block, indent, after);
                    match next {
                        Next::Switch => open.switch = true,
                        Next::Enum => open.kind = Kind::Constants,
                        Next::Nothing | Next::Control => {}
                    }
                    open
                }
            }
        };
        self.push(open);
    }

    /// Closes the innermost bracket, or one counted past the depth kept. One with no bracket open, as
    /// an anchor's `}` or `})`, ends a block or an annotation before the text read.
    fn close_bracket(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let mut last = Last::BlockEnd;
        if self.open.len() > 1
            && let Some(open) = self.open.pop()
        {
            self.opens_at = self.opens_at.min(open.indent);
            last = match open.after {
                After::Operand => Last::Operand,
                After::Square => Last::Square,
                After::Annotation => Last::Annotation,
                After::Header => Last::Header,
                After::BlockEnd => Last::BlockEnd,
            };
        }
        let depth = self.open.len();
        while self.ifs.last().is_some_and(|&(at, _)| at > depth) {
            self.ifs.pop();
        }
        self.set_last(last);
    }

    fn word(&mut self, word: &[u8]) {
        let depth = self.open.len();
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if top.last == Last::At {
            top.last = if word == b"interface" {
                Last::Operand
            } else {
                Last::Annotation
            };
            return;
        }
        let first = top.last == Last::Start && top.has_statements();
        top.last = match word {
            b"if" | b"for" | b"while" => {
                if word == b"if" && self.ifs.len() < MAX_DEPTH {
                    self.ifs.push((depth, top.statement));
                }
                top.next = Next::Control;
                Last::Operand
            }
            b"else" | b"do" => Last::Header,
            b"switch" => {
                top.next = Next::Switch;
                Last::Operand
            }
            b"enum" => {
                top.next = Next::Enum;
                Last::Operand
            }
            b"return" | b"throw" | b"new" => {
                top.value = true;
                Last::GoesOn
            }
            b"default" if !top.label => Last::Default,
            _ if first && !top.label => Last::First,
            _ => Last::Operand,
        };
    }

    /// A `->`: a `case`'s, or a lambda's.
    fn arrow(&mut self) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if std::mem::take(&mut top.label) {
            top.arrows = true;
            top.last = Last::Header;
        } else {
            top.value = true;
            top.last = Last::Arrow;
        }
    }

    fn punctuation(&mut self, byte: u8) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.last = match byte {
            b';' => {
                if top.kind == Kind::Constants {
                    top.kind = Kind::Block;
                }
                Last::Start
            }
            b',' if !top.has_statements() => Last::Start,
            b':' if std::mem::take(&mut top.label) || top.last == Last::First => Last::Start,
            b'@' => Last::At,
            b'.' if top.last == Last::Annotation => Last::At,
            b'=' => {
                top.value = true;
                Last::GoesOn
            }
            _ => Last::GoesOn,
        };
    }
}
