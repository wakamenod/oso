//! Groovy's indentation rules (ADR 0363), as Gradle's own examples are written, over the pieces
//! `crate::groovy` reads.
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - Everything goes one level in: a block's or a closure's lines, what a bracket holds, and the
//!   further lines of a statement, once however many there are. Nothing is lined up. A `case` goes one
//!   level in from its `switch`, and its lines one more. After a label, [`label`] tells.
//! - No `;` ends a statement, so its line's end or the next line's start says whether it goes on: an
//!   operator, a `,` or a word as `extends` before the break, or a `.`, `?`, `:`, `&&`, `||` or such a
//!   word after it. In `(` and `[` it goes on until the `,`.
//! - A `}` goes back to where what its `{` belongs to starts, a class, a method or an `if`, however many
//!   lines that took; any other closer, and a closure's, to the line it opened on.
//! - A body with no braces is a statement of its own, one level in. An `else` goes to its own `if`.
//! - A line in a string over lines keeps its indentation; a new one takes the line before's. So does
//!   one in a block comment, but one that starts with `*` goes one past the comment's opening column.

use std::ops::Range;

mod label;

use self::label::{Labelled, is_case, is_label};
use super::pass::{Columns, Head, Lexer, MAX_DEPTH, measure, starts_with_word};
use super::{Answer, Settings};
use crate::groovy::{State, Token};

/// The words a line starts with at column 0 that make it an anchor, beside `}` and `@`.
const ITEM_WORDS: [&[u8]; 20] = [
    b"abstract",
    b"allprojects",
    b"android",
    b"buildscript",
    b"class",
    b"configurations",
    b"def",
    b"dependencies",
    b"enum",
    b"import",
    b"interface",
    b"package",
    b"pipeline",
    b"plugins",
    b"private",
    b"public",
    b"repositories",
    b"subprojects",
    b"task",
    b"tasks",
];

/// The words a statement goes on with, before a line's end or after it.
const BETWEEN: [&[u8]; 6] = [
    b"as",
    b"extends",
    b"implements",
    b"in",
    b"instanceof",
    b"throws",
];

/// What a bracket is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The file itself, around every bracket.
    File,
    /// A `{`: its lines are statements or members.
    Block,
    /// An `enum`'s `{`: a `,` ends a name in it.
    Enum,
    /// A `switch`'s `{`.
    Switch,
    /// A `do`'s `{`, which a `while` follows.
    Do,
    /// A `(` or `[`.
    List,
    /// The `(` of an `if`, `for`, `while` or `switch`.
    Control,
}

/// The piece before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing came of a statement or element yet.
    Start,
    /// A name, a value or a closer: a statement may end here.
    Operand,
    /// A sign, or a word with more after it.
    GoesOn,
    /// The `)` of an `if`, `for` or `while`, or an `else` or `do`: a body follows.
    Header,
    /// The `}` of a `do`.
    DoEnd,
    /// An annotation: what it is of follows, on this line or in the next one's same column.
    Annotation,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what it holds counts from.
    indent: usize,
    /// Where a bracket opened on the line of its closer counts from.
    opens_at: usize,
    last: Last,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    /// Where the class, the method or the `if` at hand starts, if there is one: the `{` to come, or a
    /// body with no braces, belongs to it.
    header: Option<usize>,
    /// What the `{` to come is.
    block: Kind,
    /// Whether the word before was an `if`, `for`, `while` or `switch`, whose `(` follows.
    control: bool,
    /// Whether the statement is a `do`'s `while`, which has no body.
    no_body: bool,
    /// Whether the statement is an `import` or a `package`, which its line ends.
    import: bool,
    /// Whether the statement is a `case`, up to its `:`.
    case: bool,
    /// Whether all there is of the statement is a name before a `:`.
    label: bool,
    /// Whether a `case` came in it.
    cased: bool,
    /// The label the statement at hand is after, if one came in it.
    labelled: Option<Labelled>,
    /// Whether a statement or element started in it.
    begun: bool,
}

impl Open {
    fn new(kind: Kind, indent: usize, opens_at: usize) -> Self {
        Self {
            kind,
            indent,
            opens_at,
            last: Last::Start,
            statement: indent,
            header: None,
            block: Kind::Block,
            control: false,
            no_body: false,
            import: false,
            case: false,
            label: false,
            cased: false,
            labelled: None,
            begun: false,
        }
    }

    /// Whether a line's end may end a statement in it.
    fn has_statements(&self) -> bool {
        !matches!(self.kind, Kind::List | Kind::Control)
    }

    /// Whether, in a `(` or `[`, an element or an operand is still to come after a `,` or a sign.
    fn expects_more(&self) -> bool {
        !self.has_statements() && self.begun && matches!(self.last, Last::Start | Last::GoesOn)
    }

    /// Starts a statement or element, on a line indented to `indent`.
    fn start(&mut self, indent: usize) {
        *self = Self {
            statement: indent,
            begun: true,
            cased: self.cased,
            labelled: self.labelled,
            ..Self::new(self.kind, self.indent, self.opens_at)
        };
    }
}

/// How a line starts, as far as where it goes is told by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// It closes the bracket at hand.
    Close,
    /// It starts a statement or element.
    Start,
    /// It is a `case` or a `default`.
    Case,
    /// It goes on, at this column.
    With(usize),
    /// It goes on, one level in.
    In,
    /// It is a body, a statement one level in from this column.
    Body(usize),
    /// The `else` of the `if` at this column.
    Else(usize),
}

pub(super) struct Groovy {
    settings: Settings,
    state: State,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// The `if`s an `else` may still follow: how many brackets are open around each, and its column.
    ifs: Vec<(usize, usize)>,
    /// How many `${` are open: what they hold is their string's.
    holes: usize,
    /// The indentation of the nearest line before that is not blank.
    last_indent: usize,
    /// Where a bracket opened on the line at hand counts from: the line's indentation, or that of the
    /// line whose bracket closed on it.
    opens_at: usize,
    /// The column of the block comment at hand.
    comment: usize,
    /// The column the line at hand is written at.
    written: usize,
}

impl Lexer for Groovy {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            open: vec![Open::new(Kind::File, 0, 0)],
            deeper: 0,
            ifs: Vec::new(),
            holes: 0,
            last_indent: 0,
            opens_at: 0,
            comment: 0,
            written: 0,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        let mut ifs = std::mem::take(&mut self.ifs);
        open.clear();
        ifs.clear();
        open.push(Open::new(Kind::File, 0, 0));
        *self = Self {
            settings,
            state: State::default(),
            open,
            deeper: 0,
            ifs,
            holes: 0,
            last_indent: 0,
            opens_at: 0,
            comment: 0,
            written: 0,
        };
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            // Not a `do`'s end, whose `while` has no body.
            Some(b'}') => !starts_with_word(line[1..].trim_ascii_start(), b"while"),
            Some(b'@') => true,
            Some(b'a'..=b't') => ITEM_WORDS.iter().any(|word| starts_with_word(line, word)),
            _ => false,
        }
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        let line = line.trim_ascii_end();
        if matches!(line.last(), Some(b'{' | b'[' | b'(')) || line.ends_with(b"->") {
            column = column.saturating_add(size);
        }
        if matches!(head.first(), Some(b'}' | b']' | b')')) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        self.state.is_in_comment() || self.state.is_in_string()
    }

    fn is_in_comment(&self) -> bool {
        self.state.is_in_comment()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            return;
        }
        let in_string = self.state.is_in_string();
        self.last_indent = indent;
        self.written = written.column;
        if !in_string {
            self.opens_at = indent;
            self.holes = 0;
        }
        let mut columns = Columns::new(text, written.bytes, indent, self.settings.tab_width());
        // The line's first piece that is no comment tells how it joins what is before it.
        let mut joined = in_string;
        let mut state = self.state;
        state.read(text, |range, token| {
            if token == Token::Comment {
                if text[range.clone()].starts_with("/*") {
                    self.comment = columns.at(range.start);
                }
                return;
            }
            if !std::mem::replace(&mut joined, true) {
                self.joins(&text.as_bytes()[range.start..], indent);
            }
            self.piece(text.as_bytes(), range, token);
        });
        self.state = state;
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.state.is_in_comment() {
            return Some(head.in_comment(new, Some(self.comment), self.last_indent));
        }
        if self.state.is_in_string() {
            return Some(if new {
                Answer::Column(self.last_indent)
            } else {
                Answer::Keep
            });
        }
        if self.deeper > 0 {
            return None;
        }
        let top = self.open.last()?;
        let mut text = head.text();
        // `RET` before the `)` typed with its `(`, where a `,` or a sign says more comes.
        if new && top.expects_more() && matches!(text.first(), Some(b')' | b']')) {
            text = b"";
        }
        Some(Answer::Column(match self.join(top, text) {
            Join::Close => top.indent,
            Join::Start => match top.labelled.filter(|_| !is_label(text)) {
                Some(labelled) if new => labelled.new_line(),
                Some(labelled) => labelled.existing(head.column(), self.settings.indent_size()),
                None if top.kind == Kind::File => 0,
                None if top.cased => self.level(self.level(top.indent)),
                None => self.level(top.indent),
            },
            Join::Case => self.level(top.indent),
            Join::With(column) | Join::Else(column) => column,
            Join::In => self.level(top.statement),
            Join::Body(column) => self.level(column),
        }))
    }
}

/// Whether a statement that could end before a line goes on with it, as the line starts with `text`.
fn goes_on(text: &[u8]) -> bool {
    match text {
        [b'.' | b'?' | b':' | b'=', ..] | [b'&', b'&', ..] | [b'|', b'|', ..] => true,
        [b'*', b'.', ..] => true,
        _ => BETWEEN.iter().any(|word| starts_with_word(text, word)),
    }
}

impl Groovy {
    /// One level past `column`.
    fn level(&self, column: usize) -> usize {
        column.saturating_add(self.settings.indent_size())
    }

    /// The column of the `if` an `else` here belongs to.
    fn owner(&self) -> Option<usize> {
        let &(depth, column) = self.ifs.last()?;
        (depth == self.open.len()).then_some(column)
    }

    /// What a line that starts with `text`, past its indentation, does after the pieces before.
    fn join(&self, top: &Open, text: &[u8]) -> Join {
        if matches!(text.first(), Some(b'}' | b')' | b']')) {
            return Join::Close;
        }
        let block = text.first() == Some(&b'{');
        let header = top.header.unwrap_or(top.statement);
        match top.last {
            Last::Annotation => return Join::With(top.statement),
            Last::Header if block => return Join::With(header),
            Last::Header => return Join::Body(header),
            _ => {}
        }
        if starts_with_word(text, b"else")
            && let Some(column) = self.owner()
        {
            return Join::Else(column);
        }
        if top.kind == Kind::Switch && is_case(text) {
            return Join::Case;
        }
        match top.last {
            Last::Start => Join::Start,
            // A condition's lines are all one level in from what it is of.
            _ if top.kind == Kind::Control => Join::Start,
            Last::GoesOn => Join::In,
            _ if !top.has_statements() || goes_on(text) => Join::In,
            _ if block => Join::With(header),
            _ if starts_with_word(text, b"catch") || starts_with_word(text, b"finally") => {
                Join::With(top.statement)
            }
            Last::DoEnd if starts_with_word(text, b"while") => Join::With(top.statement),
            _ => Join::Start,
        }
    }

    /// Goes on to a line that starts with `text`, indented to `indent`.
    fn joins(&mut self, text: &[u8], indent: usize) {
        let depth = self.open.len();
        let Some(&top) = self.open.last().filter(|_| self.deeper == 0) else {
            return;
        };
        let join = self.join(&top, text);
        if matches!(join, Join::Start | Join::Case) {
            // No `else` can follow a statement that another came after.
            while self.ifs.pop_if(|&mut (at, _)| at >= depth).is_some() {}
        }
        if let (Some(top), Join::Start | Join::Case | Join::Body(_) | Join::Else(_)) =
            (self.open.last_mut(), join)
        {
            top.start(indent);
            top.case = join == Join::Case;
            top.cased |= top.case;
            match (join, &mut top.labelled) {
                (Join::Case, labelled) => *labelled = None,
                (Join::Start, Some(labelled)) if !is_label(text) => labelled.starts(indent),
                _ => {}
            }
        }
    }

    fn piece(&mut self, line: &[u8], range: Range<usize>, token: Token) {
        let text = &line[range.clone()];
        if token == Token::Interpolation {
            match text {
                b"${" => self.holes += 1,
                b"}" => self.holes = self.holes.saturating_sub(1),
                _ => {}
            }
        }
        if self.holes > 0 {
            return;
        }
        match token {
            Token::Open(_) => self.opens(text),
            Token::Close(_) => self.closes(),
            _ if self.deeper > 0 => {}
            Token::Keyword => self.word(text),
            _ => {
                let opens_at = self.opens_at;
                let Some(top) = self.open.last_mut() else {
                    return;
                };
                let first = top.last == Last::Start;
                let after = &line[..range.start];
                top.begun = true;
                top.control = false;
                top.last = match token {
                    Token::Semicolon => {
                        top.start(opens_at);
                        return;
                    }
                    Token::Comma if !top.has_statements() || top.kind == Kind::Enum => Last::Start,
                    Token::Annotation if matches!(top.last, Last::Start | Last::Annotation) => {
                        Last::Annotation
                    }
                    Token::Operator => match text {
                        // A label's, or a `case`'s.
                        b":" if top.has_statements() && (top.label || top.case) => {
                            if top.label {
                                top.labelled = Some(Labelled::new(top.statement, self.written));
                            }
                            top.case = false;
                            Last::Start
                        }
                        // A closure's names end, or a `case`'s values.
                        b"->" if top.has_statements() => {
                            top.case = false;
                            Last::Start
                        }
                        b"+" | b"-" if after.ends_with(text) => Last::Operand,
                        b"*" if top.import => Last::Operand,
                        _ => Last::GoesOn,
                    },
                    Token::Comma | Token::Equals => Last::GoesOn,
                    _ => Last::Operand,
                };
                top.label = first && token == Token::Key;
            }
        }
    }

    /// A keyword at hand.
    fn word(&mut self, word: &[u8]) {
        let depth = self.open.len();
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let last = top.last;
        top.begun = true;
        top.control = false;
        top.label = false;
        top.last = Last::Operand;
        match word {
            b"if" | b"for" | b"while" | b"switch" => {
                // An `else if` is at its `else`'s column.
                let column = (top.header.filter(|_| last == Last::Header)).unwrap_or(top.statement);
                top.no_body = word == b"while" && last == Last::DoEnd;
                top.header = (!top.no_body).then_some(column);
                top.control = true;
                if word == b"switch" {
                    top.block = Kind::Switch;
                }
                if word == b"if" && self.ifs.len() < MAX_DEPTH {
                    self.ifs.push((depth, column));
                }
            }
            b"else" => {
                let column = (self.ifs.pop_if(|&mut (at, _)| at == depth)).map(|one| one.1);
                top.header = Some(column.unwrap_or(top.statement));
                top.last = Last::Header;
            }
            b"do" => {
                top.header = Some(top.statement);
                top.block = Kind::Do;
                top.last = Last::Header;
            }
            b"class" | b"interface" | b"enum" | b"trait" => {
                top.header = Some(top.statement);
                if word == b"enum" {
                    top.block = Kind::Enum;
                }
            }
            b"import" | b"package" => top.import = true,
            b"throws" => {
                top.header = Some(top.statement);
                top.last = Last::GoesOn;
            }
            b"new" | b"assert" => top.last = Last::GoesOn,
            _ if BETWEEN.contains(&word) => top.last = Last::GoesOn,
            _ => {}
        }
    }

    fn opens(&mut self, text: &[u8]) {
        if self.deeper > 0 || self.open.len() >= MAX_DEPTH {
            self.deeper += 1;
            return;
        }
        let opens_at = self.opens_at;
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.begun = true;
        top.label = false;
        let control = std::mem::take(&mut top.control);
        let (kind, indent) = if text == b"{" {
            let indent = top.header.take().unwrap_or(opens_at);
            (std::mem::replace(&mut top.block, Kind::Block), indent)
        } else if control {
            (Kind::Control, opens_at)
        } else {
            (Kind::List, opens_at)
        };
        self.open.push(Open::new(kind, indent, opens_at));
    }

    fn closes(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self.open.len() == 1 {
            return;
        }
        let Some(closed) = self.open.pop() else {
            return;
        };
        self.opens_at = closed.opens_at;
        let depth = self.open.len();
        while self.ifs.pop_if(|&mut (at, _)| at > depth).is_some() {}
        if let Some(top) = self.open.last_mut() {
            top.last = match closed.kind {
                Kind::Control if !top.no_body => Last::Header,
                Kind::Do => Last::DoEnd,
                // An annotation's `(…)`.
                Kind::List if top.last == Last::Annotation => Last::Annotation,
                _ => Last::Operand,
            };
        }
    }
}
