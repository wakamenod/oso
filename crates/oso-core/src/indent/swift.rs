//! Swift's indentation rules (ADR 0346), over the tokens their lexer (`scan`) finds: strings of
//! one line and of several, with `#`s or not and with `\(…)` in them, `/…/` and `#/…/#`, `//` and
//! nested `/* */` comments, and the brackets `{ ( [`, with a `<` that ends its line.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - What a bracket holds goes one level past the line it opens on, a trailing closure's body
//!   among it, and its closer back to that line. A `(` or `[` with an element after it on its line
//!   takes the next lines' elements under that one.
//! - A statement ends with its line, unless the line ends with an operator, a `,`, or a word such
//!   as `where`, or the next starts with an operator or a `.`. What goes on goes one level past
//!   the statement's first line, and no farther however often it goes on. One of its parts between
//!   `,`s on its own line, as an `if`'s conditions, goes on from there.
//! - A chain's line that follows a line starting with a closer goes under that closer, and one
//!   that follows another of the chain's lines goes under that. After a line that starts with an
//!   operator it goes one level past that line.
//! - A statement's `{`, `else`, `catch` and a declaration's or `case`'s `where` go with the
//!   statement's first line, and so does its body, however many lines came before.
//! - `case` and `default` stay at their `switch`'s column, their lines one level in. `#if` and
//!   the others go with the statements around them, and add no level.
//! - A line inside a string keeps its indentation; a new one takes the line before's. Inside a
//!   block comment, a line that starts with `*` goes one past the comment's opening column, and
//!   any other to the indentation of the line before.

mod scan;

use super::pass::{Head, Lexer, is_word_byte, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `}`.
const ITEM_WORDS: [&[u8]; 18] = [
    b"actor",
    b"class",
    b"enum",
    b"extension",
    b"fileprivate",
    b"final",
    b"func",
    b"import",
    b"indirect",
    b"internal",
    b"nonisolated",
    b"open",
    b"package",
    b"private",
    b"protocol",
    b"public",
    b"struct",
    b"typealias",
];

/// The directives that hold lines of code between them.
const DIRECTIVES: [&[u8]; 4] = [b"#if", b"#elseif", b"#else", b"#endif"];

/// A string's `#`s, and whether it is closed by three quotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Quote {
    hashes: usize,
    triple: bool,
}

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    Str(Quote),
    /// A `#/…/#` of several lines, by its `#`s.
    Regex(usize),
    /// Block comments nested `depth` deep, the outermost opened at `column`.
    Comment {
        depth: u32,
        column: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The file itself, around every bracket.
    File,
    Brace,
    Paren,
    Bracket,
    /// A `<` that ends its line.
    Angle,
    /// The `\(` of a string, which goes on after its `)`.
    Interpolation(Quote),
}

/// The token before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing came of a statement or element yet: after an opener, a `;`, an element's `,`, a
    /// label's `:` or a closure's `in`.
    Start,
    /// A name, number or closer, after which a statement may end.
    Operand,
    /// An operator, or a word with more after it.
    GoesOn,
    /// A `,` between a statement's parts, or the `if`, `guard` or `while` before the first.
    Part,
    /// `return`: a value may follow, on the next line too.
    Return,
    /// A `.`, `@`, `#` or `\`: the word after it is a name.
    Dot,
    /// `operator`: the operator after it is a name.
    OperatorWord,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what it holds counts from.
    indent: usize,
    /// The column of its first element, if that is on its line.
    first: Option<usize>,
    /// Whether no line ended, and no `,` came, since it opened.
    opened: bool,
    last: Last,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    /// The indentation of the statement's part at hand, if that is on a line of its own.
    part: Option<usize>,
    /// Where a chain's next line goes, after one of its lines or a closer's.
    chain: Option<usize>,
    /// Whether a line of the statement at hand started with `.`.
    chained: bool,
    /// Whether the statement at hand has a body to come: the next `{` is its own.
    header: bool,
    /// Whether that body is a `switch`'s.
    switches: bool,
    /// Whether it is a `switch`'s body, whether a `case` came in it, and whether the statement
    /// at hand is one still without its `:`.
    switch: bool,
    cases: bool,
    label: bool,
}

impl Open {
    fn new(kind: Kind, indent: usize) -> Self {
        Self {
            kind,
            indent,
            first: None,
            opened: true,
            last: Last::Start,
            statement: indent,
            part: None,
            chain: None,
            chained: false,
            header: false,
            switches: false,
            switch: false,
            cases: false,
            label: false,
        }
    }

    /// Whether its lines are statements or members, not elements between `,`s.
    fn has_statements(&self) -> bool {
        matches!(self.kind, Kind::File | Kind::Brace)
    }

    /// Whether a line that starts with `text` is a `case` or `default` of a `switch`.
    fn is_label(&self, text: &[u8]) -> bool {
        self.switch
            && [&b"case"[..], b"default", b"@unknown"]
                .iter()
                .any(|word| starts_with_word(text, word))
    }

    /// Starts a statement or element, on a line indented to `indent`.
    fn start(&mut self, indent: usize, label: bool) {
        self.last = Last::Start;
        self.statement = indent;
        self.part = None;
        self.chain = None;
        self.chained = false;
        self.header = false;
        self.switches = false;
        self.label = label;
        self.cases |= label;
    }
}

/// How a line starts, as far as where it goes is told by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// It closes the bracket at hand.
    Close,
    /// It starts a statement or element.
    Start,
    /// It goes on, with the statement's first line.
    With,
    /// It goes on, one level in.
    In,
    /// It goes on with a chain.
    Chain,
}

pub(super) struct Swift {
    settings: Settings,
    inside: Inside,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`](super::pass::MAX_DEPTH).
    deeper: usize,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    /// Where a bracket opened on the line at hand counts from: the line's indentation, or that
    /// of the line whose bracket closed on it.
    opens_at: usize,
    /// Whether a token came on the line at hand, or a string goes on to it.
    started: bool,
    /// Where a new line of the string at hand goes.
    text_at: usize,
    /// Whether the line before is a chain's, or starts with a closer, and nothing blank came
    /// since.
    may_chain: bool,
}

impl Lexer for Swift {
    const MORE: &'static [&'static str] = &[",", "+", "-", "*", "%", "=", "&&", "||", "??"];

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::new(Kind::File, 0)],
            deeper: 0,
            last_indent: 0,
            opens_at: 0,
            started: false,
            text_at: 0,
            may_chain: false,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        open.clear();
        open.push(Open::new(Kind::File, 0));
        *self = Self {
            settings,
            inside: Inside::Code,
            open,
            deeper: 0,
            last_indent: 0,
            opens_at: 0,
            started: false,
            text_at: 0,
            may_chain: false,
        };
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            Some(b'}') => true,
            Some(b'a'..=b't') => ITEM_WORDS.iter().any(|word| starts_with_word(line, word)),
            _ => false,
        }
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if matches!(line.trim_ascii_end().last(), Some(b'{' | b'[' | b'(')) {
            column = column.saturating_add(size);
        }
        if matches!(head.first(), Some(b'}' | b']' | b')')) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        self.inside != Inside::Code
    }

    fn line(&mut self, text: &str, indent: usize) {
        let head = text.trim_start_matches([' ', '\t', '\r']).as_bytes();
        let Some(&first) = head.first() else {
            self.may_chain = false;
            return;
        };
        self.last_indent = indent;
        self.opens_at = indent;
        self.text_at = indent;
        self.started = matches!(self.inside, Inside::Str(_) | Inside::Regex(_));
        self.may_chain = !self.started && matches!(first, b'.' | b'}' | b')' | b']');
        self.lex(text, indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            // The closing quotes' indentation is taken off each line, so a new one as deep as
            // the one before adds nothing to the text.
            Inside::Str(quote) if new && quote.triple => {
                return Some(Answer::Column(self.text_at));
            }
            Inside::Str(_) | Inside::Regex(_) => return Some(Answer::Keep),
            Inside::Comment { column, .. } => {
                let column = match head.first() {
                    Some(b'*') => column.saturating_add(1),
                    _ => self.last_indent,
                };
                return Some(Answer::Column(column));
            }
        }
        if self.deeper > 0 {
            return None;
        }
        let top = self.open.last()?;
        let text = head.text();
        Some(Answer::Column(self.column(top, self.join(top, text), text)))
    }
}

impl Swift {
    /// Where a line that starts with `text`, past its indentation, and does `join` goes.
    fn column(&self, top: &Open, join: Join, text: &[u8]) -> usize {
        let from = match top.last {
            Last::Part => top.statement,
            _ => top.part.unwrap_or(top.statement),
        };
        let past = from.saturating_add(self.settings.indent_size());
        match join {
            Join::Close => top.indent,
            Join::Start => self.rest(top, text),
            Join::With => top.statement,
            Join::In => past,
            Join::Chain => top.chain.unwrap_or(past),
        }
    }

    /// Where a statement or element that starts with `text` goes in `open`.
    fn rest(&self, open: &Open, text: &[u8]) -> usize {
        if open.kind == Kind::File {
            return 0;
        }
        if let Some(first) = open.first {
            return first;
        }
        // Before a `switch`'s first `case`, only one can follow.
        if open.is_label(text) || (open.switch && (!open.cases || is_directive(text))) {
            return open.indent;
        }
        open.indent.saturating_add(self.settings.indent_size())
    }

    /// What a line that starts with `text`, past its indentation, does after the tokens before.
    fn join(&self, top: &Open, text: &[u8]) -> Join {
        let word = |word: &[u8]| starts_with_word(text, word);
        match text.first() {
            None => {
                return match top.last {
                    Last::Operand if self.may_chain && top.chained => Join::Chain,
                    Last::GoesOn | Last::Part | Last::Dot => Join::In,
                    _ => Join::Start,
                };
            }
            Some(b'}' | b')' | b']') => return Join::Close,
            Some(b'>') if top.kind == Kind::Angle => return Join::Close,
            _ => {}
        }
        if is_directive(text) || top.is_label(text) || top.last == Last::Start {
            return Join::Start;
        }
        if text.starts_with(b"//") || text.starts_with(b"/*") {
            return match top.last {
                Last::GoesOn | Last::Part | Last::Dot => Join::In,
                // A line of the chain, taken out.
                _ if is_chain(comment_text(text)) => Join::Chain,
                _ => Join::Start,
            };
        }
        let own = (text.starts_with(b"{") && (top.header || top.last == Last::Operand))
            || word(b"else")
            || word(b"catch")
            || (word(b"where") && (top.header || top.label));
        if own {
            return Join::With;
        }
        if is_chain(text) {
            return Join::Chain;
        }
        let goes_on = !matches!(top.last, Last::Operand)
            || starts_with_operator(text)
            || [&b"as"[..], b"is", b"where", b"throws", b"rethrows"]
                .iter()
                .any(|it| word(it))
            || (top.header && word(b"async"));
        if goes_on { Join::In } else { Join::Start }
    }
}

/// A comment's text past what opens it.
fn comment_text(text: &[u8]) -> &[u8] {
    let marks = text
        .iter()
        .take_while(|byte| matches!(byte, b'/' | b'*' | b' ' | b'\t'))
        .count();
    &text[marks..]
}

/// Whether `text` starts with a member: `.name`, or one after `?` or `!`.
fn is_chain(text: &[u8]) -> bool {
    let text = match text.first() {
        Some(b'?' | b'!') => &text[1..],
        _ => text,
    };
    text.first() == Some(&b'.')
        && text
            .get(1)
            .is_some_and(|&byte| is_word_byte(byte) || byte == b'`')
}

/// Whether `text` starts with an operator between operands: one with a blank after it.
fn starts_with_operator(text: &[u8]) -> bool {
    let len = match text.first() {
        Some(b':') => 1,
        _ => operator_len(text),
    };
    len > 0 && matches!(text.get(len), None | Some(b' ' | b'\t' | b'\r'))
}

/// Whether `text` starts with `#if` or one of those that go with it.
fn is_directive(text: &[u8]) -> bool {
    text.first() == Some(&b'#') && DIRECTIVES.iter().any(|word| starts_with_word(text, word))
}

/// How long the operator `text` starts with is, or 0: a comment ends it, and only one that
/// starts with a `.` holds others.
fn operator_len(text: &[u8]) -> usize {
    let dots = text.starts_with(b"..");
    let mut len = 0;
    while let Some(&byte) = text.get(len) {
        let comment = byte == b'/' && matches!(text.get(len + 1), Some(b'/' | b'*'));
        let holds = matches!(
            byte,
            b'/' | b'='
                | b'-'
                | b'+'
                | b'!'
                | b'*'
                | b'%'
                | b'<'
                | b'>'
                | b'&'
                | b'|'
                | b'^'
                | b'~'
                | b'?'
        );
        if comment || !(holds || (dots && byte == b'.')) {
            break;
        }
        len += 1;
    }
    len
}
