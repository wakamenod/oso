//! Reading one line of Bash (ADR 0215): its tokens as far as the rules care, the blocks and
//! brackets they open and close, the columns a statement's lines line up with, and how the
//! line ends.
//!
//! Must not depend on: `buffer`; it reads one line's text.
//!
//! Each byte is read once, but the spaces after an operator and those between a function's
//! `(` and `)`, which are read once more.

mod literals;
mod words;

use super::line::{ends_word, is_keyword_at};
use super::{Bash, Ends, Inside, Kind, Op, Statement};
use crate::indent::pass::Columns;
use literals::quote_end;

/// The state of one line's reading.
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
    columns: Columns<'a>,
    /// Where the part of a statement on this line starts: the line's indentation, or the first
    /// token past a `;`, an opener or a word that starts a body. A block opened here closes
    /// here.
    segment: usize,
    /// Whether the next token starts a statement, and `segment`.
    fresh: bool,
    /// Whether the next token, past `;` or `&`, starts a command, and `segment`, in the
    /// statement the line started: the lines after an operator go on from its start.
    restart: bool,
    /// Whether the innermost frame, opened on this line, lines its inside up with the next
    /// token.
    align: bool,
    /// Where a group's `{` opened on this line is: with more after it on the line, its `}`
    /// goes there.
    brace: Option<usize>,
    /// Whether the token before is part of a word that the byte here goes on with.
    in_word: bool,
    /// Past `function`: the next word is the function's name.
    function: bool,
    /// Whether a token came before on this line.
    any: bool,
    ends: Option<Ends>,
}

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    fn rest(&self) -> &[u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    fn column(&mut self) -> usize {
        self.columns.at(self.at)
    }
}

/// The operator a line that starts with `text` starts with: `&&`, `||`, `|` or `|&`.
pub(super) fn operator_at(text: &[u8]) -> Option<Op> {
    match text {
        [b'&', b'&', ..] => Some(Op::And),
        [b'|', b'|', ..] => Some(Op::Or),
        [b'|', ..] => Some(Op::Pipe),
        _ => None,
    }
}

/// Where a block's body goes whose closer goes to `close`.
fn body_of(close: usize, size: usize) -> usize {
    close.saturating_add(size)
}

/// Whether `bytes` holds nothing past `at` but a `\r`.
fn ends_line(bytes: &[u8], at: usize) -> bool {
    matches!(bytes.get(at..), Some([] | [b'\r']))
}

impl Bash {
    /// Reads the line `text`, whose byte `lead`, past its indentation, is at column `indent`,
    /// and tells how it ends, or none if it holds no code. With `code` false, the line starts
    /// inside a quoted string.
    pub(super) fn lex(
        &mut self,
        text: &str,
        lead: usize,
        indent: usize,
        code: bool,
    ) -> Option<Ends> {
        let bytes = text.as_bytes();
        let mut scan = Scan {
            bytes,
            at: lead,
            columns: Columns::new(text, lead, indent, self.settings.tab_width()),
            segment: indent,
            fresh: false,
            restart: false,
            align: false,
            brace: None,
            in_word: false,
            function: false,
            any: false,
            ends: None,
        };
        if !code {
            let Inside::Quoted {
                close,
                escapes,
                nest,
            } = self.inside
            else {
                return None;
            };
            if close == b'\'' {
                scan.at = quote_end(bytes, 0, close, escapes)?;
            } else if !self.string_text(&mut scan, close, nest) {
                return None;
            }
            self.inside = Inside::Code;
            scan.in_word = true;
            scan.any = true;
            scan.ends = Some(Ends::Statement);
        }
        while let Some(byte) = scan.peek(0) {
            if matches!(byte, b' ' | b'\t' | b'\r') {
                scan.at += 1;
                scan.in_word = false;
            } else if !self.token(&mut scan) {
                break;
            } else {
                scan.any = true;
            }
        }
        scan.ends
    }

    /// Reads the token that starts here; false if the rest of the line is no code: a
    /// comment, a `\` that ends it, or a string that goes on past it.
    fn token(&mut self, scan: &mut Scan<'_>) -> bool {
        let byte = scan.bytes[scan.at];
        let kind = self.open.last().map(|frame| frame.kind);
        if byte == b'#' && !scan.in_word && !matches!(kind, Some(Kind::Arith | Kind::Param)) {
            return false;
        }
        if byte == b'\\' && ends_line(scan.bytes, scan.at + 1) {
            // Only a `\` right before the line break joins the next line, for where a
            // heredoc's body starts; one before a `\r` escapes it.
            self.joins = scan.at + 1 == scan.bytes.len();
            // After an operator, the line after goes on with the statement all the same; after
            // `;`, `then` and their kin, it starts one.
            if scan.ends != Some(Ends::Operator) && !scan.fresh && !scan.restart {
                scan.ends = Some(Ends::Backslash);
            }
            return false;
        }
        self.begin(scan);
        scan.ends = Some(Ends::Statement);
        // Past the depth kept, the frame at hand is none of those kept.
        let pattern = self.deeper == 0
            && self
                .open
                .last()
                .is_some_and(|frame| frame.kind == Kind::Case && frame.pattern);
        if pattern && !scan.in_word {
            return self.pattern(scan);
        }
        match byte {
            b';' => self.semicolon(scan),
            b'&' if scan.peek(1) == Some(b'&') => self.operator(scan, Op::And, 2),
            b'&' if scan.peek(1) == Some(b'>') => self.redirection(scan),
            b'&' => {
                scan.at += 1;
                self.statement_ends(scan);
            }
            b'|' if scan.peek(1) == Some(b'|') => self.operator(scan, Op::Or, 2),
            b'|' if scan.peek(1) == Some(b'&') => self.operator(scan, Op::Pipe, 2),
            b'|' => self.operator(scan, Op::Pipe, 1),
            b'(' => self.open_paren(scan),
            b')' => self.close_paren(scan),
            b'<' | b'>' => self.angle(scan),
            b'\'' | b'"' | b'`' => {
                self.word_start(scan);
                let escapes = byte != b'\'';
                return self.quoted(scan, scan.at + 1, byte, escapes);
            }
            b'$' => return self.dollar(scan),
            b'{' if self.command_start && is_keyword_at(scan.rest(), b"{") => {
                let size = self.settings.indent_size();
                if self.push(Kind::Brace, scan.segment, scan.segment.saturating_add(size)) {
                    scan.brace = Some(scan.column());
                    scan.align = true;
                }
                scan.at += 1;
                scan.fresh = true;
            }
            b'}' if self.command_start && is_keyword_at(scan.rest(), b"}") => {
                self.pop_to(Kind::Brace);
                scan.at += 1;
                self.command_start = false;
            }
            b'}' if kind == Some(Kind::Param) => {
                self.pop(Kind::Param);
                scan.at += 1;
                scan.in_word = true;
            }
            _ => self.word(scan),
        }
        true
    }

    /// At a token's start: a statement or a frame's inside that starts with it starts here.
    fn begin(&mut self, scan: &mut Scan<'_>) {
        if !scan.fresh && !scan.align && !scan.restart {
            return;
        }
        let column = scan.column();
        if scan.align {
            scan.align = false;
            if let Some(frame) = self.open.last_mut() {
                frame.body = column;
                frame.statement = Statement::at(column);
                if let Some(brace) = scan.brace.take()
                    && frame.kind == Kind::Brace
                {
                    frame.close = brace;
                }
            }
        }
        if scan.fresh {
            scan.fresh = false;
            scan.segment = column;
            *self.statement_mut() = Statement::at(column);
        } else if scan.restart {
            scan.segment = column;
            let statement = self.statement_mut();
            *statement = Statement {
                start: statement.start,
                ..Statement::at(column)
            };
        }
        scan.restart = false;
    }

    /// A statement ends here, after `;` or `&`: the next token starts one.
    fn statement_ends(&mut self, scan: &mut Scan<'_>) {
        if !self.top_is_list() {
            scan.restart = true;
            self.command_start = true;
        }
        scan.in_word = false;
    }

    /// At `;`, and a case's `;;`, `;&` and `;;&`, which end a pattern's commands.
    fn semicolon(&mut self, scan: &mut Scan<'_>) {
        let rest = scan.rest();
        let ender = if rest.starts_with(b";;&") {
            3
        } else if rest.starts_with(b";;") || rest.starts_with(b";&") {
            2
        } else {
            0
        };
        scan.at += ender.max(1);
        if ender > 0 && !self.top_is_list() && self.deeper == 0 {
            let kept = self.kept();
            if let (Some(pattern), Some(case)) = (kept.pattern, kept.case)
                && pattern > case
            {
                self.open.truncate(usize::from(pattern));
            }
            if let Some(frame) = self.open.last_mut()
                && frame.kind == Kind::Case
            {
                frame.pattern = true;
            }
        }
        self.statement_ends(scan);
    }

    /// At `&&`, `||`, `|` or `|&`, `len` bytes: the next command goes on with the statement.
    /// One that ends its line or starts it sets where the lines after it go; one between
    /// commands on a line does not.
    fn operator(&mut self, scan: &mut Scan<'_>, op: Op, len: usize) {
        scan.at += len;
        scan.in_word = false;
        if self.top_is_list() {
            return;
        }
        let last = {
            let rest = scan.rest().trim_ascii_start();
            rest.is_empty() || rest[0] == b'#' || (rest[0] == b'\\' && ends_line(rest, 1))
        };
        if last || !scan.any {
            let column = self.chained(op, !scan.any);
            self.statement_mut().chain = Some((column, op));
        }
        if last {
            scan.ends = Some(Ends::Operator);
        }
        let statement = self.statement_mut();
        statement.words = 0;
        statement.argument = None;
        self.command_start = true;
    }

    /// At the start of a word, or of a token that counts as one, as a redirection: it may be
    /// a command's name or its first argument.
    fn word_start(&mut self, scan: &mut Scan<'_>) {
        if scan.in_word {
            return;
        }
        scan.in_word = true;
        let start = self.command_start;
        if start || self.statement().words == 1 {
            self.counted_word(scan, start);
        }
        self.command_start = false;
    }

    /// A word that starts a command, with `start`, or is its first argument.
    fn counted_word(&mut self, scan: &mut Scan<'_>, start: bool) {
        let column = scan.column();
        let statement = self.statement_mut();
        if start {
            statement.command = column;
            statement.words = 1;
            statement.argument = None;
        } else if statement.words == 1 {
            statement.argument = Some(column);
            statement.words = 2;
        }
    }

    /// A word's run of plain bytes, or a reserved word.
    fn word(&mut self, scan: &mut Scan<'_>) {
        if scan.bytes[scan.at] == b'\\' {
            self.word_start(scan);
            scan.at += 2;
            return;
        }
        let from = scan.at;
        let mut end = from;
        while scan.bytes.get(end).is_some_and(|&byte| {
            !ends_word(byte) && !matches!(byte, b'\'' | b'"' | b'`' | b'$' | b'\\' | b'{' | b'}')
        }) {
            end += 1;
        }
        // A `{` or `}` that is no group's: a brace expansion's.
        let end = end.max(from + 1);
        let word = &scan.bytes[from..end];
        let alone = !scan.in_word && scan.bytes.get(end).is_none_or(|&byte| ends_word(byte));
        if alone && self.reserved(scan, word) {
            scan.at = end;
            scan.in_word = false;
            return;
        }
        let name = scan.function && !scan.in_word;
        if self.command_start && self.statement().words == 0 && matches!(word, b"[" | b"[[") {
            self.statement_mut().test = true;
        }
        self.word_start(scan);
        if name {
            scan.function = false;
            self.command_start = true;
        }
        scan.at = end;
    }

    /// At `(`: a subshell's, an arithmetic's `((`, a function's `()`, an array's `=(` or
    /// another list's.
    fn open_paren(&mut self, scan: &mut Scan<'_>) {
        let words = self.statement().words;
        if words == 1 && !self.top_is_list() {
            // A function's `()`, after its name.
            let after = scan.at + 1;
            let spaces = scan.bytes[after..]
                .iter()
                .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
                .count();
            if scan.bytes.get(after + spaces) == Some(&b')') {
                scan.at = after + spaces + 1;
                self.statement_mut().words = 0;
                self.command_start = true;
                scan.in_word = false;
                return;
            }
        }
        // A `for`'s `((` is arithmetic too.
        let loop_head = self
            .open
            .last()
            .is_some_and(|frame| frame.kind == Kind::Loop && frame.head);
        let kind = if scan.in_word {
            Kind::List
        } else if (self.command_start || loop_head) && scan.peek(1) == Some(b'(') {
            scan.at += 1;
            Kind::Arith
        } else if self.command_start {
            Kind::Paren
        } else {
            Kind::List
        };
        self.open_bracket(scan, kind);
    }

    /// Opens a bracket of `kind` whose opener ends here, one byte on.
    fn open_bracket(&mut self, scan: &mut Scan<'_>, kind: Kind) {
        let size = self.settings.indent_size();
        scan.at += 1;
        if self.push(kind, scan.segment, scan.segment.saturating_add(size)) {
            scan.align = true;
        }
        if kind == Kind::Paren {
            scan.fresh = true;
            self.command_start = true;
        } else {
            self.command_start = false;
        }
        scan.in_word = false;
    }

    /// At `)`: the innermost bracket's closer, or a `))`'s.
    fn close_paren(&mut self, scan: &mut Scan<'_>) {
        scan.at += 1;
        match self.open.last().map(|frame| frame.kind) {
            Some(Kind::Arith) => {
                if scan.peek(0) == Some(b')') {
                    scan.at += 1;
                }
                self.pop(Kind::Arith);
            }
            Some(kind @ (Kind::Paren | Kind::List)) => self.pop(kind),
            _ if self.deeper > 0 => self.deeper -= 1,
            _ => {}
        }
        self.command_start = false;
        scan.in_word = true;
    }
}
