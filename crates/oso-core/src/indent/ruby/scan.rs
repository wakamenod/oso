//! Reading one line of Ruby (ADR 0215): its tokens as far as the rules care, the blocks and
//! brackets they open and close, the columns a statement's lines line up with, and how the
//! line ends.
//!
//! Must not depend on: `buffer`; it reads one line's text.
//!
//! Each byte is read once, or twice where a token looks ahead to the spaces after it: a
//! regular expression that does not close on its line makes every later `/` on it a division,
//! so that no line is read again from each `/`.

mod literals;
mod words;

use super::{Ends, Inside, Kind, Ruby, Start, Statement, Word, is_keyword_at};
use crate::indent::pass::{is_word_byte, width};

/// The operators read as one token, longest first among those that share a start.
const OPERATORS: [&[u8]; 31] = [
    b"**=", b"<=>", b"===", b"...", b"<<=", b">>=", b"&&=", b"||=", b"**", b"==", b"!=", b">=",
    b"<=", b"&&", b"||", b"<<", b">>", b"=~", b"!~", b"+=", b"-=", b"*=", b"/=", b"%=", b"|=",
    b"&=", b"^=", b"=>", b"->", b"..", b"&.",
];

/// The bytes of an operator method's name, as in `def <=>`, `alias + add` or `:[]=`.
const OPERATOR_NAME: &[u8] = b"+-*/%<=>!~^&|[]@`";

/// What came last in code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    /// Nothing yet in the statement, or an opener: an operand starts here.
    Start,
    /// An operand, after which `/` divides and `if` is a modifier.
    Operand,
    /// An operator, after which an operand starts.
    Operator,
    /// A `.`, `&.` or `::`: a method's name follows, never a keyword.
    Dot,
    /// `return`, `break` or `next`: an operand may follow, but an `if` after it is a
    /// modifier.
    Jump,
}

/// A column the next token records where it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    /// A value, past `=`.
    Assign,
    /// A condition, past `if`, `when`, `return` and their kin.
    Condition,
}

/// Where a command's name and its first argument are, as `puts a,`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Off,
    /// A statement or a value starts: a name here may be a command's.
    Expect,
    /// A name, maybe a chain's, as `foo.bar`.
    Name,
    /// A `.` after a name.
    NameDot,
    /// Spaces after a name: an operand here is its first argument.
    Space,
}

/// Where a method's definition is, to tell an endless one (`def f(x) = x`), which opens no
/// block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Def {
    Off,
    /// Past its name, or its parameters: a `=` here makes it endless.
    After,
    /// In its parameters, whose `(` left this many frames open.
    Params(usize),
}

/// The display columns of a line's bytes, read forward.
struct Columns<'a> {
    text: &'a str,
    at: usize,
    column: usize,
    tab: crate::display_map::TabWidth,
}

impl Columns<'_> {
    /// The column byte `offset` of the line starts at; `offset` at or past the last asked.
    fn at(&mut self, offset: usize) -> usize {
        if offset > self.at
            && let Some(piece) = self.text.get(self.at..offset)
        {
            self.column = width(piece, self.column, self.tab);
            self.at = offset;
        }
        self.column
    }
}

/// The state of one line's reading.
struct Scan<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The line's indentation.
    indent: usize,
    columns: Columns<'a>,
    before: Before,
    /// Whether the token before is a name with spaces after it, after which a `/`, `%`, `?`
    /// or `<<` with no space after starts an argument, as in `puts %w[a]`.
    spaced_name: bool,
    /// Whether the token at hand is such a name, for the token after it.
    next_spaced: bool,
    pending: Option<Pending>,
    command: Command,
    def: Def,
    /// Where a string literal that is the last token so far starts, for a `\\` after it.
    last_string: Option<usize>,
    /// Whether a `/` may still start a regular expression on this line.
    regex: bool,
    ends: Option<Ends>,
}

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    /// Whether an operand may start here: at a statement's start, after an operator, or as
    /// a command's argument after a name and a space, with no space after `skip` bytes.
    fn value_here(&self, skip: usize) -> bool {
        match self.before {
            Before::Start | Before::Operator | Before::Jump => true,
            Before::Dot => false,
            Before::Operand => {
                self.spaced_name && !matches!(self.peek(skip), None | Some(b' ' | b'\t' | b'\r'))
            }
        }
    }

    /// The end of the word that starts here.
    fn word_end(&self, from: usize) -> usize {
        let mut end = from;
        while self.bytes.get(end).is_some_and(|&byte| is_word_byte(byte)) {
            end += 1;
        }
        end
    }

    /// Past a method's name or parameters, outside them: a token that is not a `(` or `=`
    /// ends the chance of an endless method.
    fn end_def(&mut self) {
        if self.def == Def::After {
            self.def = Def::Off;
        }
    }

    /// Past an operator method's name, as `<=>` or `[]=`.
    fn skip_operator_name(&mut self) {
        while self
            .peek(0)
            .is_some_and(|byte| OPERATOR_NAME.contains(&byte))
        {
            self.at += 1;
        }
    }

    /// The first byte at or past `from` that is not a space or tab.
    fn skip_blanks(&self, from: usize) -> usize {
        let mut at = from;
        while matches!(self.bytes.get(at), Some(b' ' | b'\t' | b'\r')) {
            at += 1;
        }
        at
    }
}

impl Ruby {
    /// Reads one line, `lead` bytes of indentation then its text, indented to `indent`,
    /// which starts as `start` says when it starts in code. Returns how it ends, or none if
    /// it holds no code.
    pub(super) fn lex(
        &mut self,
        text: &str,
        lead: usize,
        indent: usize,
        start: Option<Start>,
    ) -> Option<Ends> {
        let bytes = text.as_bytes();
        let mut scan = Scan {
            bytes,
            at: lead,
            indent,
            columns: Columns {
                text,
                at: lead,
                column: indent,
                tab: self.settings.tab_width(),
            },
            before: Before::Start,
            spaced_name: false,
            next_spaced: false,
            pending: None,
            command: match start {
                Some(Start::New) => Command::Expect,
                _ => Command::Off,
            },
            def: Def::Off,
            last_string: None,
            regex: true,
            ends: None,
        };
        if let Inside::Str { .. } = self.inside {
            let inside = self.inside;
            self.inside = Inside::Code;
            if !self.string_on(&mut scan, inside) {
                return None;
            }
            scan.before = Before::Operand;
            scan.ends = Some(Ends::Statement);
        }
        while scan.at < bytes.len() {
            let byte = bytes[scan.at];
            if matches!(byte, b' ' | b'\t' | b'\r') {
                scan.at += 1;
                if scan.command == Command::Name {
                    scan.command = Command::Space;
                }
                continue;
            }
            if byte == b'#' {
                break;
            }
            if byte == b'\\' && scan.skip_blanks(scan.at + 1) >= bytes.len() {
                // A string joined to the next line's lines up with it, as `"a" \` then `"b"`.
                scan.ends = Some(match scan.last_string {
                    Some(column) => Ends::Join(column),
                    None => Ends::Operator,
                });
                break;
            }
            scan.last_string = None;
            scan.spaced_name = std::mem::take(&mut scan.next_spaced);
            self.token_start(&mut scan);
            if !self.token(&mut scan, byte) {
                break;
            }
        }
        scan.ends
    }

    /// Records the columns a token starting here sets: a value's or a condition's, or a
    /// command's first argument.
    fn token_start(&mut self, scan: &mut Scan<'_>) {
        let at = scan.at;
        if let Some(pending) = scan.pending.take() {
            let column = scan.columns.at(at);
            let statement = self.statement_mut();
            statement.value = Some(column);
            if pending == Pending::Condition {
                statement.condition = Some(column);
            }
        }
        if scan.command == Command::Space {
            scan.command = Command::Off;
            if starts_argument(scan.bytes, at) {
                let column = scan.columns.at(at);
                let statement = self.statement_mut();
                statement.argument = Some(column);
                statement.value = Some(column);
            }
        }
    }

    /// Takes back the block `def` opened, for an endless method, `def f(x) = x`.
    fn pop_endless_def(&mut self) {
        if self.deeper > 0 {
            // Past the depth, `def` was counted, not kept.
            self.deeper -= 1;
            return;
        }
        let def = self
            .open
            .last()
            .is_some_and(|frame| frame.kind == Kind::Word(Word::Def));
        if def {
            self.open.pop();
            self.blocks -= 1;
        }
    }

    /// Reads a string that `quote` opens. Returns false when it goes on past the line.
    fn quoted(&mut self, scan: &mut Scan<'_>, quote: u8) -> bool {
        let column = scan.columns.at(scan.at);
        scan.at += 1;
        let inside = Inside::Str {
            close: quote,
            open: 0,
            depth: 0,
            interpolates: quote != b'\'',
            interpolation: 0,
        };
        self.operand(scan);
        let closed = self.string_on(scan, inside);
        scan.last_string = Some(column);
        closed
    }

    /// Reads the token that starts with `byte`. Returns false when the rest of the line is
    /// not code.
    fn token(&mut self, scan: &mut Scan<'_>, byte: u8) -> bool {
        match byte {
            b'\'' | b'"' | b'`' => return self.quoted(scan, byte),
            b'@' | b'$' => {
                scan.at += 1;
                if byte == b'@' && scan.peek(0) == Some(b'@') {
                    scan.at += 1;
                }
                // `$~`, `$1`, `$stdout`.
                if byte == b'$' && scan.peek(0).is_some_and(|next| !is_word_byte(next)) {
                    scan.at += 1;
                } else {
                    scan.at = scan.word_end(scan.at);
                }
                self.operand(scan);
            }
            b'0'..=b'9' => {
                scan.at = scan.word_end(scan.at);
                while scan.peek(0) == Some(b'.') && scan.peek(1).is_some_and(|b| b.is_ascii_digit())
                {
                    scan.at = scan.word_end(scan.at + 1);
                }
                self.operand(scan);
            }
            _ if is_word_byte(byte) => self.word(scan),
            b'(' | b'[' | b'{' => self.opener(scan, byte),
            b')' => {
                scan.at += 1;
                self.pop_bracket(&[Kind::Paren]);
                let params = matches!(scan.def, Def::Params(depth) if self.open.len() + 1 == depth);
                self.operand(scan);
                if params {
                    scan.def = Def::After;
                }
            }
            b']' => {
                scan.at += 1;
                self.pop_bracket(&[Kind::Bracket]);
                self.operand(scan);
            }
            b'}' => {
                scan.at += 1;
                self.pop_bracket(&[Kind::Hash, Kind::Block]);
                self.operand(scan);
            }
            b';' => {
                scan.at += 1;
                let start = self.statement().start;
                *self.statement_mut() = Statement::at(start);
                self.condition_ends();
                scan.before = Before::Start;
                scan.command = Command::Expect;
                scan.def = Def::Off;
                scan.ends = Some(Ends::Statement);
            }
            b',' => {
                scan.at += 1;
                scan.before = Before::Operator;
                scan.command = Command::Off;
                scan.end_def();
                scan.ends = Some(Ends::Comma);
            }
            b'?' => self.question(scan),
            b':' => self.colon(scan),
            b'/' if scan.regex && scan.value_here(1) => self.regex(scan),
            b'%' if scan.value_here(1) && self.percent(scan) => {}
            b'<' if scan.peek(1) == Some(b'<') && self.heredoc(scan) => {}
            _ => self.operator(scan),
        }
        self.inside == Inside::Code
    }

    /// An operand ended: a name, a literal or a closer.
    fn operand(&mut self, scan: &mut Scan<'_>) {
        scan.before = Before::Operand;
        scan.ends = Some(Ends::Statement);
        scan.command = Command::Off;
        scan.end_def();
    }

    /// An opening bracket: a block's `{` after an operand, a hash's elsewhere.
    fn opener(&mut self, scan: &mut Scan<'_>, byte: u8) {
        let size = self.settings.indent_size();
        let column = scan.columns.at(scan.at);
        scan.at += 1;
        let kind = match byte {
            b'(' => Kind::Paren,
            b'[' => Kind::Bracket,
            _ if scan.before == Before::Operand => Kind::Block,
            _ => Kind::Hash,
        };
        let statement = *self.statement();
        if kind == Kind::Block {
            scan.at = block_params(scan.bytes, scan.at);
            let base = statement.condition.unwrap_or(statement.start);
            self.push(kind, base, base + size);
        } else {
            let next = scan.skip_blanks(scan.at);
            let hanging = matches!(scan.bytes.get(next), None | Some(b'#'));
            if hanging {
                // One level past the condition or command its opener follows, as `if foo(`
                // or `puts foo(`; or past the element it is in, or its line.
                let after = |start: Option<usize>| start.filter(|&start| column > start);
                let line = match self.open.last() {
                    Some(frame) if frame.kind.is_list() => statement.start,
                    _ => scan.indent,
                };
                let base = after(statement.condition)
                    .or(after(statement.argument))
                    .unwrap_or(line);
                self.push(kind, base, base + size);
            } else {
                let body = scan.columns.at(next);
                self.push(kind, column, body);
            }
        }
        if kind == Kind::Paren && scan.def == Def::After {
            scan.def = Def::Params(self.open.len());
        } else {
            scan.end_def();
        }
        scan.before = Before::Start;
        scan.command = Command::Off;
        scan.ends = Some(Ends::Statement);
    }

    /// Any other operator: assignments set where the value starts, a `.` or `&.` starts a
    /// chain's call, and `->` takes a block as an operand does.
    fn operator(&mut self, scan: &mut Scan<'_>) {
        let rest = &scan.bytes[scan.at..];
        // Every longer operator's second byte is one of these, so most bytes skip the table.
        let longer = rest
            .get(1)
            .is_some_and(|second| b"*<=.>&|~".contains(second));
        let length = OPERATORS
            .iter()
            .filter(|_| longer)
            .find(|operator| rest.starts_with(operator))
            .map_or(1, |operator| operator.len());
        let token = &rest[..length];
        scan.at += length;
        if token == b"." || token == b"&." {
            scan.before = Before::Dot;
            if scan.command == Command::Name {
                scan.command = Command::NameDot;
            } else {
                scan.command = Command::Off;
            }
            scan.ends = Some(Ends::Chain);
            return;
        }
        if token == b"->" {
            scan.before = Before::Operand;
            scan.command = Command::Off;
            scan.ends = Some(Ends::Operator);
            return;
        }
        let assigns = token.ends_with(b"=")
            && !matches!(token, b"==" | b"===" | b"!=" | b">=" | b"<=" | b"<=>");
        // `a << b` lines its value's next lines up with `b`, as an assignment does.
        if assigns || token == b"<<" {
            if token == b"=" && scan.def == Def::After {
                // An endless method, `def f(x) = x`, has no `end`.
                self.pop_endless_def();
            }
            scan.pending = Some(Pending::Assign);
            scan.command = Command::Expect;
        } else {
            scan.command = Command::Off;
        }
        scan.end_def();
        scan.before = Before::Operator;
        scan.ends = Some(Ends::Operator);
    }
}

/// Past a block's parameters, `|a, (b, c)|`, after spaces, if they start at `from`.
pub(super) fn block_params(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while matches!(bytes.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    if bytes.get(at) != Some(&b'|') {
        return from;
    }
    match bytes[at + 1..].iter().position(|&byte| byte == b'|') {
        Some(close) => at + 1 + close + 1,
        None => bytes.len(),
    }
}

/// Whether a command's first argument could start at `at`: an operand, or a unary operator,
/// a splat or a literal's start with no space after it; not an operator with a space after
/// it, a block, an assignment or a keyword such as `do` or `if`.
fn starts_argument(bytes: &[u8], at: usize) -> bool {
    let Some(&byte) = bytes.get(at) else {
        return false;
    };
    let next = bytes.get(at + 1).copied();
    let tight = next.is_some_and(|next| !matches!(next, b' ' | b'\t' | b'\r' | b'='));
    // A binary operator of two or more bytes, as `&&`, is no argument's start; a double
    // splat `**`, a lambda's `->` and a heredoc's `<<` are.
    let rest = &bytes[at..];
    let binary = OPERATORS
        .iter()
        .any(|operator| rest.starts_with(operator) && !matches!(*operator, b"**" | b"->" | b"<<"));
    if binary {
        return false;
    }
    match byte {
        b'\'' | b'"' | b'`' | b'@' | b'$' | b'[' | b'(' => true,
        b':' => next.is_some_and(|next| next != b' ' && next != b':'),
        b'-' | b'+' | b'*' | b'&' | b'!' | b'~' | b'/' | b'%' | b'?' => tight,
        b'<' => {
            next == Some(b'<')
                && bytes.get(at + 2).is_some_and(|&after| {
                    matches!(after, b'~' | b'-' | b'_' | b'\'' | b'"' | b'`')
                        || after.is_ascii_uppercase()
                })
        }
        _ if is_word_byte(byte) => {
            const NOT_ARGUMENTS: [&[u8]; 11] = [
                b"do", b"if", b"unless", b"while", b"until", b"rescue", b"and", b"or", b"then",
                b"end", b"in",
            ];
            !NOT_ARGUMENTS
                .iter()
                .any(|word| is_keyword_at(&bytes[at..], word))
        }
        _ => false,
    }
}
