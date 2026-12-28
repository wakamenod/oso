//! PHP's indentation rules (ADR 0366, step 4), as PSR-12 and its successor PER write it, over the tokens
//! their lexer (`scan`) finds. The HTML around the PHP keeps its indentation.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - Code starts at the column of the line its `<?php` is on. What a bracket holds goes one level past
//!   the line it opens on, and its closer back there; a block's `{` counts from its statement.
//! - A statement's next lines go one level in, once however often it goes on. A `{` of its own line goes
//!   to the statement, and so does a `&&` or `||` in a condition's parentheses.
//! - A `case` goes one level in from its `switch`, and its lines one more. `if (…):` holds its lines as a
//!   `{` does, to its `endif`, `else` or the like. A body with no braces goes one level in.
//! - What is open stays open over a `?>`, the HTML and the next `<?php`, so a function's `}` after
//!   HTML goes to the function.
//! - A line in a string or a heredoc, and the one that ends it, keeps its indentation. Inside a block
//!   comment, a line that starts with `*` goes one past the comment's opening column, and any other as
//!   far as the line the comment opens on.

mod scan;

use super::pass::{Head, Lexer, OPERATORS, starts_with_word};
use super::{Answer, Settings};

/// The words a line starts with at column 0 that make it an anchor, beside `<?`, if what is after the
/// second is in it: a script or a style in the HTML has a `}` and a `function` at column 0 too.
const ITEMS: [(&[u8], &[u8]); 9] = [
    (b"abstract", b"class "),
    (b"class", b" "),
    (b"enum", b" "),
    (b"final", b"class "),
    (b"function", b"$"),
    (b"interface", b" "),
    (b"namespace", b" "),
    (b"trait", b" "),
    (b"use", b"\\"),
];

/// The words a statement with a block starts with: its `{` counts from the statement's first line.
const BLOCK_WORDS: [&[u8]; 27] = [
    b"abstract",
    b"catch",
    b"class",
    b"const",
    b"declare",
    b"do",
    b"else",
    b"elseif",
    b"enum",
    b"final",
    b"finally",
    b"for",
    b"foreach",
    b"function",
    b"if",
    b"interface",
    b"namespace",
    b"private",
    b"protected",
    b"public",
    b"readonly",
    b"static",
    b"switch",
    b"trait",
    b"try",
    b"use",
    b"while",
];

/// The words that end what an `if (…):` or its like holds.
const END_WORDS: [&[u8]; 8] = [
    b"else",
    b"elseif",
    b"endif",
    b"endfor",
    b"endforeach",
    b"endwhile",
    b"endswitch",
    b"enddeclare",
];

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    /// The text around the PHP.
    Html,
    Code,
    /// A string that goes on past its line, closed by this quote.
    Quoted(u8),
    /// A heredoc or nowdoc, ended by this word.
    Heredoc(Word),
    /// A `/* */` comment opened at `column`.
    Comment {
        column: usize,
    },
}

/// The most bytes of a heredoc's word kept.
const WORD_BYTES: usize = 32;

/// A heredoc's word, as far as [`WORD_BYTES`], and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Word {
    bytes: [u8; WORD_BYTES],
    len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The PHP from a `<?php` on, or the file's before one is seen.
    Piece,
    Brace,
    Paren,
    Bracket,
    /// What an `if (…):` holds.
    Colon,
}

/// What a word says of the bracket to come at its depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Next {
    #[default]
    Nothing,
    /// A `switch`, whose lines are labels and theirs.
    Switch,
    /// A `match` or a `use`, whose lines end with a `,`.
    List,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what it holds counts from.
    indent: usize,
    /// The indentation of the first line of the statement at hand.
    statement: usize,
    /// Whether the statement at hand has begun, and is not at its end.
    begun: bool,
    /// Whether the statement at hand is one with a block.
    block: bool,
    /// Whether the statement at hand is a `case` or `default` still without its `:`.
    label: bool,
    /// Whether a body follows: after an `if (…)`, an `else` or a `do`.
    header: bool,
    /// Whether the last token was a `&&` or `||`.
    boolean: bool,
    next: Next,
    /// Whether it is a `switch`'s body, and whether a `case` came in it.
    switch: bool,
    cases: bool,
    /// Whether a `,` ends what is at hand in it.
    list: bool,
    /// Whether it holds a condition, after `if` and the like, and whether the `(` to come does.
    condition: bool,
    asks: bool,
    /// Whether its `&&` and `||` go where its first line does: it holds a condition or a part of one.
    aligned: bool,
    /// Whether it is an attribute, `#[…]`.
    attribute: bool,
}

impl Open {
    fn new(kind: Kind, indent: usize) -> Self {
        Self {
            kind,
            indent,
            statement: indent,
            begun: false,
            block: false,
            label: false,
            header: false,
            boolean: false,
            next: Next::Nothing,
            switch: false,
            cases: false,
            list: matches!(kind, Kind::Paren | Kind::Bracket),
            condition: false,
            asks: false,
            aligned: false,
            attribute: false,
        }
    }

    /// Ends the statement or element at hand.
    fn end(&mut self) {
        self.begun = false;
        self.block = false;
        self.label = false;
        self.header = false;
        self.boolean = false;
        self.next = Next::Nothing;
    }

    /// Whether a line that starts with `text` is a `case` or `default` of a `switch`.
    fn is_label(&self, text: &[u8]) -> bool {
        self.switch && (is_one_of(text, &[b"case", b"default"]))
    }
}

pub(super) struct Php {
    settings: Settings,
    inside: Inside,
    /// The piece of PHP at hand, and what is open in it and in those before.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`](super::pass::MAX_DEPTH).
    deeper: usize,
    /// How many `{` are in `open`, so that a `}` with none costs nothing to tell.
    braces: usize,
    /// Whether the first line read tells if the pass starts in PHP: it starts at an anchor.
    unsure: bool,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    /// Where a bracket opened on the line at hand counts from: the line's indentation, or that of
    /// the line a string started on that ends on it.
    opens_at: usize,
}

impl Lexer for Php {
    const MORE: &'static [&'static str] = OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Html,
            open: vec![Open::new(Kind::Piece, 0)],
            deeper: 0,
            braces: 0,
            unsure: false,
            last_indent: 0,
            opens_at: 0,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        open.clear();
        open.push(Open::new(Kind::Piece, 0));
        *self = Self {
            settings,
            inside: Inside::Html,
            open,
            deeper: 0,
            braces: 0,
            unsure: true,
            last_indent: 0,
            opens_at: 0,
        };
    }

    fn starts_at_anchor(&mut self) {
        self.unsure = true;
    }

    fn is_anchor(line: &[u8]) -> bool {
        line.starts_with(b"<?")
            || ITEMS
                .iter()
                .any(|(word, with)| starts_with_word(line, word) && holds(line, with))
    }

    /// In the HTML too: a word at a line's start proves nothing there, and what the code before it
    /// left open is still.
    fn is_inside(&self) -> bool {
        self.inside != Inside::Code
    }

    fn is_in_comment(&self) -> bool {
        matches!(self.inside, Inside::Comment { .. })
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

    fn line(&mut self, text: &str, indent: usize) {
        self.read(text.as_bytes(), indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Code => {}
            Inside::Html if new => return Some(Answer::Column(self.last_indent)),
            Inside::Html | Inside::Quoted(_) | Inside::Heredoc(_) => return Some(Answer::Keep),
            Inside::Comment { column } => {
                return Some(head.in_comment(new, Some(column), self.last_indent));
            }
        }
        if self.deeper > 0 {
            return None;
        }
        self.column(head.text()).map(Answer::Column)
    }
}

impl Php {
    /// The rules in a piece of code of its own, whose lines go to `indent`: a Blade template's (ADR 0372).
    pub(super) fn piece(settings: Settings, indent: usize) -> Self {
        Self {
            inside: Inside::Code,
            open: vec![Open::new(Kind::Piece, indent)],
            ..Self::fresh(settings)
        }
    }

    /// Reads a line, `bytes` without its line break, indented to `indent`.
    pub(super) fn read(&mut self, bytes: &[u8], indent: usize) {
        let start = bytes
            .iter()
            .position(|byte| !matches!(byte, b' ' | b'\t' | b'\r'));
        let Some(start) = start else {
            return;
        };
        if std::mem::take(&mut self.unsure) && !bytes[start..].starts_with(b"<?") {
            self.inside = Inside::Code;
        }
        self.last_indent = indent;
        if matches!(self.inside, Inside::Html | Inside::Code) {
            self.opens_at = indent;
        }
        self.lex(bytes, start, indent);
    }

    /// What is open around the piece of PHP at hand, past what the HTML before it left: where an
    /// `endif` looks for its own.
    fn around(&self) -> usize {
        let last = self.open.iter().rposition(|open| open.kind != Kind::Piece);
        last.unwrap_or(0)
    }

    /// The `{` a `}` here closes: past what is left open in it, as a `(` being typed.
    fn brace(&self) -> Option<usize> {
        let held = self.braces > 0;
        held.then(|| self.open.iter().rposition(|open| open.kind == Kind::Brace))?
    }

    /// The column of a line of code that starts with `text`.
    fn column(&self, text: &[u8]) -> Option<usize> {
        let top = self.open.last()?;
        let around = &self.open[self.around()];
        let size = self.settings.indent_size();
        let within = match top.kind {
            Kind::Piece => top.indent,
            // After a `case …:`; before the first, only another can follow.
            _ if top.cases && !top.is_label(text) => top.indent.saturating_add(2 * size),
            _ => top.indent.saturating_add(size),
        };
        let further = top.statement.saturating_add(size);
        Some(match text.first() {
            Some(b'}') if let Some(at) = self.brace() => self.open[at].indent,
            Some(b')') if top.kind == Kind::Paren => top.indent,
            Some(b']') if top.kind == Kind::Bracket => top.indent,
            _ if text.starts_with(b"?>") => within,
            _ if around.kind == Kind::Colon && is_one_of(text, &END_WORDS) => around.indent,
            Some(b'{') if top.begun => top.statement,
            _ if !top.begun && (text.starts_with(b"->") || text.starts_with(b"?->")) => further,
            _ if !top.begun => within,
            // An element that starts on its opener's line has no line of its own to go by.
            _ if top.aligned
                && top.statement != top.indent
                && (top.boolean || is_boolean(text)) =>
            {
                top.statement
            }
            _ => further,
        })
    }
}

/// Whether `text` starts with one of `words`, in any case, as PHP reads them.
fn is_one_of(text: &[u8], words: &[&[u8]]) -> bool {
    let len = text
        .iter()
        .take_while(|byte| byte.is_ascii_alphabetic())
        .count();
    let whole = text
        .get(len)
        .is_none_or(|&byte| !super::pass::is_word_byte(byte));
    whole
        && words
            .iter()
            .any(|word| text[..len].eq_ignore_ascii_case(word))
}

/// Whether `line` holds `what`.
fn holds(line: &[u8], what: &[u8]) -> bool {
    line.windows(what.len()).any(|found| found == what)
}

fn is_boolean(text: &[u8]) -> bool {
    text.starts_with(b"&&") || text.starts_with(b"||")
}
