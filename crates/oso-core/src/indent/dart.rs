//! Dart's indentation rules (ADR 0343), as `dart format` writes since language version 3.8,
//! over the tokens their lexer (`scan`) finds: strings of one line and of several, raw or with
//! `${…}` in them, `//` and nested `/* */` comments, and the brackets `{ ( [`, with a `<` that
//! ends its line.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A bracket that ends its line takes what it holds one level in, and its closer back. One
//!   that does not end its line leaves a block or list opened after it where it is itself:
//!   `f(() {` takes its body one level in. A `{` or `[` that ends a parameter's line, as in
//!   `f(\n  a, {`, opens the optional ones, which stay with the others.
//! - A statement that goes on goes two levels in, and by the operators' precedence (`join`): the
//!   operands of one operator sit together, and one inside another goes two levels further. After
//!   a `=`, `=>` or `name:` that ends its line, the operands line up with the first one.
//! - A `?` and its `:` sit together, and what follows them counts from past them. A chain's `.`
//!   goes two levels in, a cascade's `..` one.
//! - A `switch`'s `case` goes one level in and its lines one more; a switch expression's body
//!   after `=>` one level past its pattern, whose `||` operands sit together.
//! - A constructor's `:` goes one level in, or stays after its `)`, and its later initializers
//!   line up with the first. A class's clauses go two levels in, and their lists two more.
//! - A body with no braces, of `if`, `else`, `for` or `while`, goes one level past its header.
//! - A line inside a string keeps its indentation. Inside a block comment, a line that starts
//!   with `*` goes one past the comment's opening column, and any other to the indentation of the
//!   line before.

mod join;
mod scan;
mod token;

use super::pass::{Head, Lexer, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `}` and `@`.
const ITEM_WORDS: [&[u8]; 18] = [
    b"abstract",
    b"base",
    b"class",
    b"const",
    b"enum",
    b"export",
    b"extension",
    b"external",
    b"final",
    b"import",
    b"interface",
    b"late",
    b"library",
    b"mixin",
    b"part",
    b"sealed",
    b"typedef",
    b"void",
];

/// A string's quote, and whether it is raw and closed by three quotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Quote {
    byte: u8,
    raw: bool,
    triple: bool,
}

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    Str(Quote),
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
    /// A `{` whose lines are statements or members.
    Block,
    /// A `{` whose lines are elements, ending with `,`: a map, a set, optional parameters, an
    /// enum's values, a switch expression.
    Elements,
    Paren,
    Bracket,
    /// A `<` that ends its line, and those inside it.
    Angle,
    /// The `${` of a string, which goes on after its `}`.
    Interpolation(Quote),
}

/// How tightly what a line goes on with binds, the loosest first: a looser one ends the
/// tighter ones open before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Binding {
    /// A class's or an import's clause, a pattern's `when`, a constructor's `:`.
    Clause,
    /// What goes on after a `,` that ends no element: declared names, a clause's types.
    List,
    /// What follows `=`, `=>` or `name:`.
    Value,
    Cascade,
    /// A `?` or its `:`.
    Conditional,
    /// What follows a `?` or `:` on its line.
    Branch,
    IfNull,
    Or,
    And,
    Equality,
    Relational,
    /// An `is` or `as`.
    TypeTest,
    BitOr,
    BitXor,
    BitAnd,
    Shift,
    Additive,
    Multiplicative,
    /// A chain's `.` or `?.`.
    Chain,
    /// A string after a string.
    Adjacent,
    /// A line that goes on with no operator to tell how.
    Bare,
}

/// A place the statement at hand goes on at, inside the ones before it.
#[derive(Clone, Copy, Debug)]
struct Level {
    binding: Binding,
    column: usize,
    /// Of a value, whether its operators line up with its first line; of a conditional, whether
    /// its `:` is still to come.
    open: bool,
}

/// The token before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// The bracket itself: nothing came in it yet.
    Opener,
    /// The line at hand started a statement or element, or goes on with one.
    LineStart,
    Semicolon,
    Comma,
    /// The `}` of a block.
    BlockEnd,
    /// The `:` of a `case`, a `default` or a statement's label.
    LabelEnd,
    /// The `)` of an `if`, `for` or `while`, or an `else`: a body follows.
    Header,
    /// The `)` of a `switch`: its `{` follows.
    SwitchHeader,
    Operator(Binding),
    /// `=`, `=>` or a name's `:`.
    Assign,
    /// The `=>` after a switch expression's pattern.
    CaseArrow,
    /// A clause's word, as `implements`: its types follow.
    ClauseWord,
    Str,
    AngleEnd,
    /// A name, number or closer: an operand ends.
    Operand,
    /// Anything an operand follows, as `return` or `!`.
    Prefix,
}

/// How far an annotation that starts the statement at hand has been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Annotation {
    None,
    /// After `@` or `.`: a name follows.
    Dot,
    Name,
    /// Past its arguments.
    Arguments,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what it holds counts from.
    indent: usize,
    /// Whether it ended its line, or no token came after it yet.
    split: bool,
    /// How many levels were open where it opened.
    levels: usize,
    last: Last,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    /// The indentation of the last `if`, for its `else`.
    condition: usize,
    /// `?`s on the line at hand whose `:` is still to come.
    conditions: u32,
    annotation: Annotation,
    /// Whether it is a `switch`'s body, and whether a `case` came in it.
    switch: bool,
    cases: bool,
    /// What closing it leaves, if its kind does not say: a header's end, or a statement's.
    closes: Option<Last>,
    /// What the next `(` in it leaves when it closes, after an `if`, `for`, `while` or `switch`.
    header: Option<Last>,
    /// Whether the statement at hand starts with `switch`, so that its `}` ends it.
    switches: bool,
    /// Whether it holds a call's arguments, and whether one before the one at hand is a string.
    call: bool,
    strings: bool,
    /// Whether the element at hand starts with a string.
    string: bool,
    /// Whether the statement at hand is a `case` or `default`, is an `enum`'s, has initializers
    /// or a class's clauses, or had the `=>` after its pattern.
    label: bool,
    values: bool,
    heading: bool,
    arrow: bool,
    /// The tokens of the statement at hand, as far as two.
    tokens: u8,
}

impl Open {
    fn new(kind: Kind, indent: usize, levels: usize) -> Self {
        Self {
            kind,
            indent,
            split: true,
            levels,
            last: Last::Opener,
            statement: indent,
            condition: indent,
            conditions: 0,
            annotation: Annotation::None,
            switch: false,
            cases: false,
            closes: None,
            header: None,
            switches: false,
            call: false,
            strings: false,
            string: false,
            label: false,
            values: false,
            heading: false,
            arrow: false,
            tokens: 0,
        }
    }

    /// Whether a `,` ends what is at hand in it.
    fn has_elements(&self) -> bool {
        !matches!(self.kind, Kind::File | Kind::Block)
    }

    /// Whether the token before ended a statement or element.
    fn is_between(&self) -> bool {
        match self.last {
            Last::Opener | Last::Semicolon | Last::BlockEnd | Last::LabelEnd | Last::Header => true,
            Last::Comma => self.has_elements(),
            _ => false,
        }
    }

    /// Starts a statement or element, on the line of the one before or on its own.
    fn start(&mut self) {
        self.conditions = 0;
        self.header = None;
        self.switches = false;
        self.string = false;
        self.annotation = Annotation::None;
        self.label = false;
        self.values = false;
        self.heading = false;
        self.arrow = false;
        self.tokens = 0;
    }
}

pub(super) struct Dart {
    settings: Settings,
    inside: Inside,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`](super::pass::MAX_DEPTH).
    deeper: usize,
    /// Where the statements of the brackets open go on, each bracket's after those of the one
    /// around it.
    levels: Vec<Level>,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    /// Whether a token came on the line at hand, or a string goes on to it.
    started: bool,
}

impl Lexer for Dart {
    const MORE: &'static [&'static str] =
        &[",", "+", "-", "*", "/", "%", "&", "|", "=", "=>", "??"];

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::new(Kind::File, 0, 0)],
            deeper: 0,
            levels: Vec::new(),
            last_indent: 0,
            started: false,
        }
    }

    fn reset(&mut self, settings: Settings) {
        self.settings = settings;
        self.inside = Inside::Code;
        self.open.clear();
        self.open.push(Open::new(Kind::File, 0, 0));
        self.deeper = 0;
        self.levels.clear();
        self.last_indent = 0;
        self.started = false;
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            Some(b'}' | b'@') => true,
            Some(b'a'..=b'v') => ITEM_WORDS.iter().any(|word| starts_with_word(line, word)),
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
        if text.trim_matches([' ', '\t', '\r']).is_empty() {
            return;
        }
        self.last_indent = indent;
        self.started = matches!(self.inside, Inside::Str(_));
        self.lex(text.as_bytes(), indent);
    }

    fn answer(&self, head: &Head, _new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            Inside::Str(_) => return Some(Answer::Keep),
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
        Some(Answer::Column(self.join(head.text()).column))
    }
}

impl Dart {
    /// The innermost bracket open, or the file.
    fn top(&self) -> Option<&Open> {
        self.open.last()
    }

    /// The levels of the statement at hand in the innermost bracket.
    fn levels_here(&self) -> &[Level] {
        let from = self.top().map_or(0, |open| open.levels);
        self.levels.get(from..).unwrap_or_default()
    }

    /// Where the part of the statement at hand counts from: its innermost level, or its first
    /// line's indentation.
    fn column_here(&self) -> usize {
        self.levels_here().last().map_or_else(
            || self.top().map_or(0, |open| open.statement),
            |level| level.column,
        )
    }

    /// How far a statement goes in where it goes on.
    fn continuation(&self) -> usize {
        self.settings.indent_size().saturating_mul(2)
    }
}
