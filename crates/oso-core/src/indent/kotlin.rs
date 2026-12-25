//! Kotlin's indentation rules (ADR 0359), as its official conventions write it, over the tokens
//! their lexer (`scan`) finds: strings with their templates, characters, names in backticks, `//`
//! and nested `/* */` comments, and the brackets `{ ( [`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - Everything goes one level in: a block's lines, what a bracket holds, and the further lines of a
//!   statement, once however many there are. Nothing is lined up.
//! - No `;` ends a statement, so its line's end or the next line's start says whether it goes on:
//!   an operator, `,` or `=` before the break, or a `.`, `?.`, `?:`, `&&`, `||`, `:`, `=` or a word
//!   as `where` after it. In `(` and `[` it goes on until the `,`.
//! - A `}` goes back to where what its `{` belongs to starts, a declaration or an `if`, however
//!   many lines that took; any other closer, and a lambda's, to the line it opened on.
//! - What follows `=` or a `when`'s `->` on the next line starts a statement of its own there, and
//!   so does a body with no braces. An `else` goes to its own `if`.
//! - A property's `get` and `set` go one level in from it.
//! - A line in a raw string keeps its indentation; a new one takes the line before's. Inside a
//!   block comment, a line that starts with `*` goes one past the comment's opening column, and
//!   any other keeps its indentation; a new one takes the line before's.

mod scan;

use super::pass::{Head, Lexer, is_word_byte, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `}` and `@`.
const ITEM_WORDS: [&[u8]; 15] = [
    b"abstract",
    b"class",
    b"data",
    b"enum",
    b"fun",
    b"import",
    b"inline",
    b"interface",
    b"internal",
    b"object",
    b"open",
    b"package",
    b"private",
    b"public",
    b"sealed",
];

/// The words that may stand before an accessor's `get` or `set`, or before `constructor`.
const MODIFIERS: [&[u8]; 6] = [
    b"private",
    b"protected",
    b"internal",
    b"public",
    b"override",
    b"inline",
];

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    /// A `"""` string, and where a bracket opened on its first line counts from: so does one
    /// opened after its end.
    Raw {
        opens_at: usize,
    },
    /// `/* */` comments, `depth` of them, the first opened at `column`.
    Comment {
        column: usize,
        depth: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The file itself, around every bracket.
    File,
    /// A `{`: its lines are statements, members or an `enum`'s entries.
    Block,
    /// A `when`'s `{`, whose lines are branches.
    When,
    /// A `do`'s `{`, which a `while` follows.
    Do,
    /// A `(` or `[`.
    Paren,
    /// The `(` of an `if`, `for` or `while`.
    Control,
}

/// The token before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing came of a statement or element yet: after an opener, a `;`, an element's `,` or a
    /// lambda's `->`.
    Start,
    /// A name, literal or closer: a statement may end here.
    Operand,
    /// An operator, or a word with more after it.
    GoesOn,
    /// A `.`, `?.` or `::`: a name follows.
    Dot,
    /// A `=` or a branch's `->`: a value follows, a statement of its own.
    Assign,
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
    last: Last,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    /// Where the declaration or `if` at hand starts, if there is one: the `{` to come, or a body
    /// with no braces, belongs to it.
    header: Option<usize>,
    /// Whether that is a class's, whose constructor may follow on the next line.
    class: bool,
    /// What the `{` to come is.
    block: Kind,
    /// Whether the word before was an `if`, `for` or `while`, whose `(` follows.
    control: bool,
    /// The column of the property whose `get` or `set` may follow.
    property: Option<usize>,
    /// Whether a statement or element started in it.
    begun: bool,
    /// Whether it is an annotation's `(`.
    annotation: bool,
}

impl Open {
    fn new(kind: Kind, indent: usize) -> Self {
        Self {
            kind,
            indent,
            last: Last::Start,
            statement: indent,
            header: None,
            class: false,
            block: Kind::Block,
            control: false,
            property: None,
            begun: false,
            annotation: false,
        }
    }

    /// Whether a line's end may end a statement in it.
    fn has_statements(&self) -> bool {
        !matches!(self.kind, Kind::Paren | Kind::Control)
    }

    /// Whether, in a `(` or `[`, an element or operand is still to come after a `,` or an operator.
    fn expects_more(&self) -> bool {
        !self.has_statements()
            && self.begun
            && matches!(
                self.last,
                Last::Start | Last::GoesOn | Last::Dot | Last::Assign
            )
    }

    /// Starts a statement or element, on a line indented to `indent`.
    fn start(&mut self, indent: usize) {
        self.last = Last::Start;
        self.statement = indent;
        self.header = None;
        self.class = false;
        self.block = Kind::Block;
        self.control = false;
        self.begun = true;
    }
}

/// How a line starts, as far as where it goes is told by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// It closes the bracket at hand.
    Close,
    /// It starts a statement or element.
    Start,
    /// It goes on, at this column.
    With(usize),
    /// It goes on, one level in.
    In,
    /// It is a body or a value, a statement one level in from this column.
    Body(usize),
    /// The `else` of the `if` at this column.
    Else(usize),
    /// A `get` or `set` of the property at this column.
    Accessor(usize),
    /// What the annotation before is of, at its column.
    Annotated,
}

pub(super) struct Kotlin {
    settings: Settings,
    inside: Inside,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`](super::pass::MAX_DEPTH).
    deeper: usize,
    /// The `if`s an `else` may still follow: how many brackets are open around each, and its
    /// column.
    ifs: Vec<(usize, usize)>,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    /// Where a bracket opened on the line at hand counts from: the line's indentation, or that
    /// of the line whose bracket closed on it.
    opens_at: usize,
    /// Whether a token came on the line at hand, or a raw string goes on to it.
    started: bool,
    /// Where a new line of the raw string at hand goes.
    raw_at: usize,
}

impl Lexer for Kotlin {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::new(Kind::File, 0)],
            deeper: 0,
            ifs: Vec::new(),
            last_indent: 0,
            opens_at: 0,
            started: false,
            raw_at: 0,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        let mut ifs = std::mem::take(&mut self.ifs);
        open.clear();
        ifs.clear();
        open.push(Open::new(Kind::File, 0));
        *self = Self {
            settings,
            inside: Inside::Code,
            open,
            deeper: 0,
            ifs,
            last_indent: 0,
            opens_at: 0,
            started: false,
            raw_at: 0,
        };
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            Some(b'}' | b'@') => true,
            Some(b'a'..=b's') => ITEM_WORDS.iter().any(|word| starts_with_word(line, word)),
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
        if text.trim_start_matches([' ', '\t', '\r']).is_empty() {
            return;
        }
        self.last_indent = indent;
        self.opens_at = indent;
        self.raw_at = indent;
        self.started = matches!(self.inside, Inside::Raw { .. });
        self.lex(text, indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            Inside::Raw { .. } if new => return Some(Answer::Column(self.raw_at)),
            Inside::Raw { .. } => return Some(Answer::Keep),
            Inside::Comment { column, .. } => {
                return Some(match head.first() {
                    Some(b'*') => Answer::Column(column.saturating_add(1)),
                    // A drawing or a list keeps the shape it was given.
                    Some(_) if !new => Answer::Keep,
                    _ => Answer::Column(self.last_indent),
                });
            }
        }
        if self.deeper > 0 {
            return None;
        }
        let top = self.open.last()?;
        let mut text = head.text();
        // `RET` before the `)` typed with its `(`, where a `,` or an operator says more comes.
        if new && top.expects_more() && matches!(text.first(), Some(b')' | b']')) {
            text = b"";
        }
        Some(Answer::Column(match self.join(top, text) {
            Join::Close => top.indent,
            Join::Start => self.rest(top),
            Join::With(column) | Join::Else(column) => column,
            Join::Annotated => top.statement,
            Join::In => self.level(top.statement),
            Join::Body(column) | Join::Accessor(column) => self.level(column),
        }))
    }
}

/// `text` past the modifiers it starts with, and the blanks after them.
fn past_modifiers(mut text: &[u8]) -> &[u8] {
    while let Some(word) = MODIFIERS.iter().find(|word| starts_with_word(text, word)) {
        text = text[word.len()..].trim_ascii_start();
    }
    text
}

/// Whether `text` starts with an accessor: `get()` or `set(value)` with its body, or either
/// alone. A call of a function by such a name has none.
fn is_accessor(text: &[u8]) -> bool {
    let text = past_modifiers(text);
    if !starts_with_word(text, b"get") && !starts_with_word(text, b"set") {
        return false;
    }
    let after = text[3..].trim_ascii();
    if after.is_empty() || after.starts_with(b"//") {
        return true;
    }
    if after[0] != b'(' {
        return false;
    }
    let Some(close) = after.iter().position(|&byte| byte == b')') else {
        return false;
    };
    matches!(
        after[close + 1..].trim_ascii_start().first(),
        Some(b'=' | b'{' | b':')
    )
}

/// Whether a statement that could end before a line goes on with it, as the line starts with
/// `text`.
fn goes_on(text: &[u8]) -> bool {
    match text {
        [b'?', b'.' | b':', ..] | [b'&', b'&', ..] | [b'|', b'|', ..] => true,
        [b'.' | b':' | b'=', ..] => true,
        _ => [&b"as"[..], b"by", b"where"]
            .iter()
            .any(|word| starts_with_word(text, word) && text.get(word.len()) != Some(&b'(')),
    }
}

impl Kotlin {
    /// One level past `column`.
    fn level(&self, column: usize) -> usize {
        column.saturating_add(self.settings.indent_size())
    }

    /// Where a statement or element goes in `open`.
    fn rest(&self, open: &Open) -> usize {
        match open.kind {
            Kind::File => 0,
            _ => self.level(open.indent),
        }
    }

    /// The column of the `if` an `else` here belongs to.
    fn owner(&self) -> Option<usize> {
        let &(depth, column) = self.ifs.last()?;
        (depth == self.open.len()).then_some(column)
    }

    /// What a line that starts with `text`, past its indentation, does after the tokens before.
    fn join(&self, top: &Open, text: &[u8]) -> Join {
        if matches!(text.first(), Some(b'}' | b')' | b']')) {
            return Join::Close;
        }
        let block = text.first() == Some(&b'{');
        match top.last {
            Last::Annotation => return Join::Annotated,
            Last::Assign => return Join::Body(top.statement),
            Last::Header if block => return Join::With(top.header.unwrap_or(top.statement)),
            Last::Header => return Join::Body(top.header.unwrap_or(top.statement)),
            _ => {}
        }
        if text.starts_with(b"->") || (text.first() == Some(&b'>') && top.has_statements()) {
            return Join::With(top.statement);
        }
        if starts_with_word(text, b"else")
            && !text[4..].trim_ascii_start().starts_with(b"->")
            && let Some(column) = self.owner()
        {
            return Join::Else(column);
        }
        match top.last {
            // A condition's lines are all one level in from what it is of.
            Last::Start => self.first(top, text),
            _ if top.kind == Kind::Control => Join::Start,
            Last::GoesOn | Last::Dot => Join::In,
            _ if !top.has_statements() => Join::In,
            _ if goes_on(text) => Join::In,
            _ if block => Join::With(top.header.unwrap_or(top.statement)),
            _ if starts_with_word(text, b"catch") || starts_with_word(text, b"finally") => {
                Join::With(top.statement)
            }
            Last::DoEnd if starts_with_word(text, b"while") => Join::With(top.statement),
            _ if top.class && starts_with_word(past_annotation(text), b"constructor") => Join::In,
            _ => self.first(top, text),
        }
    }

    /// A line that starts something: a property's accessor, or a statement or element.
    fn first(&self, top: &Open, text: &[u8]) -> Join {
        match top.property {
            Some(column) if is_accessor(past_annotation(text)) => Join::Accessor(column),
            _ => Join::Start,
        }
    }
}

/// `text` past an annotation, if it starts with one, and past modifiers.
fn past_annotation(text: &[u8]) -> &[u8] {
    let Some(name) = text.strip_prefix(b"@") else {
        return past_modifiers(text);
    };
    let len = name
        .iter()
        .take_while(|&&byte| is_word_byte(byte) || byte == b'.')
        .count();
    let mut rest = &name[len..];
    if rest.first() == Some(&b'(') {
        // Its arguments, when they close on the line; a bracket in a string there is not told apart.
        let mut depth = 0_usize;
        let close = rest.iter().position(|&byte| {
            depth = match byte {
                b'(' => depth + 1,
                b')' => depth - 1,
                _ => depth,
            };
            depth == 0
        });
        rest = close.map_or(b"", |close| &rest[close + 1..]);
    }
    past_modifiers(rest.trim_ascii_start())
}
