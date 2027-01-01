//! The indentation rules of the languages of brackets and tags (ADR 0164): CSS, JSON,
//! JavaScript and TypeScript (JSX among them), Go and HTML, over one lexer that each reads in
//! its own dialect (`scan`).
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - Inside a bracket, or an element, a line goes one level past the line that opened it, and
//!   a line that starts with its closer (`}`, `)`, `]`, `</`, or a start tag's `>` or `/>`)
//!   back to that line. At top level a line goes to column 0.
//! - Inside a multi-line string (a template literal, a raw string, a quoted attribute) or the
//!   text of `<pre>` or `<textarea>`, a line keeps its indentation. Inside a block comment, a
//!   line that starts with `*` goes one past the comment's opening column, and any other as
//!   far as the line the comment opens on; a new one takes the line before's.
//! - JavaScript and Go: a line that goes on with the statement of the line before (it ended
//!   with an operator, or, in JavaScript, this one starts with `.`, `?.`, `?`, `:`, `&&`, `||`,
//!   `??` or `|`) goes one level past the statement's first line; the continuation does not
//!   stack. A `case` or `default`
//!   label sits one level in from its `switch` in JavaScript, the lines after it one more, as
//!   Prettier writes; in Go a label sits with its `switch`, as gofmt writes.
//! - HTML: a void element, a `/>` and a comment open nothing; `<script>`'s text is read as
//!   JavaScript and `<style>`'s as CSS, one level in from their tag's line. In a Vue component they
//!   start at their tag's column (`vue`). In a Blade template a directive holds lines too (`blade`).

mod blade;
mod languages;
mod scan;
mod vue;

use std::marker::PhantomData;

use super::braces::{Rules, Scss};
use super::pass::{Head, Lexer, starts_with_word};
use super::{Answer, Settings};
pub(super) use blade::{Mark, Opener};
pub(super) use languages::{Css, Go, Html, JavaScript, Json, Template, TypeScript, Vue};

/// What a lexer reads its text as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialect {
    Css,
    Json,
    /// JavaScript or TypeScript, with JSX's elements when `jsx`.
    Script {
        jsx: bool,
    },
    Go,
    Html,
}

/// A language: its dialect and the lines that are anchors in it, at column 0.
pub(super) trait Language {
    const DIALECT: Dialect;
    /// Whether it is HTML as a Vue component has it (`vue`).
    const VUE: bool = false;
    /// Whether it is the HTML of a Blade template (`blade`).
    const BLADE: bool = false;

    fn is_anchor(line: &[u8]) -> bool;
}

/// What the lexer is inside at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    /// A block comment, `/* */` or HTML's `<!-- -->`, opened at `column`.
    Comment {
        column: usize,
        html: bool,
    },
    /// A string that goes on past its line, closed by `quote`: a template literal, a Go raw
    /// string, a quoted attribute.
    Quoted(u8),
    /// The text of `<pre>` or `<textarea>`, whose white space is its own.
    Verbatim,
}

/// What an element's text is, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Element {
    Normal,
    /// An HTML element with no end tag, as `<br>`.
    Void,
    /// `<script>`, read as JavaScript.
    Script,
    /// `<style>`, read as CSS.
    Style,
    /// `<pre>` or `<textarea>`.
    Verbatim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Brace,
    Paren,
    Bracket,
    /// The `${` of a template literal: its `}` goes back into the literal.
    Template,
    /// A start tag whose `>` is still to come.
    StartTag(Element),
    /// An element's content.
    Tag(Element),
    /// A Vue directive's value, closed by this quote, and a `{{ }}`: code both.
    Value(u8),
    Hole,
}

impl Kind {
    fn is_bracket(self) -> bool {
        matches!(
            self,
            Self::Brace | Self::Paren | Self::Bracket | Self::Template
        )
    }
}

/// The most bytes of a tag's name kept, to match an end tag to its element.
const NAME_BYTES: usize = 16;

/// A tag's name, as far as [`NAME_BYTES`]; in HTML, lowercased.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Name {
    bytes: [u8; NAME_BYTES],
    len: usize,
}

impl Name {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// A bracket or element still open.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// The indentation of the line that holds it.
    indent: usize,
    /// The indentation of the first line of the statement at hand directly inside it.
    statement: usize,
    /// Whether a `case` label came directly inside it: it is a `switch`'s body.
    cases: bool,
    /// Whether it is a Blade directive, by `name`: its `kind` is then that of what it stands in.
    directive: bool,
    name: Name,
    /// A bit for the name of each element open here and below, so that an end tag that
    /// names none of them is told without a search.
    names: u64,
}

impl Open {
    /// Where a line that starts with a closing bracket goes: where the bracket is, but in a directive, which
    /// it does not close, as any line of it, a level of `size` in.
    fn closer_column(size: usize) -> impl Fn(&Self) -> usize {
        move |open| {
            open.indent
                .saturating_add(if open.directive { size } else { 0 })
        }
    }
}

/// The operators a JavaScript line that goes on with a statement starts with, a space after:
/// a ternary's branches, a condition's operands, a union type's members.
const LEADING_OPERATORS: [&[u8]; 6] = [b"&&", b"||", b"??", b"?", b":", b"|"];

/// The rules of one language.
pub(super) struct Nesting<F> {
    settings: Settings,
    /// What the text is read as here: the language's own, or in HTML, a script's or style's.
    dialect: Dialect,
    inside: Inside,
    open: Vec<Open>,
    /// Brackets and elements open past [`MAX_DEPTH`](super::pass::MAX_DEPTH).
    deeper: usize,
    /// The indentation of the first line of the statement at hand at top level.
    statement: usize,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    /// The indentation a bracket opened on the line at hand counts from: the line's own, or
    /// in Go, on a line that goes on with a statement, the statement's.
    opens_at: usize,
    /// The code line before: the depth it ended at and whether it ended with an operator.
    previous: Option<(usize, bool)>,
    /// What came last, for telling a `/` that starts a regular expression, and a `<` that
    /// starts a JSX element, from an operator.
    before: Before,
    /// Whether a regular expression failed to close on the line at hand: every later `/` on
    /// it divides, so that no line is read more than twice.
    no_regex: bool,
    /// What a Vue component's start tag at hand says.
    tag: vue::StartTag,
    /// The rules of the Vue component's style at hand, if it is in SCSS.
    scss: Option<Box<Rules<Scss>>>,
    /// What a Blade template's directives do.
    blade: blade::Directives,
    flavor: PhantomData<F>,
}

/// What came last in code: nothing yet, an operand after which `/` divides, or an operator
/// after which an operand starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Before {
    Start,
    Operand,
    Operator,
}

impl<F: Language> Lexer for Nesting<F> {
    const MORE: &'static [&'static str] = match F::DIALECT {
        Dialect::Css => &[",", "+", "-"],
        Dialect::Json => super::pass::COMMA,
        Dialect::Go => &[",", "+", "-", "*", "/", "%", "&", "|", "="],
        Dialect::Script { .. } | Dialect::Html => {
            &[",", "+", "-", "*", "=", "&&", "||", "??", "=>"]
        }
    };

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            dialect: F::DIALECT,
            inside: Inside::Code,
            open: Vec::new(),
            deeper: 0,
            statement: 0,
            last_indent: 0,
            opens_at: 0,
            previous: None,
            before: Before::Start,
            no_regex: false,
            tag: vue::StartTag::default(),
            scss: None,
            blade: blade::Directives::default(),
            flavor: PhantomData,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        open.clear();
        *self = Self::fresh(settings);
        self.open = open;
    }

    fn is_anchor(line: &[u8]) -> bool {
        F::is_anchor(line)
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if opens(F::DIALECT, line) && !(F::VUE && vue::is_code_tag(line)) {
            column = column.saturating_add(size);
        }
        if closes(F::DIALECT, head) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        match &self.scss {
            Some(scss) => scss.is_inside(),
            None => self.inside != Inside::Code,
        }
    }

    fn is_in_comment(&self) -> bool {
        match &self.scss {
            Some(scss) => scss.is_in_comment(),
            None => matches!(self.inside, Inside::Comment { .. }),
        }
    }

    fn line(&mut self, text: &str, indent: usize) {
        if let Some(scss) = &mut self.scss {
            if !vue::ends_style(text.trim_ascii_start().as_bytes()) {
                return scss.line(text, indent);
            }
            self.scss = None;
        }
        self.read(text.as_bytes(), indent);
        if F::VUE {
            self.start_scss();
        }
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if let Some(scss) = &self.scss
            && !vue::ends_style(head.text())
        {
            return scss.answer(head, new);
        }
        if F::VUE
            && let Some(column) = self.vue_column(head.text())
        {
            return Some(Answer::Column(column));
        }
        match self.inside {
            Inside::Code => {}
            Inside::Quoted(_) | Inside::Verbatim => return Some(Answer::Keep),
            Inside::Comment { column, html } => {
                let stars = (!html).then_some(column);
                return Some(head.in_comment(new, stars, self.last_indent));
            }
        }
        if self.deeper > 0 {
            return None;
        }
        let text = head.text();
        let size = self.settings.indent_size();
        let top = self.open.last();
        if self.in_code() && matches!(text.first(), Some(b'}' | b')' | b']')) {
            return Some(Answer::Column(top.map_or(0, Open::closer_column(size))));
        }
        if self.has_tags() && text.starts_with(b"</") {
            // The element the end tag names, which closes what is open inside it; or the
            // innermost, for a name the line's start does not hold whole.
            let name = tag_name(&text[2..], F::DIALECT == Dialect::Html && !F::VUE);
            let tags = || {
                self.open
                    .iter()
                    .rev()
                    .filter(|open| matches!(open.kind, Kind::Tag(_)))
            };
            let element = tags()
                .find(|open| open.name == name)
                .or_else(|| tags().next());
            return Some(Answer::Column(element.map_or(0, |open| open.indent)));
        }
        if let Some(open) =
            top.filter(|open| matches!(open.kind, Kind::StartTag(_)) && !open.directive)
            && (text.starts_with(b">") || text.starts_with(b"/>"))
        {
            return Some(Answer::Column(open.indent));
        }
        // A Vue component's scripts and styles are not indented.
        let edge = F::VUE && self.open.len() == 1 && self.in_code();
        let size_in = if edge { 0 } else { size };
        let base = match top {
            // After a `@case`, as after a `case`; the lines between the first and the `@switch` go with it.
            Some(open) if open.directive && open.cases => open.indent.saturating_add(2 * size),
            _ => top.map_or(0, |open| open.indent.saturating_add(size_in)),
        };
        if !self.in_code() {
            return Some(Answer::Column(base));
        }
        let column = if self.is_label(text) {
            match self.dialect {
                Dialect::Go => top.map_or(0, |open| open.indent),
                _ => base,
            }
        } else if self.continues(text) {
            self.statement_here().saturating_add(size)
        } else if top.is_some_and(|open| open.cases && !open.directive)
            && self.dialect != Dialect::Go
        {
            base.saturating_add(size)
        } else {
            base
        };
        Some(Answer::Column(column))
    }
}

impl<F: Language> Nesting<F> {
    /// Reads a line, `bytes` without its line break, indented to `indent`.
    pub(super) fn read(&mut self, bytes: &[u8], indent: usize) {
        let start = bytes
            .iter()
            .position(|byte| !matches!(byte, b' ' | b'\t' | b'\r'));
        let Some(start) = start else {
            return;
        };
        self.last_indent = indent;
        self.opens_at = indent;
        let head = &bytes[start..];
        if self.leaves_hole(head) {
            self.end_raw();
        }
        if self.inside == Inside::Code && self.deeper == 0 && self.in_code() {
            let label = self.is_label(head);
            if label && let Some(open) = self.open.last_mut() {
                open.cases = true;
            }
            // A line that starts a statement, not one that goes on with one or closes a
            // bracket, sets where the statement's next lines go on from.
            let closes = matches!(head.first(), Some(b'}' | b')' | b']'));
            let continues = self.continues(head);
            if !label && !closes && !continues {
                self.set_statement(indent);
            }
            // gofmt puts a block opened on a condition's next line, as `if a &&` then `b {`,
            // with the statement, not with that line.
            if continues && self.dialect == Dialect::Go {
                self.opens_at = self.statement_here();
            }
        }
        if self.inside == Inside::Code {
            self.before = Before::Start;
        }
        let operator = self.lex(bytes, indent);
        if self.inside == Inside::Code && self.in_code() {
            self.previous = Some((self.depth(), operator && !self.is_label(head)));
        } else {
            self.previous = None;
        }
    }

    fn depth(&self) -> usize {
        self.open.len().saturating_add(self.deeper)
    }

    /// Whether a line here starts in code, not in an element's text or a start tag.
    fn in_code(&self) -> bool {
        match self.open.last().map(|open| open.kind) {
            Some(kind) if kind.is_bracket() => true,
            Some(Kind::Value(_) | Kind::Hole) => true,
            // Until its end tag, which is read as HTML.
            Some(Kind::Tag(Element::Script | Element::Style)) => self.dialect != Dialect::Html,
            Some(_) => false,
            None => self.dialect != Dialect::Html,
        }
    }

    /// Whether the language has elements: HTML, or JavaScript with JSX.
    fn has_tags(&self) -> bool {
        matches!(F::DIALECT, Dialect::Html | Dialect::Script { jsx: true })
    }

    /// Whether a line that starts with `text` is a `case` or `default` label of a `switch`.
    fn is_label(&self, text: &[u8]) -> bool {
        if !matches!(self.dialect, Dialect::Script { .. } | Dialect::Go) {
            return false;
        }
        let brace = self
            .open
            .last()
            .is_some_and(|open| open.kind == Kind::Brace);
        if !brace {
            return false;
        }
        if starts_with_word(text, b"case") {
            return true;
        }
        // `default:` is a label in Go always, and in JavaScript in a `switch`, not as an
        // object's key.
        if !starts_with_word(text, b"default") {
            return false;
        }
        let after = text.get(b"default".len()..).unwrap_or_default();
        let colon = after.iter().find(|byte| !matches!(byte, b' ' | b'\t'));
        let switch = self.open.last().is_some_and(|open| open.cases);
        colon == Some(&b':') && (self.dialect == Dialect::Go || switch)
    }

    /// Whether a line that starts with `text` goes on with the statement of the code line
    /// before: that line ended with an operator at this depth, or this one starts with one.
    fn continues(&self, text: &[u8]) -> bool {
        if !matches!(self.dialect, Dialect::Script { .. } | Dialect::Go) || self.is_label(text) {
            return false;
        }
        if self
            .previous
            .is_some_and(|(depth, operator)| operator && depth == self.depth())
        {
            return true;
        }
        let Dialect::Script { .. } = self.dialect else {
            return false;
        };
        let space_after = |len: usize| matches!(text.get(len), Some(b' ' | b'\t') | None);
        let chain =
            (text.starts_with(b".") && !text.starts_with(b"...")) || text.starts_with(b"?.");
        let operator = LEADING_OPERATORS
            .iter()
            .any(|operator| text.starts_with(operator) && space_after(operator.len()));
        chain || operator
    }

    /// The indentation of the first line of the statement at hand here.
    fn statement_here(&self) -> usize {
        self.open
            .last()
            .map_or(self.statement, |open| open.statement)
    }

    fn set_statement(&mut self, indent: usize) {
        match self.open.last_mut() {
            Some(open) => open.statement = indent,
            None => self.statement = indent,
        }
    }
}

/// Whether a line whose text is `line`, past its indentation, opens a level for the next:
/// it ends with an opening bracket, or in a language of elements, it is a start tag that
/// stays open. For the answer past the budget, which reads only the line before.
fn opens(dialect: Dialect, line: &[u8]) -> bool {
    let line = line.trim_ascii_end();
    if matches!(line.last(), Some(b'{' | b'[' | b'(')) {
        return true;
    }
    let tags = matches!(dialect, Dialect::Html | Dialect::Script { jsx: true });
    tags && line.starts_with(b"<")
        && line.ends_with(b">")
        && matches!(line.get(1), Some(b'a'..=b'z' | b'A'..=b'Z'))
        && !line.ends_with(b"/>")
        && !line.windows(2).any(|pair| pair == b"</")
        && !(dialect == Dialect::Html && is_void(tag_name(&line[1..], true).as_bytes()))
}

/// Whether a line that starts with `head` closes a level: a closing bracket, or an end tag.
fn closes(dialect: Dialect, head: &[u8]) -> bool {
    let tags = matches!(dialect, Dialect::Html | Dialect::Script { jsx: true });
    matches!(head.first(), Some(b'}' | b']' | b')')) || (tags && head.starts_with(b"</"))
}

/// The name `text` starts with, lowercased in HTML, which compares names so, and how many
/// bytes it takes, past what is kept too.
fn tag_name_len(text: &[u8], html: bool) -> (Name, usize) {
    let mut name = Name::default();
    let len = text.iter().take_while(|&&byte| is_name_byte(byte)).count();
    for &byte in &text[..len.min(NAME_BYTES)] {
        name.bytes[name.len] = if html {
            byte.to_ascii_lowercase()
        } else {
            byte
        };
        name.len += 1;
    }
    (name, len)
}

fn tag_name(text: &[u8], html: bool) -> Name {
    tag_name_len(text, html).0
}

impl Name {
    /// Its bit among an element's [`Open::names`].
    fn bit(&self) -> u64 {
        let hash = self.as_bytes().iter().fold(self.len as u64, |hash, &byte| {
            hash.wrapping_mul(31).wrapping_add(u64::from(byte))
        });
        1 << (hash % 64)
    }
}

/// HTML's elements with no end tag.
const VOID: [&[u8]; 14] = [
    b"area", b"base", b"br", b"col", b"embed", b"hr", b"img", b"input", b"link", b"meta", b"param",
    b"source", b"track", b"wbr",
];

/// Whether `name`, lowercased, is an HTML element with no end tag, as `br`.
pub(crate) fn is_void(name: &[u8]) -> bool {
    VOID.contains(&name)
}

/// Whether `byte` can be part of a tag's name.
fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':') || byte >= 0x80
}

/// Whether `text`, after a `<`, starts the name of an element `<` opens, and what that name
/// is, as the lexer reads it: for `RET` between a start tag and its end tag (ADR 0164).
pub(crate) fn tag_name_of(text: &[u8]) -> Option<&[u8]> {
    let len = text.iter().take_while(|&&byte| is_name_byte(byte)).count();
    (len > 0 && text[0].is_ascii_alphabetic()).then(|| &text[..len])
}
