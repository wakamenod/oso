//! Reading one line of Dart (ADR 0343): the brackets it opens and closes, its strings with the
//! code in their `${…}`, its nested comments, and what each token leaves for the line after it.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward, so a line costs its
//! length; a level is ended once.
//!
//! - An operator between operands has a space before it: `int?`, `x!` and `async*` hold none.
//! - A `{` after an operand, a `)` or a statement's word opens a block; one after an operator, a
//!   `(`, a `,` or `<int>` opens a map or a set.

use super::super::pass::{MAX_DEPTH, is_word_byte};
use super::token::{Operator, operator, word_len};
use super::{Annotation, Binding, Dart, Inside, Kind, Last, Open, Quote};

/// The most bytes of closers before a constructor's `:` looked at, as the `}) ` of `}) :`, so
/// that a line of `:`s is not read again for each.
const MOST_CLOSERS: usize = 8;

/// Whether nothing but blanks or a comment follows `at` on `line`.
fn ends_line(line: &[u8], at: usize) -> bool {
    let rest = line.get(at..).unwrap_or_default().trim_ascii_start();
    rest.is_empty() || rest.starts_with(b"//")
}

impl Dart {
    /// Reads a line, `bytes` without its line break, indented to `indent`.
    pub(super) fn lex(&mut self, bytes: &[u8], indent: usize) {
        let lead = bytes
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        let mut at = 0;
        while at < bytes.len() {
            at = match self.inside {
                Inside::Comment { depth, column } => self.comment(bytes, at, depth, column),
                Inside::Str(quote) => self.string(bytes, at, quote),
                Inside::Code => {
                    let column = indent.saturating_add(at.saturating_sub(lead));
                    self.code(bytes, at, indent, column)
                }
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

    /// Reads a string's text on from `at`, as far as its end, a `${` in it or the line's end.
    fn string(&mut self, line: &[u8], mut at: usize, quote: Quote) -> usize {
        while let Some(&byte) = line.get(at) {
            match byte {
                b'\\' if !quote.raw => at += 2,
                b'$' if !quote.raw && line.get(at + 1) == Some(&b'{') => {
                    self.inside = Inside::Code;
                    self.push(Open::new(
                        Kind::Interpolation(quote),
                        self.column_here(),
                        self.levels.len(),
                    ));
                    return at + 2;
                }
                _ if byte == quote.byte => {
                    let closes = !quote.triple || line[at..].starts_with(&[byte; 3]);
                    if closes {
                        self.inside = Inside::Code;
                        return at + if quote.triple { 3 } else { 1 };
                    }
                    at += 1;
                }
                _ => at += 1,
            }
        }
        line.len()
    }

    /// Reads code from `at`, one token, at display column `column` of a line indented to
    /// `indent`.
    fn code(&mut self, line: &[u8], at: usize, indent: usize, column: usize) -> usize {
        let rest = &line[at..];
        let byte = rest[0];
        if matches!(byte, b' ' | b'\t' | b'\r') {
            return at + 1;
        }
        if rest.starts_with(b"//") || (at == 0 && rest.starts_with(b"#!")) {
            return line.len();
        }
        if rest.starts_with(b"/*") {
            self.inside = Inside::Comment { depth: 1, column };
            return at + 2;
        }
        let head = !self.started;
        if self.deeper == 0 {
            self.begin(rest, indent);
        }
        let spaced = head || matches!(line[at - 1], b' ' | b'\t');
        let raw = byte == b'r' && matches!(rest.get(1), Some(b'"' | b'\''));
        if raw || matches!(byte, b'"' | b'\'') {
            return at + self.open_string(rest, raw);
        }
        match byte {
            b'(' | b'[' | b'{' => {
                self.open_bracket(byte, spaced);
                return at + 1;
            }
            b')' | b']' | b'}' => {
                self.end_types();
                self.close_bracket(byte);
                return at + 1;
            }
            b'>' if self.top().is_some_and(|top| top.kind == Kind::Angle) => {
                self.close_bracket(byte);
                return at + 1;
            }
            b'<' if self.opens_types(line, at, spaced) => {
                self.push(Open::new(
                    Kind::Angle,
                    self.column_here(),
                    self.levels.len(),
                ));
                return at + 1;
            }
            _ => {}
        }
        if self.deeper > 0 {
            return at
                + if is_word_byte(byte) {
                    word_len(rest)
                } else {
                    1
                };
        }
        if is_word_byte(byte) || byte == b'$' {
            let len = word_len(rest);
            self.word(&rest[..len]);
            return at + len;
        }
        match byte {
            b';' => self.semicolon(),
            b',' => self.comma(),
            b'@' => self.annotation(),
            _ => match operator(rest) {
                Some((Operator::Colon, len)) => {
                    // Past the few closers its line starts with, or on one that starts otherwise.
                    let past = column.saturating_sub(indent);
                    let closers = past <= MOST_CLOSERS
                        && line[at - past..at]
                            .iter()
                            .all(|byte| b"]}) ".contains(byte));
                    self.colon(head, line[..at].trim_ascii_end(), closers.then_some(column));
                    return at + len;
                }
                Some((operator, len)) => {
                    self.operator(operator, head, spaced);
                    return at + len;
                }
                None => self.set_last(Last::Operand),
            },
        }
        at + 1
    }

    /// Before a token: the first of its line starts or goes on with a statement there, and one
    /// after a bracket or a statement's end starts one on the same line.
    fn begin(&mut self, rest: &[u8], indent: usize) {
        if !self.started {
            self.started = true;
            let join = self.join(rest);
            self.apply(join, indent);
            return;
        }
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if top.last == Last::Opener {
            top.split = false;
        }
        if top.is_between() {
            top.start();
            self.levels.truncate(top.levels);
        }
    }

    fn set_last(&mut self, last: Last) {
        if let Some(top) = self.open.last_mut() {
            top.last = last;
            top.tokens = top.tokens.saturating_add(1);
        }
    }

    /// Opens the string `rest` starts with, `raw` or not, and returns how long its opener is.
    fn open_string(&mut self, rest: &[u8], raw: bool) -> usize {
        let prefix = usize::from(raw);
        let byte = rest[prefix];
        let triple = rest[prefix..].starts_with(&[byte; 3]);
        self.inside = Inside::Str(Quote { byte, raw, triple });
        if let Some(top) = self.open.last_mut() {
            top.string |= top.tokens == 0;
            top.annotation = Annotation::None;
        }
        self.set_last(Last::Str);
        prefix + if triple { 3 } else { 1 }
    }

    fn push(&mut self, open: Open) {
        if self.deeper > 0 || self.open.len() > MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
        } else {
            self.open.push(open);
        }
    }

    /// Whether the `<` at `at` opens types, and is no operator.
    fn opens_types(&self, line: &[u8], at: usize, spaced: bool) -> bool {
        let compares = spaced && self.top().is_some_and(|top| top.last == Last::Operand);
        let spaced_after = matches!(line.get(at + 1), Some(b' ' | b'\t'));
        !compares
            && !matches!(line.get(at + 1), Some(b'=' | b'<'))
            && (!spaced_after || ends_line(line, at + 1))
    }

    /// Ends the types left open before a `;` or another bracket's closer: their `<` compared.
    fn end_types(&mut self) {
        while self.deeper == 0
            && let Some(top) = self.open.last()
            && top.kind == Kind::Angle
        {
            self.levels.truncate(top.levels);
            self.open.pop();
        }
    }

    fn open_bracket(&mut self, byte: u8, spaced: bool) {
        let here = self.column_here();
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let mut open = Open::new(Kind::Bracket, here, self.levels.len());
        // A split parameter list's optional ones.
        if byte != b'(' && top.kind == Kind::Paren && top.split && top.last == Last::Comma {
            open.indent = top.indent;
        }
        match byte {
            b'(' => {
                open.kind = Kind::Paren;
                open.closes = top.header.take();
                open.call = !spaced && matches!(top.last, Last::Operand | Last::AngleEnd);
                top.annotation = match top.annotation {
                    Annotation::Name if !spaced => Annotation::Arguments,
                    _ => Annotation::None,
                };
            }
            b'{' => {
                open.kind = brace_kind(top, spaced);
                open.switch = top.last == Last::SwitchHeader;
                let ends = top.values || (open.switch && top.switches);
                open.closes = ends.then_some(Last::BlockEnd);
                if open.kind == Kind::Block || top.values {
                    // A body goes with its head, whatever clauses or initializers came before.
                    let bare = self.levels[top.levels..]
                        .iter()
                        .all(|level| level.binding == Binding::Bare);
                    if bare || top.heading {
                        open.indent = top.statement;
                        self.levels.truncate(top.levels);
                        open.levels = self.levels.len();
                    }
                }
                top.annotation = Annotation::None;
            }
            _ => top.annotation = Annotation::None,
        }
        open.statement = open.indent;
        open.condition = open.indent;
        self.push(open);
    }

    /// Closes the innermost bracket, or one counted past the depth kept. A closer with no
    /// bracket open only ends what is at hand.
    fn close_bracket(&mut self, byte: u8) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self.open.len() <= 1 {
            self.set_last(if byte == b'}' {
                Last::BlockEnd
            } else {
                Last::Operand
            });
            return;
        }
        let Some(open) = self.open.pop() else {
            return;
        };
        self.levels.truncate(open.levels);
        let last = match (open.kind, open.closes) {
            (Kind::Interpolation(quote), _) => {
                self.inside = Inside::Str(quote);
                return;
            }
            (_, Some(last)) => last,
            (Kind::Block, _) => Last::BlockEnd,
            (Kind::Angle, _) => Last::AngleEnd,
            _ => Last::Operand,
        };
        self.set_last(last);
    }

    fn word(&mut self, word: &[u8]) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.annotation = match top.annotation {
            Annotation::Dot => Annotation::Name,
            _ => Annotation::None,
        };
        let first = top.tokens == 0;
        // A name after a `.`, or a word another such as `return` may come before.
        let after = top.last;
        let last = match word {
            b"if" | b"for" | b"while" => {
                if word == b"if" {
                    top.condition = top.statement;
                }
                top.header = Some(Last::Header);
                Last::Prefix
            }
            b"else" | b"do" => Last::Header,
            b"switch" => {
                top.header = Some(Last::SwitchHeader);
                top.switches = first;
                Last::Prefix
            }
            b"case" | b"default" if first && top.switch => {
                top.label = true;
                top.kind = Kind::Block;
                Last::Prefix
            }
            b"enum" if first => {
                top.values = true;
                Last::Operand
            }
            b"extends" | b"implements" | b"with" | b"on" | b"show" | b"hide"
                if after != Last::Prefix && !first =>
            {
                top.heading = true;
                Last::ClauseWord
            }
            b"return" | b"throw" | b"await" | b"yield" | b"case" | b"when" | b"in" | b"is"
            | b"as" | b"const" | b"var" | b"final" => Last::Prefix,
            _ => Last::Operand,
        };
        self.set_last(last);
    }

    fn semicolon(&mut self) {
        self.end_types();
        if let Some(top) = self.open.last_mut() {
            // An enum's members come after its values.
            if top.kind == Kind::Elements {
                top.kind = Kind::Block;
            }
            top.annotation = Annotation::None;
        }
        self.set_last(Last::Semicolon);
    }

    fn comma(&mut self) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.annotation = Annotation::None;
        top.conditions = 0;
        top.strings |= top.string;
        if !top.has_elements() {
            self.end_tighter(Binding::List);
        }
        self.set_last(Last::Comma);
    }

    fn annotation(&mut self) {
        if let Some(top) = self.open.last_mut()
            && (top.tokens == 0 || top.annotation != Annotation::None)
        {
            top.annotation = Annotation::Dot;
        }
        self.set_last(Last::Prefix);
    }

    /// A `:`, after `before` on its line: a conditional's, a label's, a constructor's, or a
    /// name's or key's. `column` is its own, if only closers come before it.
    fn colon(&mut self, head: bool, before: &[u8], column: Option<usize>) {
        if head {
            // What follows sits past the `:`, on its line or on the next.
            let past = self.levels_here().last().map(|level| level.binding);
            return self.set_last(past.map_or(Last::Prefix, Last::Operator));
        }
        let continuation = self.continuation();
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if top.conditions > 0 {
            top.conditions -= 1;
            return self.set_last(Last::Prefix);
        }
        if self.close_conditional() {
            return self.set_last(Last::Prefix);
        }
        let Some(top) = self.open.last_mut() else {
            return;
        };
        if top.label {
            top.cases = true;
            return self.set_last(Last::LabelEnd);
        }
        if !top.has_elements() {
            if before.ends_with(b")") {
                top.heading = true;
                let first = column.map_or_else(
                    || top.statement.saturating_add(continuation),
                    |column| column.saturating_add(2),
                );
                self.initializers_at(first);
                return self.set_last(Last::Prefix);
            }
            if top.tokens == 1 {
                return self.set_last(Last::LabelEnd);
            }
        }
        self.end_tighter(Binding::Value);
        self.set_last(Last::Assign);
    }

    fn operator(&mut self, operator: Operator, head: bool, spaced: bool) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let operand = matches!(
            top.last,
            Last::Operand | Last::Str | Last::AngleEnd | Last::BlockEnd
        );
        top.annotation = match (operator, top.annotation) {
            (Operator::Dot, Annotation::Name) => Annotation::Dot,
            _ => Annotation::None,
        };
        let last = match operator {
            Operator::Binary(binding) if head => Last::Operator(binding),
            Operator::Binary(binding) if spaced && operand => {
                self.end_tighter(binding);
                Last::Operator(binding)
            }
            Operator::Question if head => Last::Operator(Binding::Branch),
            Operator::Question if spaced && operand => {
                top.conditions = top.conditions.saturating_add(1);
                self.end_tighter(Binding::Branch);
                Last::Prefix
            }
            // `int?`, `async*`, `x!`: what they follow goes on.
            Operator::Binary(_) | Operator::Question | Operator::Prefix if !spaced && operand => {
                return;
            }
            Operator::Assign => {
                self.end_assigned();
                Last::Assign
            }
            Operator::Arrow if top.switch && top.kind == Kind::Elements && !top.arrow => {
                top.arrow = true;
                self.levels.truncate(top.levels);
                Last::CaseArrow
            }
            Operator::Arrow => {
                self.end_tighter(Binding::Value);
                Last::Assign
            }
            _ => Last::Prefix,
        };
        self.set_last(last);
    }

    /// An `=`: it ends what it assigns to, but not the cascade it is a section of.
    fn end_assigned(&mut self) {
        self.end_tighter(self.assigned());
    }
}

/// What a `{` in `top` opens, `spaced` from what is before it.
fn brace_kind(top: &Open, spaced: bool) -> Kind {
    let statements = !top.has_elements();
    let block = match top.last {
        Last::SwitchHeader => false,
        Last::Operand => !top.values,
        Last::AngleEnd => spaced && !top.values,
        Last::Str
        | Last::Header
        | Last::Opener
        | Last::LineStart
        | Last::Semicolon
        | Last::BlockEnd
        | Last::LabelEnd => statements,
        _ => false,
    };
    if block { Kind::Block } else { Kind::Elements }
}
