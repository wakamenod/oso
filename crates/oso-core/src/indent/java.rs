//! Java's indentation rules (ADR 0356), as the language server's formatter writes at its default
//! settings, over the tokens their lexer (`scan`) finds: strings, characters and text blocks, `//`
//! and `/* */` comments, and the brackets `{ ( [`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A block's lines go one level past the statement that opens it, however many lines that took,
//!   and its `}` back there; a lambda's, an anonymous class's and a `switch` expression's, one
//!   level past the line its `{` is on.
//! - What goes on goes two levels in: a statement's next lines past its first, once however often
//!   it goes on, and what `(`, `[` or an array's `{` holds past the line it opens on. A closer on
//!   its own line goes back to that line, but a new line before one goes where the element or
//!   operand that a `,` or an operator asks for does.
//! - A body with no braces, of `if`, `else`, `for`, `while` or `do`, goes one level past its
//!   header, and an `else` to its own `if`.
//! - A `case` goes one level in from its `switch`, and its lines one more; what follows its `->`
//!   on the next line, one level past it.
//! - What an annotation is on goes with it, and a statement with its label.
//! - A line in a text block keeps its indentation; a new one takes the line before's. Inside a
//!   block comment, a line that starts with `*` goes one past the comment's opening column, and
//!   any other keeps its indentation; a new one takes the line before's.

mod scan;

use super::pass::{Head, Lexer, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `}` and `@`.
const ITEM_WORDS: [&[u8]; 11] = [
    b"abstract",
    b"class",
    b"enum",
    b"final",
    b"import",
    b"interface",
    b"non-sealed",
    b"package",
    b"public",
    b"record",
    b"sealed",
];

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    /// A `"""` text block, and where a bracket opened on its first line counts from: so does one
    /// opened after its end.
    Text {
        opens_at: usize,
    },
    /// A `/* */` comment opened at `column`.
    Comment {
        column: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The file itself, around every bracket.
    File,
    /// A `{` whose lines are statements or members.
    Block,
    /// An `enum`'s `{` before the `;` that ends its constants.
    Constants,
    /// An array's `{`.
    Array,
    Paren,
    Bracket,
}

/// The token before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing came of a statement or element yet: after an opener, a `;`, an element's `,` or a
    /// label's `:`.
    Start,
    /// The first word of a statement: a label's, if a `:` follows.
    First,
    /// A name, literal or closer.
    Operand,
    /// The `]` of an array's type, whose elements may follow.
    Square,
    /// An operator, or a word with more after it.
    GoesOn,
    /// `default`, before an annotation element's value or an interface's method.
    Default,
    /// A lambda's `->`.
    Arrow,
    /// The `@` of an annotation or a `.` in its name: a name follows.
    At,
    /// An annotation, with its arguments or not.
    Annotation,
    /// The `)` of an `if`, `for` or `while`, an `else` or `do`, or a `case`'s `->`: a body follows.
    Header,
    /// The `}` of a statement or member.
    BlockEnd,
}

/// What the `(` or `{` to come belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Nothing,
    /// The `(` of an `if`, `for` or `while`.
    Control,
    Switch,
    Enum,
}

/// What follows a bracket's closer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Operand,
    Square,
    Annotation,
    Header,
    BlockEnd,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what it holds counts from.
    indent: usize,
    after: After,
    last: Last,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    next: Next,
    /// Whether a statement or element started in it.
    begun: bool,
    /// Whether the statement at hand has a value begun: a `{` belongs to that.
    value: bool,
    /// Whether it is a `switch`'s body, whether a `case` came in it, and whether with `->`.
    switch: bool,
    cases: bool,
    arrows: bool,
    /// Whether the statement at hand is a `case` or `default` still without its `:` or `->`.
    label: bool,
}

impl Open {
    fn new(kind: Kind, indent: usize, after: After) -> Self {
        Self {
            kind,
            indent,
            after,
            last: Last::Start,
            statement: indent,
            next: Next::Nothing,
            begun: false,
            value: false,
            switch: false,
            cases: false,
            arrows: false,
            label: false,
        }
    }

    /// Whether its lines are statements or members.
    fn has_statements(&self) -> bool {
        matches!(self.kind, Kind::File | Kind::Block)
    }

    /// Whether, in a `(` or `[`, an element or operand is still to come after a `,` or an operator.
    fn expects_more(&self) -> bool {
        matches!(self.kind, Kind::Paren | Kind::Bracket)
            && self.begun
            && matches!(self.last, Last::Start | Last::GoesOn | Last::Arrow)
    }

    /// Whether a line that starts with `text` is a `case` or `default` of a `switch`.
    fn is_label(&self, text: &[u8]) -> bool {
        self.switch && (starts_with_word(text, b"case") || starts_with_word(text, b"default"))
    }

    /// Starts a statement or element, on a line indented to `indent`.
    fn start(&mut self, indent: usize, label: bool) {
        self.last = Last::Start;
        self.statement = indent;
        self.next = Next::Nothing;
        self.begun = true;
        self.value = false;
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
    /// It goes on, two levels in.
    In,
    /// It is a header's body.
    Body,
    /// The `else` of the `if` at this column.
    Else(usize),
}

pub(super) struct Java {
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
    /// Whether a token came on the line at hand, or a text block goes on to it.
    started: bool,
    /// Where a new line of the text block at hand goes.
    text_at: usize,
}

impl Lexer for Java {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::new(Kind::File, 0, After::Operand)],
            deeper: 0,
            ifs: Vec::new(),
            last_indent: 0,
            opens_at: 0,
            started: false,
            text_at: 0,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        let mut ifs = std::mem::take(&mut self.ifs);
        open.clear();
        ifs.clear();
        open.push(Open::new(Kind::File, 0, After::Operand));
        *self = Self {
            settings,
            inside: Inside::Code,
            open,
            deeper: 0,
            ifs,
            last_indent: 0,
            opens_at: 0,
            started: false,
            text_at: 0,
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
        self.text_at = indent;
        self.started = matches!(self.inside, Inside::Text { .. });
        self.lex(text, indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            // What the lines share is taken off each, so a new one as deep as the one before
            // adds nothing to the text.
            Inside::Text { .. } if new => return Some(Answer::Column(self.text_at)),
            Inside::Text { .. } => return Some(Answer::Keep),
            Inside::Comment { column } => {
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
            Join::Start => self.rest(top, text),
            Join::With => top.statement,
            Join::In => self.levels(top.statement, 2),
            Join::Body => self.levels(top.statement, 1),
            Join::Else(column) => column,
        }))
    }
}

impl Java {
    /// `count` levels past `column`.
    fn levels(&self, column: usize, count: usize) -> usize {
        column.saturating_add(self.settings.indent_size().saturating_mul(count))
    }

    /// Where a statement or element that starts with `text` goes in `open`.
    fn rest(&self, open: &Open, text: &[u8]) -> usize {
        let levels = match open.kind {
            Kind::File => return 0,
            Kind::Array | Kind::Paren | Kind::Bracket => 2,
            // After `case …:`; with `->`, or before the first, only another can follow.
            Kind::Block if open.switch && open.cases && !open.arrows && !open.is_label(text) => 2,
            Kind::Block | Kind::Constants => 1,
        };
        self.levels(open.indent, levels)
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
        if top.is_label(text) {
            return Join::Start;
        }
        let ended = matches!(top.last, Last::Start | Last::BlockEnd);
        if ended
            && starts_with_word(text, b"else")
            && let Some(column) = self.owner()
        {
            return Join::Else(column);
        }
        let block = text.first() == Some(&b'{');
        match top.last {
            Last::BlockEnd
                if [&b"catch"[..], b"finally", b"else"]
                    .iter()
                    .any(|word| starts_with_word(text, word)) =>
            {
                Join::With
            }
            Last::Start | Last::BlockEnd => Join::Start,
            Last::Header if block => Join::With,
            Last::Header => Join::Body,
            Last::Annotation => Join::With,
            Last::First | Last::Operand if block => Join::With,
            _ => Join::In,
        }
    }
}
