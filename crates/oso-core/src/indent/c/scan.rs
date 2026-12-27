//! Reading one line of C or C++ (ADR 0215): its strings, characters, numbers, comments and raw
//! strings, the brackets it opens and closes, the statements it starts and ends, and the
//! heads of statements (`if`, `else`, `do` and their kin) whose bodies may have no braces.
//!
//! Must not depend on: `buffer`; it reads one line's text.

mod literals;

use super::line::{is_access_label, is_case_label, is_goto_label};
use super::objc::{Parts, is_message};
use super::{C, Decl, Header, Inside, Kind, Owner, Statement, Token};
use crate::indent::pass::{Columns, MAX_DEPTH, is_word_byte};
use literals::{comment_at, ends_with_backslash, open_comment};

/// U+3000 IDEOGRAPHIC SPACE, in UTF-8.
const IDEOGRAPHIC_SPACE: &[u8] = "\u{3000}".as_bytes();

/// The length of the operator `rest` starts with, read as one token: `<<=`, `->`, `+=` and
/// their kin, or a byte.
fn operator_len(rest: &[u8]) -> usize {
    let get = |at: usize| rest.get(at).copied().unwrap_or(0);
    match (get(0), get(1), get(2)) {
        (b'<', b'<', b'=') | (b'>', b'>', b'=') | (b'<', b'=', b'>') | (b'.', b'.', b'.') => 3,
        (b'-', b'>', b'*') => 3,
        (b':', b':', _) | (b'-', b'>', _) | (b'<', b'<', _) | (b'>', b'>', _) | (b'.', b'*', _) => {
            2
        }
        (b'&', b'&', _) | (b'|', b'|', _) | (b'+', b'+', _) | (b'-', b'-', _) => 2,
        (
            b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^',
            b'=',
            _,
        ) => 2,
        _ => usize::from(!rest.is_empty()),
    }
}

/// Whether the operator `token` assigns: `=`, or one that ends with `=` and does not compare.
fn assigns(token: &[u8]) -> bool {
    token.ends_with(b"=") && !matches!(token, b"==" | b"!=" | b"<=" | b">=")
}

/// The state of one line's reading.
pub(super) struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
    columns: Columns<'a>,
    /// The line's indentation as the command gives it.
    indent: usize,
    /// No token read yet on the line.
    first: bool,
    /// The column of a label the line starts with, where a statement after it starts.
    label: Option<usize>,
    /// Reading a label, up to its `:`.
    in_label: bool,
    /// The word before was `template`, so a `<` opens its parameters.
    template: bool,
    /// The token before was a `}` that closed the body of a statement starting at this
    /// column, which a `catch` after it goes on with.
    closed: Option<usize>,
    /// The word before was `operator`, so the operator after it names a function.
    operator: bool,
    /// The column of a `/* */` comment the line starts with, where its first token counts
    /// as starting.
    lead: Option<usize>,
    /// An `@` is right before, in Objective-C.
    pub(super) boxed: bool,
}

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    fn word_end(&self, from: usize) -> usize {
        let mut end = from;
        while self.bytes.get(end).is_some_and(|&byte| is_word_byte(byte)) {
            end += 1;
        }
        end
    }
}

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    /// Reads one line, `text`, indented to `indent`.
    pub(super) fn lex(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let Some(from) = self.past_inside(bytes, indent) else {
            return;
        };
        let lead = bytes
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        if lead == bytes.len() && from == 0 {
            return;
        }
        if from == 0 && bytes[lead] == b'#' {
            // A preprocessor line, which the lines its `\` goes on to belong to, and a
            // comment it leaves open.
            if ends_with_backslash(bytes) {
                self.inside = Inside::Continued;
            } else if let Some(open) = open_comment(bytes) {
                let mut columns = Columns::new(text, lead, indent, self.settings.tab_width());
                self.inside = comment_at(bytes, open, &mut columns);
            }
            return;
        }
        let mut scan = Scan {
            bytes,
            at: from.max(lead),
            columns: Columns::new(text, lead, indent, self.settings.tab_width()),
            indent,
            first: from == 0,
            label: None,
            in_label: false,
            template: false,
            closed: None,
            operator: false,
            lead: None,
            boxed: false,
        };
        while self.next_token(&mut scan) {}
        self.line_ends();
    }

    /// Reads the next token, past spaces and comments. Returns false at the line's end, or
    /// where the rest of it is not code.
    fn next_token(&mut self, scan: &mut Scan<'_>) -> bool {
        loop {
            match scan.peek(0) {
                Some(b' ' | b'\t') => scan.at += 1,
                // As Emacs, an ideographic space is a space.
                Some(0xe3) if scan.bytes[scan.at..].starts_with(IDEOGRAPHIC_SPACE) => {
                    scan.at += IDEOGRAPHIC_SPACE.len();
                }
                _ => break,
            }
        }
        let Some(byte) = scan.peek(0) else {
            return false;
        };
        match (byte, scan.peek(1)) {
            (b'/', Some(b'/')) => {
                if ends_with_backslash(scan.bytes) {
                    self.inside = Inside::Continued;
                }
                return false;
            }
            (b'/', Some(b'*')) => return self.block_comment(scan),
            (b'\\', _) => {
                scan.at += 1;
                return true;
            }
            _ => {}
        }
        let column = scan.columns.at(scan.at);
        let column = scan.lead.take().unwrap_or(column);
        scan.boxed = OBJC
            && byte == b'@'
            && (scan.peek(1)).is_some_and(|next| is_word_byte(next) || b"([{".contains(&next));
        let byte = if scan.boxed {
            scan.at += 1;
            scan.bytes[scan.at]
        } else {
            byte
        };
        if OBJC && self.deeper == 0 {
            let first = scan.first;
            self.parts().token(column, first, byte);
        }
        if self.deeper == 0 {
            if self.at_statements() {
                self.begin(scan, column, byte);
            } else if let Some(frame) = self.open.last_mut() {
                frame.align.get_or_insert(column);
                frame.element.get_or_insert(column);
            }
        }
        scan.closed = None;
        let code = self.token(scan, byte, column);
        scan.first = false;
        code
    }

    /// Before a token at the level of statements: a header's body without braces, a new
    /// statement, an `else` or a `do`'s `while`, a label.
    fn begin(&mut self, scan: &mut Scan<'_>, column: usize, byte: u8) {
        if matches!(byte, b'{' | b'}' | b';') || scan.in_label {
            return;
        }
        let word_end = scan.word_end(scan.at);
        let word = &scan.bytes[scan.at..word_end];
        let statement = *self.statement();
        if let Header::Ready(owner) = statement.header {
            let start = statement.start.unwrap_or(column);
            if owner == Owner::Else && word == b"if" {
                self.statement_mut().header = Header::Condition(Owner::If);
                return;
            }
            self.push_sub(owner, start);
            *self.statement_mut() = Statement::NONE;
        } else if statement.colon_next {
            let statement = self.statement_mut();
            statement.colon = Some(column);
            statement.colon_next = false;
        }
        if self.statement().start.is_some() {
            return;
        }
        let (_, ifs_from) = self.level_from();
        if word == b"else" && self.ifs.len() > ifs_from {
            let start = self.ifs.pop();
            let statement = self.statement_mut();
            statement.start = start;
            statement.header = Header::Ready(Owner::Else);
            return;
        }
        let after_do = self.statement().after_do;
        if word == b"while"
            && let Some(start) = after_do
        {
            let statement = self.statement_mut();
            statement.start = Some(start);
            statement.after_do = None;
            return;
        }
        self.ifs.truncate(ifs_from);
        self.statement_mut().after_do = None;
        let rest = &scan.bytes[scan.at..];
        let label = match self.level.checked_sub(1).map(|at| self.open[at].kind) {
            Some(Kind::Block(_)) => is_case_label(rest) || is_goto_label(rest),
            Some(Kind::Class) => CPP && is_access_label(rest),
            _ => false,
        };
        if label {
            scan.in_label = true;
            if OBJC
                && is_case_label(rest)
                && let Some(at) = self.level.checked_sub(1)
            {
                // Its lines go one level past it, as it goes one past its `switch`.
                let size = self.settings.indent_size();
                self.open[at].body = self.open[at].close + 2 * size;
            }
            scan.label = Some(column);
            return;
        }
        // As cc-mode, a statement that starts past another on its line starts, as far as
        // its next lines care, where it would on a line of its own.
        let start = match (scan.closed.or(scan.label), scan.first) {
            (Some(start), _) => start,
            (None, true) => column,
            (None, false) => self.base(),
        };
        let statement = self.statement_mut();
        statement.start = Some(start);
        statement.header = match word {
            b"if" => Header::Condition(Owner::If),
            b"for" | b"while" | b"switch" | b"catch" => Header::Condition(Owner::Other),
            b"do" => Header::Ready(Owner::Do),
            b"else" => Header::Ready(Owner::Else),
            b"try" => Header::Ready(Owner::Plain),
            _ => Header::None,
        };
        if OBJC {
            self.starts(scan, byte, word);
        }
    }

    /// Reads the token that starts with `byte` at `column`. Returns false when the rest of
    /// the line is not code.
    fn token(&mut self, scan: &mut Scan<'_>, byte: u8, column: usize) -> bool {
        match byte {
            b'"' | b'\'' => {
                scan.at += 1;
                let closed = self.quoted(scan, byte);
                self.set_prev(Token::Literal);
                return closed;
            }
            b'0'..=b'9' => {
                // Digits, a suffix, and C++'s digit separators, as `1'000'000`.
                while scan
                    .peek(0)
                    .is_some_and(|byte| is_word_byte(byte) || matches!(byte, b'.' | b'\''))
                {
                    scan.at += 1;
                }
                self.set_prev(Token::Literal);
            }
            _ if is_word_byte(byte) => return self.word(scan),
            b'(' | b'[' => self.open_paren(scan, byte),
            b'{' => {
                scan.at += 1;
                self.open_brace(column, scan.first, scan.indent, scan.label, scan.boxed);
            }
            b')' | b']' => self.close_paren(scan, byte),
            b'}' => {
                scan.at += 1;
                scan.closed = self.close_brace();
            }
            b';' => self.semicolon(scan),
            b',' => {
                scan.at += 1;
                if let Some(frame) = self.open.last_mut().filter(|frame| frame.kind.is_list()) {
                    frame.element = None;
                    frame.arrow = false;
                    frame.parts.caret = false;
                }
                self.set_prev(Token::Comma);
            }
            b':' if scan.peek(1) != Some(b':') => self.colon(scan),
            // Past the depth kept, a `<` is an operator, so a `>` never closes a frame it
            // did not open.
            b'<' if (scan.template || self.in_angle()) && self.open.len() < MAX_DEPTH => {
                scan.at += 1;
                let anchor = self.anchor(scan.indent);
                let close = anchor + self.settings.indent_size();
                self.push(Kind::Angle, close, close, anchor);
            }
            b'>' if self.deeper == 0 && self.in_angle() => {
                scan.at += 1;
                self.pop();
                self.set_prev(Token::Angle);
            }
            _ => self.operator(scan),
        }
        scan.template = false;
        scan.operator = false;
        true
    }

    /// A name or a keyword, or a raw string's prefix. Returns false when a raw string goes on
    /// past the line.
    fn word(&mut self, scan: &mut Scan<'_>) -> bool {
        let from = scan.at;
        let end = scan.word_end(from);
        let word = &scan.bytes[from..end];
        scan.at = end;
        if CPP
            && scan.peek(0) == Some(b'"')
            && matches!(word, b"R" | b"u8R" | b"uR" | b"UR" | b"LR")
        {
            self.set_prev(Token::Literal);
            return self.raw_string(scan);
        }
        let template = CPP && word == b"template";
        let prev = match word {
            b"return" => Token::Return,
            b"else" | b"do" | b"try" | b"const" | b"noexcept" | b"override" | b"final"
            | b"mutable" => Token::Blocky,
            _ => Token::Word,
        };
        if self.at_statements() && self.deeper == 0 {
            let statement = self.statement_mut();
            match word {
                b"struct" | b"union" if statement.decl == Decl::None => {
                    statement.decl = Decl::Class
                }
                b"class" if CPP && statement.decl == Decl::None => statement.decl = Decl::Class,
                b"enum" => statement.decl = Decl::Enum,
                b"namespace" | b"extern" if CPP || word == b"extern" => {
                    statement.decl = Decl::Namespace;
                }
                b"return" => statement.value = true,
                _ if OBJC && (word.ends_with(b"_ENUM") || word.ends_with(b"_OPTIONS")) => {
                    statement.parts.is_enum = true;
                }
                _ => {}
            }
        }
        self.set_prev(prev);
        scan.template = template;
        scan.operator = word == b"operator";
        true
    }

    /// The column a bracket hangs its elements from, as cc-mode: the start of its line, or
    /// inside brackets, their first element.
    fn anchor(&self, indent: usize) -> usize {
        if OBJC || self.at_statements() {
            return indent;
        }
        self.open
            .last()
            .map_or(indent, |frame| frame.align.unwrap_or(frame.body))
    }

    fn in_angle(&self) -> bool {
        self.open
            .last()
            .is_some_and(|frame| frame.kind == Kind::Angle)
    }

    fn open_paren(&mut self, scan: &mut Scan<'_>, byte: u8) {
        scan.at += 1;
        let body = self.anchor(scan.indent) + self.settings.indent_size();
        let close = if OBJC && byte == b'[' {
            scan.indent
        } else {
            body
        };
        let message = OBJC && byte == b'[' && is_message(self.prev(), scan.boxed);
        let params = byte == b'(' && self.prev() == Token::Close;
        let mut condition = None;
        if self.at_statements() && self.deeper == 0 {
            let statement = self.statement_mut();
            if byte == b'(' {
                statement.paren = true;
            }
            if let Header::Condition(owner) = statement.header
                && byte == b'('
            {
                condition = Some(owner);
                statement.header = Header::None;
            }
        }
        let kind = if byte == b'(' {
            Kind::Paren
        } else {
            Kind::Bracket
        };
        self.push(kind, close, body, 0);
        if let Some(frame) = self.open.last_mut().filter(|_| self.deeper == 0) {
            frame.condition = condition;
            frame.params = params;
            if message {
                frame.parts = Parts::SOME;
            }
        }
    }

    fn close_paren(&mut self, scan: &mut Scan<'_>, byte: u8) {
        scan.at += 1;
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let want = if byte == b')' {
            Kind::Paren
        } else {
            Kind::Bracket
        };
        // Past template brackets left open, not past a brace.
        while self.in_angle() {
            self.pop();
        }
        let mut token = if byte == b']' {
            Token::Close
        } else {
            Token::Paren
        };
        if self.open.last().is_some_and(|frame| frame.kind == want)
            && let Some(frame) = self.pop()
        {
            if frame.params {
                token = Token::Close;
            }
            if let Some(owner) = frame.condition
                && self.at_statements()
            {
                self.statement_mut().header = Header::Ready(owner);
            }
        }
        self.set_prev(token);
    }

    fn semicolon(&mut self, scan: &mut Scan<'_>) {
        scan.at += 1;
        if self.deeper > 0 {
            return;
        }
        if OBJC {
            self.ends_message();
        }
        if !self.at_statements() {
            // A `for`'s clauses.
            if let Some(frame) = self.open.last_mut() {
                frame.element = None;
            }
            return;
        }
        self.end_statement(None);
    }

    /// A `:`: a label's end, or in a declaration a constructor's initializers or a class's
    /// bases, which its next lines line up with.
    fn colon(&mut self, scan: &mut Scan<'_>) {
        let column = scan.columns.at(scan.at);
        scan.at += 1;
        if scan.in_label {
            scan.in_label = false;
            return;
        }
        if OBJC && self.deeper == 0 {
            let parts = self.parts();
            parts.colon(column);
            if parts.on {
                self.set_prev(Token::Operator);
                return;
            }
        }
        let declarations = match self.level.checked_sub(1) {
            Some(at) => matches!(self.open[at].kind, Kind::Class | Kind::Namespace),
            None => true,
        };
        if self.at_statements() && self.deeper == 0 && declarations {
            let statement = self.statement_mut();
            if statement.start.is_some() && !statement.value && statement.colon.is_none() {
                statement.colon_next = true;
                statement.colon_at = Some(column);
            }
        }
        self.set_prev(Token::Operator);
    }

    fn operator(&mut self, scan: &mut Scan<'_>) {
        let rest = &scan.bytes[scan.at..];
        let length = operator_len(rest).max(1).min(rest.len());
        let token = &rest[..length];
        let column = scan.columns.at(scan.at);
        scan.at += length;
        if OBJC && self.deeper == 0 {
            self.parts().operator(token);
        }
        if scan.operator {
            // An operator's name, as `operator=`, which assigns nothing.
        } else if self.at_statements() && self.deeper == 0 {
            let statement = self.statement_mut();
            if assigns(token) {
                statement.value = true;
            } else if token == b"->" {
                statement.arrow = true;
            } else if matches!(token, b"<<" | b">>") && statement.stream.is_none() {
                statement.stream = Some(column);
            }
        } else if token == b"->"
            && let Some(frame) = self.open.last_mut()
        {
            frame.arrow = true;
        }
        self.set_prev(Token::Operator);
    }

    /// The end of a line: a header whose body did not start on it has its body on the next.
    fn line_ends(&mut self) {
        if !self.at_statements() || self.deeper > 0 {
            return;
        }
        let statement = *self.statement();
        if let Header::Ready(owner) = statement.header {
            let start = statement.start.unwrap_or(0);
            self.push_sub(owner, start);
            *self.statement_mut() = Statement::NONE;
        } else if statement.line && statement.prev != Token::Comma {
            self.end_statement(None);
        }
    }
}
