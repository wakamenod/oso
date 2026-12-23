//! Reading one line of Swift (ADR 0346): the brackets it opens and closes, its strings with the
//! code in their `\(…)`, its regular expressions and nested comments, and what each token leaves
//! for the line after it.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward, but for a `/` looked at
//! for the one that closes it, at most once on a line in vain.
//!
//! As the language has it, an operator stands between operands when it has a blank on both sides
//! or on neither, so one at a line's end goes on with the next line only after a blank: `Int?`
//! and `x!` end theirs.

use super::super::pass::{Columns, MAX_DEPTH, is_word_byte};
use super::{
    Inside, Join, Kind, Last, Open, Quote, Swift, is_directive, operator_len, starts_with_operator,
};

/// A line as it is read.
struct Text<'a> {
    bytes: &'a [u8],
    columns: Columns<'a>,
    indent: usize,
    /// Whether a `/` was looked at whose other one did not come: no later one closes either.
    no_regex: bool,
}

fn is_blank(byte: Option<&u8>) -> bool {
    matches!(byte, None | Some(b' ' | b'\t' | b'\r'))
}

/// How many `#`s `text` starts with.
fn hashes(text: &[u8]) -> usize {
    text.iter().take_while(|&&byte| byte == b'#').count()
}

/// Whether nothing but blanks or a comment follows `at` on `line`.
fn ends_line(line: &[u8], at: usize) -> bool {
    let rest = line.get(at..).unwrap_or_default();
    let blanks = rest.iter().take_while(|byte| is_blank(Some(byte))).count();
    let rest = &rest[blanks..];
    rest.is_empty() || rest.starts_with(b"//")
}

/// How long the regular expression `rest` starts with is, both `/`s included, if it closes on
/// the line.
fn regex_len(rest: &[u8]) -> Option<usize> {
    let mut at = 1;
    let mut class = false;
    loop {
        match rest.get(at)? {
            b'\\' => at += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return Some(at + 1),
            _ => {}
        }
        at += 1;
    }
}

impl Swift {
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
            no_regex: false,
        };
        let mut at = lead;
        while at < bytes.len() {
            at = match self.inside {
                Inside::Comment { depth, column } => self.comment(bytes, at, depth, column),
                Inside::Str(quote) => self.string(&line, at, quote),
                Inside::Regex(hashes) => self.regex(bytes, at, hashes),
                Inside::Code => self.code(&mut line, at),
            };
        }
        // A string of one line that does not close ends with it.
        if matches!(self.inside, Inside::Str(quote) if !quote.triple) {
            self.inside = Inside::Code;
        }
    }

    /// Reads a block comment `depth` deep on from `at`, as far as its end or the line's.
    fn comment(&mut self, line: &[u8], mut at: usize, mut depth: u32, column: usize) -> usize {
        while let Some(pair) = line.get(at..at + 2) {
            match pair {
                b"/*" => depth = depth.saturating_add(1),
                b"*/" => depth -= 1,
                _ => {
                    at += 1;
                    continue;
                }
            }
            at += 2;
            if depth == 0 {
                self.inside = Inside::Code;
                return at;
            }
        }
        self.inside = Inside::Comment { depth, column };
        line.len()
    }

    /// Reads a string's text on from `at`, as far as its end, a `\(` in it or the line's end.
    fn string(&mut self, line: &Text<'_>, mut at: usize, quote: Quote) -> usize {
        let bytes = line.bytes;
        while let Some(&byte) = bytes.get(at) {
            let after = bytes.get(at + 1..).unwrap_or_default();
            if byte == b'\\' && hashes(after) >= quote.hashes {
                at += 1 + quote.hashes;
                if bytes.get(at) == Some(&b'(') {
                    self.inside = Inside::Code;
                    self.push(Open::new(Kind::Interpolation(quote), self.opens_at));
                    return at + 1;
                }
                at += 1;
            } else if byte == b'"' && (!quote.triple || after.starts_with(b"\"\"")) {
                at += if quote.triple { 3 } else { 1 };
                if hashes(&bytes[at..]) >= quote.hashes {
                    self.inside = Inside::Code;
                    // One that goes on from a line before closes as a bracket does.
                    if quote.triple
                        && bytes[..at - 3].trim_ascii().is_empty()
                        && let Some(top) = self.open.last_mut()
                    {
                        top.chain = Some(line.indent);
                    }
                    return at + quote.hashes;
                }
            } else {
                at += 1;
            }
        }
        bytes.len()
    }

    /// Reads a `#/…/#` of several lines on from `at`.
    fn regex(&mut self, line: &[u8], mut at: usize, count: usize) -> usize {
        while let Some(&byte) = line.get(at) {
            at += 1;
            match byte {
                b'\\' => at += 1,
                b'/' if hashes(&line[at..]) >= count => {
                    self.inside = Inside::Code;
                    return at + count;
                }
                _ => {}
            }
        }
        line.len()
    }

    /// Reads code from `at`, one token.
    fn code(&mut self, line: &mut Text<'_>, at: usize) -> usize {
        let bytes = line.bytes;
        let rest = &bytes[at..];
        let byte = rest[0];
        if is_blank(Some(&byte)) {
            return at + 1;
        }
        if rest.starts_with(b"//") || (at == 0 && rest.starts_with(b"#!")) {
            return bytes.len();
        }
        if rest.starts_with(b"/*") {
            let column = line.columns.at(at);
            self.inside = Inside::Comment { depth: 1, column };
            return at + 2;
        }
        let head = !self.started;
        if head && is_directive(rest) {
            return bytes.len();
        }
        if self.deeper == 0 {
            self.begin(line, at);
        }
        if let Some(len) = self.literal(line, at, head) {
            return at + len;
        }
        match byte {
            b'(' | b'[' | b'{' => {
                self.open_bracket(byte);
                return at + 1;
            }
            b')' | b']' | b'}' => {
                self.end_types();
                self.close_bracket(head, line.indent);
                return at + 1;
            }
            _ => {}
        }
        if byte == b'#' {
            // All of them at once, so that a line of them is counted once.
            if self.deeper == 0 {
                self.set_last(Last::Dot);
            }
            return at + hashes(rest);
        }
        if self.deeper > 0 {
            return at + word_len(rest).max(1);
        }
        if is_word_byte(byte) || byte == b'$' {
            let len = word_len(rest);
            self.word(&rest[..len], &rest[len..], head, line.indent);
            return at + len;
        }
        match byte {
            b'`' => {
                let name = rest[1..].iter().position(|&byte| byte == b'`');
                self.set_last(Last::Operand);
                return at + name.map_or(1, |len| len + 2);
            }
            b',' => self.comma(),
            b';' => {
                self.end_types();
                self.set_last(Last::Start);
            }
            b':' => self.colon(),
            b'.' if !rest.starts_with(b"..") => self.set_last(Last::Dot),
            b'@' | b'\\' => self.set_last(Last::Dot),
            _ => return at + self.operator(bytes, at, head),
        }
        at + 1
    }

    /// Opens the string at `at`, or reads the regular expression there: how long its opener, or
    /// all of it, is; or none.
    fn literal(&mut self, line: &mut Text<'_>, at: usize, head: bool) -> Option<usize> {
        let rest = &line.bytes[at..];
        let count = hashes(rest);
        match rest.get(count)? {
            b'"' => {
                let triple = rest[count..].starts_with(b"\"\"\"");
                self.inside = Inside::Str(Quote {
                    hashes: count,
                    triple,
                });
                if !head {
                    self.text_at = line.indent.saturating_add(self.settings.indent_size());
                }
                self.set_last(Last::Operand);
                Some(count + if triple { 3 } else { 1 })
            }
            b'/' if count > 0 => {
                self.inside = Inside::Regex(count);
                self.set_last(Last::Operand);
                Some(count + 1)
            }
            b'/' if !line.no_regex && !is_blank(rest.get(1)) => {
                let operand = self.open.last().is_some_and(|top| {
                    top.last == Last::Operand && !(at > 0 && is_blank(line.bytes.get(at - 1)))
                });
                if operand {
                    return None;
                }
                let len = regex_len(rest);
                line.no_regex = len.is_none();
                let len = len?;
                self.set_last(Last::Operand);
                Some(len)
            }
            _ => None,
        }
    }

    /// Before a token: the first of its line starts or goes on with a statement there, and one
    /// after a bracket or a statement's end starts one on the same line.
    fn begin(&mut self, line: &mut Text<'_>, at: usize) {
        let rest = &line.bytes[at..];
        let indent = line.indent;
        if self.started {
            let opens_at = self.opens_at;
            let Some(top) = self.open.last_mut() else {
                return;
            };
            if top.last == Last::Start {
                let closes = matches!(rest[0], b')' | b']' | b'}');
                let elements = matches!(top.kind, Kind::Paren | Kind::Bracket);
                if elements && !closes && top.opened {
                    top.first = Some(line.columns.at(at));
                }
                let label = top.is_label(rest);
                top.start(opens_at, label);
            }
            return;
        }
        self.started = true;
        let Some(top) = self.open.last() else {
            return;
        };
        let join = self.join(top, rest);
        let past = indent.saturating_add(self.settings.indent_size());
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.opened = false;
        match join {
            Join::Start => {
                let label = top.is_label(rest);
                top.start(indent, label);
            }
            Join::Chain => {
                top.chain = Some(indent);
                top.chained = true;
            }
            Join::In => {
                if top.last == Last::Part {
                    top.part = Some(indent);
                } else if starts_with_operator(rest) {
                    top.chain = Some(past);
                }
            }
            Join::Close | Join::With => {}
        }
    }

    fn set_last(&mut self, last: Last) {
        if let Some(top) = self.open.last_mut() {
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
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let mut open = Open::new(Kind::Bracket, self.opens_at);
        match byte {
            b'(' => open.kind = Kind::Paren,
            b'{' => {
                open.kind = Kind::Brace;
                if top.header {
                    open.indent = top.statement;
                }
                open.switch = top.switches;
                top.header = false;
                top.switches = false;
            }
            _ => {}
        }
        open.statement = open.indent;
        self.push(open);
    }

    /// Ends the types left open before a `;` or another bracket's closer: their `<` compared.
    fn end_types(&mut self) {
        while self.deeper == 0
            && self
                .open
                .last()
                .is_some_and(|open| open.kind == Kind::Angle)
        {
            self.open.pop();
        }
    }

    /// Closes the innermost bracket, `head` if first on its line, indented to `indent`, or one
    /// counted past the depth kept. A closer with no bracket open only ends what is at hand.
    fn close_bracket(&mut self, head: bool, indent: usize) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self.open.len() > 1
            && let Some(open) = self.open.pop()
        {
            if let Kind::Interpolation(quote) = open.kind {
                self.inside = Inside::Str(quote);
                return;
            }
            self.opens_at = self.opens_at.min(open.indent);
        }
        if let Some(top) = self.open.last_mut() {
            top.last = Last::Operand;
            if head {
                top.chain = Some(indent);
            }
        }
    }

    /// A word, `after` it on its line, `head` if first on it.
    fn word(&mut self, word: &[u8], after: &[u8], head: bool, indent: usize) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let blanks = after.iter().take_while(|byte| is_blank(Some(byte))).count();
        let label = after.get(blanks) == Some(&b':') && word != b"default";
        if top.last == Last::Dot || label {
            top.last = Last::Operand;
            return;
        }
        top.last = match word {
            b"if" | b"switch" | b"for" | b"while" | b"guard" => {
                // One that is a value on its own line is laid out from there.
                if head {
                    top.statement = indent;
                    top.part = None;
                    top.chain = None;
                }
                top.header = true;
                top.switches = word == b"switch";
                match word {
                    b"if" | b"guard" | b"while" => Last::Part,
                    _ => Last::GoesOn,
                }
            }
            b"func" | b"class" | b"struct" | b"enum" | b"protocol" | b"extension" => {
                top.header = true;
                Last::GoesOn
            }
            b"actor" if is_blank(after.first()) => {
                top.header = true;
                Last::Operand
            }
            b"else" | b"do" | b"catch" | b"repeat" | b"defer" | b"init" | b"deinit"
            | b"subscript" => {
                top.header = true;
                Last::Operand
            }
            // A closure's, after its parameters.
            b"in" if top.kind == Kind::Brace && !top.header => Last::Start,
            b"return" => Last::Return,
            b"operator" => Last::OperatorWord,
            b"in" | b"throw" | b"try" | b"await" | b"where" | b"as" | b"is" | b"case" | b"let"
            | b"var" => Last::GoesOn,
            _ => Last::Operand,
        };
    }

    fn comma(&mut self) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.opened = false;
        top.last = if top.has_statements() {
            top.part = None;
            top.chain = None;
            top.chained = false;
            Last::Part
        } else {
            Last::Start
        };
    }

    /// A `:`: a label's end, or before a type, a value or an argument.
    fn colon(&mut self) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.last = if std::mem::take(&mut top.label) {
            Last::Start
        } else {
            Last::GoesOn
        };
    }

    /// An operator at `at`, or a byte of no token: how long it is.
    fn operator(&mut self, bytes: &[u8], at: usize, head: bool) -> usize {
        let rest = &bytes[at..];
        let len = operator_len(rest);
        let spaced = head || is_blank(bytes.get(at - 1));
        let Some(top) = self.open.last_mut() else {
            return len.max(1);
        };
        if len == 0 {
            top.last = Last::Operand;
            return 1;
        }
        if rest[0] == b'>' && top.kind == Kind::Angle {
            self.close_bracket(head, self.last_indent);
            return 1;
        }
        if rest[0] == b'<' && len == 1 && !spaced && ends_line(bytes, at + 1) {
            self.push(Open::new(Kind::Angle, self.opens_at));
            return 1;
        }
        // One after an operand with no blank before it and one after, or nothing, is its own.
        let postfix = !spaced && is_blank(bytes.get(at + len));
        top.last = if postfix || top.last == Last::OperatorWord {
            Last::Operand
        } else {
            Last::GoesOn
        };
        len
    }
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
