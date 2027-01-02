//! C#'s indentation rules (ADR 0390), as .NET's own formatter writes at its default settings, over the tokens their
//! lexer (`scan`) finds: strings in all their forms, characters, comments, directives and the brackets `{ ( [`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - **Exact columns:** a block's lines go one level past the statement that opens it, and its `{` and `}` with that
//!   statement; so do the elements of an initializer, an `enum` and a `switch` expression. A `case` goes one level in
//!   from its `switch`, and its lines one more, but for a `{` that stands with its `case`. A body with no braces goes one level past its header, an `else` to its
//!   own `if`, a `using` right under a `using` with it, and what an attribute is on with the attribute.
//! - **Shape:** a line that goes on with a statement, or stands in `(` or `[`, keeps its distance from the line that the
//!   statement started on, and goes with it; one that stands no deeper than that goes one level in from there, or from
//!   the line that opened its bracket. A new line goes where such a line before it is, or one level in.
//! - A lambda's or an initializer's `{` on a line of its own goes with the line before it in the same bracket.
//! - **These stay as they are written:** a line in a string, with the one that ends it, a directive's, and a `goto`'s
//!   label.
//! - Of the branches of an `#if`, each starts from what stood before it, and what follows the `#endif` goes on from the
//!   first one.

mod scan;

use super::pass::{Head, Lexer, MAX_DEPTH, is_word_byte, measure, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `}` and `[`.
const ITEM_WORDS: [&[u8]; 14] = [
    b"abstract",
    b"class",
    b"delegate",
    b"enum",
    b"file",
    b"interface",
    b"internal",
    b"namespace",
    b"public",
    b"record",
    b"sealed",
    b"static",
    b"struct",
    b"using",
];

/// The most brackets open for which what stands before an `#if` is kept, and the most `#if`s it is kept for.
const MOST_KEPT: usize = 64;
const MOST_BRANCHES: usize = 16;

/// Where a line is written, and where the command puts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Place {
    written: usize,
    at: usize,
}

/// A string that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Text {
    /// How many quotes end it: one, or a raw string's three or more.
    quotes: usize,
    /// How many `{` open a hole in it; 0 if it has none.
    holes: usize,
    /// Whether `\` escapes, as in a plain string, which ends with its line.
    plain: bool,
    /// The line it started on.
    from: Place,
}

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    Text(Text),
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
    /// A `{` whose lines are elements.
    List,
    /// A `(` or `[`.
    Group,
    /// A hole in a string, which goes on after it.
    Hole(Text),
}

/// The token before, as far as the rules care, in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing came of a statement or element yet.
    Start,
    /// The first word of a statement: a label's, if a `:` follows.
    First,
    /// A name, literal or closer.
    Operand,
    /// An operator, or a word with more after it.
    GoesOn,
    /// `=>`.
    Arrow,
    /// An attribute's `]`.
    Attribute,
    /// The `)` of an `if` or its kin, an `else` or a `do`: a body follows.
    Header,
    /// The `}` of a statement or member.
    BlockEnd,
}

/// What the `(` or `{` to come belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Nothing,
    /// The `(` of an `if` or its kin.
    Control,
    /// A `switch` statement.
    Switch,
    /// An `enum`.
    Elements,
    /// A `delegate` in an expression.
    Delegate,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what its lines count from.
    from: Place,
    /// What its closer leaves in the bracket around it.
    after: Last,
    last: Last,
    /// The first line of the statement or element at hand; in a `(`, of the one around it.
    statement: Place,
    /// The last line that went on with it.
    latest: Option<Place>,
    next: Next,
    /// Whether the statement at hand has a value begun: a `{` belongs to that.
    value: bool,
    /// Whether the statement at hand is a `using`.
    using: bool,
    /// Whether it is a `switch`'s body, and whether a `case` came in it.
    switch: bool,
    cases: bool,
    /// Whether the statement at hand is a `case` or `default` still without its `:`.
    label: bool,
    /// Whether nothing came since that `:`.
    labelled: bool,
}

impl Open {
    fn new(kind: Kind, from: Place, after: Last) -> Self {
        Self {
            kind,
            from,
            after,
            last: Last::Start,
            statement: from,
            latest: None,
            next: Next::Nothing,
            value: false,
            using: false,
            switch: false,
            cases: false,
            label: false,
            labelled: false,
        }
    }

    fn has_statements(&self) -> bool {
        matches!(self.kind, Kind::File | Kind::Block)
    }

    /// Whether nothing came of a statement or element yet.
    fn is_at_rest(&self) -> bool {
        matches!(self.last, Last::Start | Last::BlockEnd)
    }

    /// Whether its lines go to one column, and not by their shape.
    fn is_exact(&self) -> bool {
        self.has_statements() || self.kind == Kind::List
    }

    /// Whether a line that starts with `text` is a `case` or `default` of a `switch`.
    fn is_label(&self, text: &[u8]) -> bool {
        self.switch && (starts_with_word(text, b"case") || starts_with_word(text, b"default"))
    }

    /// Starts a statement or element on the line at `place`.
    fn start(&mut self, place: Place, label: bool) {
        self.last = Last::Start;
        self.latest = None;
        self.next = Next::Nothing;
        self.value = false;
        self.using = false;
        self.label = label;
        self.labelled = false;
        self.cases |= label;
        if self.is_exact() {
            self.statement = place;
        }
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
    /// It is the `{` of a value.
    Brace,
    /// It goes on.
    In,
    /// It is a header's body.
    Body,
    /// The `else` of the `if` at this place.
    Else(Place),
}

/// What an `#if` keeps: how the text stood before it, and how its first branch left it.
#[derive(Debug)]
struct Branches {
    before: Vec<Open>,
    first: Option<Vec<Open>>,
}

pub(super) struct CSharp {
    settings: Settings,
    inside: Inside,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// The `if`s an `else` may still follow: how many brackets are open around each, and its place.
    ifs: Vec<(usize, Place)>,
    /// The `#if`s open; none for one whose brackets are not kept.
    branches: Vec<Option<Branches>>,
    /// The column of the nearest line before that is not blank.
    last: usize,
    /// What a bracket opened on the line at hand counts from: the line, or the one whose bracket closed on it.
    opens: Place,
    /// Whether a token came on the line at hand, or a string goes on to it.
    started: bool,
}

impl Lexer for CSharp {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::new(Kind::File, Place::default(), Last::Operand)],
            deeper: 0,
            ifs: Vec::new(),
            branches: Vec::new(),
            last: 0,
            opens: Place::default(),
            started: false,
        }
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            Some(b'}' | b'[') => true,
            Some(b'a'..=b'u') => ITEM_WORDS.iter().any(|word| starts_with_word(line, word)),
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
        // In an `#if`'s branch, a line at column 0 starts nothing afresh: what stood before is still to come back.
        self.inside != Inside::Code || !self.branches.is_empty()
    }

    fn is_in_comment(&self) -> bool {
        matches!(self.inside, Inside::Comment { .. })
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            return;
        }
        self.last = indent;
        let place = Place {
            written: written.column,
            at: indent,
        };
        if self.inside == Inside::Code && text.as_bytes()[written.bytes] == b'#' {
            self.directive(&text.as_bytes()[written.bytes + 1..]);
            return;
        }
        self.opens = match self.inside {
            Inside::Text(text) => text.from,
            _ => place,
        };
        self.started = matches!(self.inside, Inside::Text(_));
        self.lex(text, written.bytes, place);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            Inside::Text(_) if new => return Some(Answer::Column(self.last)),
            Inside::Text(_) => return Some(Answer::Keep),
            Inside::Comment { column } => {
                return Some(head.in_comment(new, Some(column), self.last));
            }
        }
        let text = head.text();
        if !new && text.first() == Some(&b'#') {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        let top = self.open.last()?;
        if !new && top.has_statements() && top.is_at_rest() && is_goto_label(text) {
            return Some(Answer::Keep);
        }
        let size = self.settings.indent_size();
        let (from, statement) = (top.from, top.statement);
        // How much deeper than its statement's first line one is written that is there.
        let deeper =
            Some(head.column().saturating_sub(statement.written)).filter(|&by| !new && by > 0);
        let kept = deeper.map(|by| statement.at.saturating_add(by));
        Some(Answer::Column(match self.join(top, text) {
            Join::Close if top.is_exact() => from.at,
            Join::Close => kept.unwrap_or(from.at),
            Join::Start if top.kind == Kind::File => 0,
            Join::Start if top.is_exact() => {
                // A comment that stands with the labels is on the next one, and a `{` there is the label's.
                let stands =
                    text.starts_with(b"//") || (top.labelled && text.first() == Some(&b'{'));
                let with = head.column() <= top.from.written.saturating_add(size);
                let label = top.is_label(text) || (!new && stands && with);
                let levels = if top.switch && top.cases && !label {
                    2
                } else {
                    1
                };
                top.from.at.saturating_add(size.saturating_mul(levels))
            }
            Join::Start | Join::In => kept.unwrap_or_else(|| {
                // A new line goes where the last one that went on is.
                let opener = if top.is_exact() { statement } else { from };
                let latest = top.latest.filter(|_| new).map(|latest| latest.at);
                latest.unwrap_or(opener.at.saturating_add(size))
            }),
            Join::With => top.statement.at,
            Join::Brace => {
                let line = top
                    .latest
                    .unwrap_or(if top.is_exact() { statement } else { from });
                let deeper = head.column().saturating_sub(line.written);
                line.at.saturating_add(if new { 0 } else { deeper })
            }
            Join::Body => top.statement.at.saturating_add(size),
            Join::Else(place) => place.at,
        }))
    }
}

/// Whether `text` is the label of a `goto`: a name alone with a `:`.
fn is_goto_label(text: &[u8]) -> bool {
    let name = (text.iter())
        .take_while(|&&byte| is_word_byte(byte))
        .count();
    let rest = text[name..].trim_ascii();
    name > 0
        && !starts_with_word(text, b"default")
        && (rest.starts_with(b":") && !rest.starts_with(b"::"))
}

impl CSharp {
    /// The place of the `if` an `else` here belongs to.
    fn owner(&self) -> Option<Place> {
        let &(depth, place) = self.ifs.last()?;
        (depth == self.open.len()).then_some(place)
    }

    /// What a line that starts with `text`, past its indentation, does after the tokens before.
    fn join(&self, top: &Open, text: &[u8]) -> Join {
        let first = text.first().copied();
        if matches!(first, Some(b'}' | b')' | b']')) {
            return Join::Close;
        }
        let ended = top.is_at_rest();
        if top.has_statements() {
            if top.is_label(text) && ended {
                return Join::Start;
            }
            if ended
                && starts_with_word(text, b"else")
                && let Some(place) = self.owner()
            {
                return Join::Else(place);
            }
        }
        // So does a `[` that a value starts with.
        let list = first == Some(b'[') && matches!(top.last, Last::GoesOn | Last::Arrow);
        let block = first == Some(b'{') || (list && top.value && top.is_exact());
        match top.last {
            Last::BlockEnd if first == Some(b'=') => Join::In,
            Last::Start if block && !top.is_exact() => Join::Brace,
            Last::Start | Last::BlockEnd => Join::Start,
            Last::Header if block => Join::With,
            Last::Header if top.using && starts_with_word(text, b"using") => Join::With,
            Last::Header => Join::Body,
            Last::Attribute if top.is_exact() => Join::With,
            _ if block && top.has_statements() && !top.value => Join::With,
            _ if block => Join::Brace,
            _ => Join::In,
        }
    }

    /// A directive's line, past its `#`.
    fn directive(&mut self, rest: &[u8]) {
        let rest = rest.trim_ascii_start();
        if starts_with_word(rest, b"if") {
            let kept = self.branches.len() < MOST_BRANCHES && self.open.len() <= MOST_KEPT;
            let branches = (kept && self.deeper == 0).then(|| Branches {
                before: self.open.clone(),
                first: None,
            });
            self.branches.push(branches);
        } else if starts_with_word(rest, b"else") || starts_with_word(rest, b"elif") {
            if let Some(Some(branches)) = self.branches.last_mut()
                && self.deeper == 0
            {
                let left = std::mem::replace(&mut self.open, branches.before.clone());
                if left.len() <= MAX_DEPTH {
                    branches.first.get_or_insert(left);
                }
                self.ifs.clear();
            }
        } else if starts_with_word(rest, b"endif")
            && let Some(Some(branches)) = self.branches.pop()
            && let Some(first) = branches.first
            && self.deeper == 0
        {
            self.open = first;
            self.ifs.clear();
        }
    }
}
