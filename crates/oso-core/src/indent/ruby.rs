//! Ruby's indentation rules (ADR 0215), as Emacs's ruby-mode indents with its defaults, over
//! the tokens their lexer (`scan`) finds: strings, symbols and `%` literals, regular
//! expressions, heredocs, `=begin` comments, the blocks the keywords open and close, and the
//! brackets `( [ {`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A block's body goes one level past where the block starts, and its `end` (or the `else`,
//!   `when`, `rescue` in it) back there. A block starts at its statement, or for `if`,
//!   `unless`, `while`, `until`, `case` and `begin` written as a value (`x = if a`), at the
//!   keyword. A `do` or `{` block starts at its statement, or in a condition, at the
//!   condition.
//! - A bracket whose opener ends its line goes one level past its statement and its closer
//!   back there; one with more after its opener lines its elements up with the first, and its
//!   closer with the opener.
//! - A line that goes on with a statement (the line before ended with an operator, a `,` or
//!   `\`) lines up with the statement's value: what follows its `=`, its condition's keyword
//!   or a command's name (`puts a,`); with none, it goes one level past the statement. A
//!   chain's `.call` goes one level past the value, or the statement. In a bracket, it lines
//!   up with the elements.
//! - A line inside a string, a heredoc, a `%` literal or an `=begin` comment keeps its
//!   indentation.
//!
//! `endwise` tells, by the same lexer, where `RET` adds an `end` (ADR 0217).

mod endwise;
mod line;
mod scan;

#[cfg(test)]
pub(crate) use endwise::SCAN_READ as ENDS_SCAN_READ;
pub(crate) use endwise::ends;
use line::{ANCHOR_WORDS, MIDDLE_WORDS, closes, is_code_word, is_keyword_at, opens};
pub(crate) use line::{may_open, starts_with_closing_word};

use super::pass::{Head, Lexer, MAX_DEPTH, starts_with_word};
use super::{Answer, Settings};

/// The most heredocs whose bodies the lexer waits for at once; past them, it cannot tell
/// where the bodies end, and every line after them keeps its indentation.
const MAX_HEREDOCS: usize = 16;

/// The most bytes of a heredoc's terminator kept; past them, as past [`MAX_HEREDOCS`].
const ID_BYTES: usize = 64;

/// What the lexer is inside at a line's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    /// A string, symbol, regular expression or `%` literal that goes on past its line, closed
    /// by `close`. With an `open` bracket as its delimiter, it nests `depth` deep; with
    /// `interpolates`, `#{` opens code, `interpolation` deep, whose `}` closes it.
    Str {
        close: u8,
        open: u8,
        depth: u32,
        interpolates: bool,
        interpolation: u32,
    },
    /// The bodies of the heredocs waiting, the first one's now.
    Heredoc,
    /// An `=begin` comment, up to `=end`.
    Comment,
    /// The text after `__END__`, which is not code.
    Data,
    /// Past a heredoc whose end the lexer cannot tell: one past [`MAX_HEREDOCS`], or with a
    /// terminator longer than [`ID_BYTES`]. Every line after it keeps its indentation till
    /// the pass starts afresh.
    Lost,
}

/// A heredoc whose body follows the line it is named on.
#[derive(Clone, Copy, Debug)]
struct Heredoc {
    /// Its terminator, and its length.
    id: [u8; ID_BYTES],
    len: usize,
    /// Whether the terminator may be indented: `<<~` and `<<-`.
    indented: bool,
}

impl Heredoc {
    /// Whether `line`, a body's line without its line break, ends it.
    fn ends_at(&self, line: &[u8]) -> bool {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let line = if self.indented {
            line.trim_ascii_start()
        } else {
            line
        };
        line.len() == self.len && self.id.get(..self.len).is_some_and(|id| line == id)
    }
}

/// The keywords that open a block closed by `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Def,
    Class,
    Module,
    Begin,
    Do,
    If,
    Unless,
    While,
    Until,
    For,
    Case,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Paren,
    Bracket,
    /// A hash's `{`.
    Hash,
    /// A block's `{`.
    Block,
    Word(Word),
}

impl Kind {
    /// Whether what it holds is a list of elements, not statements.
    fn is_list(self) -> bool {
        matches!(self, Self::Paren | Self::Bracket | Self::Hash)
    }
}

/// The statement at hand in a block, or the element at hand in a bracket: the columns its
/// lines that go on with it line up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Statement {
    /// Where its first line starts.
    start: usize,
    /// Where its value starts: past its last `=`, its condition's keyword or a command's
    /// name, whichever came last.
    value: Option<usize>,
    /// Where a condition starts: past `if`, `elsif`, `when`, `return` and their kin.
    condition: Option<usize>,
    /// Where a command's first argument starts, as `:a` in `attr_reader :a,`.
    argument: Option<usize>,
}

impl Statement {
    fn at(start: usize) -> Self {
        Self {
            start,
            ..Self::default()
        }
    }
}

/// A block or bracket still open.
#[derive(Clone, Copy, Debug)]
struct Frame {
    kind: Kind,
    /// Where its closer goes, and a middle word such as `else`.
    close: usize,
    /// Where a statement or an element inside it goes.
    body: usize,
    /// The statement or element at hand inside it.
    statement: Statement,
    /// Whether it is a `while`, `until` or `for` whose condition may still end with `do`.
    loop_do: bool,
}

/// How the code line before ended, for the line after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    /// With an operand, a closer or an opener: the line after starts afresh.
    Statement,
    /// With a binary operator or `\`: the line after goes on with the statement.
    Operator,
    /// With a string then `\`: the line after lines up with the string.
    Join(usize),
    /// With a modifier, as `x if`: the line after holds its condition.
    Modifier,
    /// With a ternary's `?` or `:`.
    Ternary,
    /// With `,`: in a block, a command's or an assignment's next operand; in a bracket, the
    /// next element.
    Comma,
    /// With `.` or `&.`: the line after is the chain's next call.
    Chain,
}

/// The code line before: how deep it ended and how.
#[derive(Clone, Copy, Debug)]
struct Previous {
    depth: usize,
    ends: Ends,
}

/// How a line starts, as far as the rules care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// With `)`, `]` or `}`.
    Closer,
    /// With `end`.
    End,
    /// With `else`, `when` or another middle word of the block it is in.
    Middle,
    /// It goes on with the statement of the code line before.
    Continues { chain: bool },
    /// It starts a statement, or an element.
    New,
}

#[derive(Clone)]
pub(super) struct Ruby {
    settings: Settings,
    inside: Inside,
    heredocs: Vec<Heredoc>,
    open: Vec<Frame>,
    /// Blocks and brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// How many of `open` are blocks a keyword opened, so that an `end` with none finds so
    /// without a search.
    blocks: usize,
    /// How many of `open` the line at hand has left as they were: those past it opened on it.
    kept: usize,
    /// The statement at hand at top level.
    top: Statement,
    /// The indentation of the nearest non-blank line before.
    last_indent: usize,
    previous: Option<Previous>,
    /// Whether a heredoc on the line at hand has an end the lexer cannot tell.
    lost: bool,
    /// Whether the pass started at an anchor past the buffer's start, so that the lexer
    /// cannot tell whether a heredoc it never saw open goes on around it.
    unsure: bool,
    /// What the lexer goes back inside once the heredocs' bodies end: code, or a string
    /// that goes on past the line they were named on.
    resume: Inside,
}

impl Lexer for Ruby {
    const MORE: &'static [&'static str] = super::pass::OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            heredocs: Vec::new(),
            open: Vec::new(),
            deeper: 0,
            blocks: 0,
            kept: 0,
            top: Statement::default(),
            last_indent: 0,
            previous: None,
            lost: false,
            unsure: false,
            resume: Inside::Code,
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        let mut heredocs = std::mem::take(&mut self.heredocs);
        open.clear();
        heredocs.clear();
        let unsure = self.unsure;
        *self = Self::fresh(settings);
        self.open = open;
        self.heredocs = heredocs;
        self.unsure = unsure;
    }

    fn starts_at_anchor(&mut self) {
        self.unsure = true;
    }

    fn is_anchor(line: &[u8]) -> bool {
        matches!(line.first(), Some(b'c' | b'd' | b'e' | b'm' | b'r'))
            && ANCHOR_WORDS.iter().any(|word| starts_with_word(line, word))
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if opens(line) {
            column = column.saturating_add(size);
        }
        if closes(head) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        self.inside != Inside::Code
    }

    fn line(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        self.kept = self.open.len();
        match self.inside {
            Inside::Heredoc => {
                if self.heredocs.first().is_some_and(|doc| doc.ends_at(bytes)) {
                    self.heredocs.remove(0);
                    if self.heredocs.is_empty() {
                        self.inside = self.resume;
                    }
                }
                return;
            }
            Inside::Comment => {
                if starts_with_word(bytes, b"=end") {
                    self.inside = Inside::Code;
                }
                return;
            }
            Inside::Data | Inside::Lost => return,
            Inside::Code => {
                if starts_with_word(bytes, b"=begin") {
                    self.inside = Inside::Comment;
                    return;
                }
                if bytes.strip_suffix(b"\r").unwrap_or(bytes) == b"__END__" {
                    self.inside = Inside::Data;
                    return;
                }
            }
            Inside::Str { .. } => {}
        }
        let lead = bytes
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        let rest = &bytes[lead..];
        if rest.iter().all(|&byte| byte == b'\r') {
            return;
        }
        self.last_indent = indent;
        let start = if self.inside == Inside::Code {
            Some(self.start(rest))
        } else {
            None
        };
        if matches!(start, Some(Start::New | Start::Middle)) {
            *self.statement_mut() = Statement::at(indent);
            self.condition_ends();
        }
        // A block's parameters on the line after its `do` or `{`.
        let params = start == Some(Start::New)
            && rest.first() == Some(&b'|')
            && self
                .open
                .last()
                .is_some_and(|frame| matches!(frame.kind, Kind::Block | Kind::Word(Word::Do)));
        let lead = if params {
            scan::block_params(bytes, lead)
        } else {
            lead
        };
        let ends = self.lex(text, lead, indent, start);
        if let Some(ends) = ends {
            self.previous = Some(Previous {
                depth: self.depth(),
                ends,
            });
        }
        // The bodies start on the next line, though a string goes on past this one.
        if self.lost {
            self.inside = Inside::Lost;
        } else if matches!(self.inside, Inside::Code | Inside::Str { .. })
            && !self.heredocs.is_empty()
        {
            self.resume = self.inside;
            self.inside = Inside::Heredoc;
        }
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.inside != Inside::Code {
            return Some(Answer::Keep);
        }
        // A heredoc's end, maybe, in one the lexer never saw open.
        if self.unsure && !new && head.lone_word().is_some_and(|word| !is_code_word(word)) {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        let text = head.text();
        if text.starts_with(b"=begin") || text.starts_with(b"__END__") {
            return Some(Answer::Keep);
        }
        let size = self.settings.indent_size();
        let top = self.open.last();
        let column = match self.start(text) {
            Start::Closer => top.map_or(0, |frame| frame.close),
            Start::End => self.innermost_block().map_or(0, |frame| frame.close),
            Start::Middle => top.map_or(0, |frame| frame.close),
            Start::Continues { chain } => self.continued(chain, size),
            Start::New => top.map_or(0, |frame| frame.body),
        };
        Some(Answer::Column(column))
    }
}

impl Ruby {
    fn depth(&self) -> usize {
        self.open.len().saturating_add(self.deeper)
    }

    /// The statement at hand where the lexer is.
    fn statement(&self) -> &Statement {
        self.open.last().map_or(&self.top, |frame| &frame.statement)
    }

    fn statement_mut(&mut self) -> &mut Statement {
        match self.open.last_mut() {
            Some(frame) => &mut frame.statement,
            None => &mut self.top,
        }
    }

    /// The innermost block a keyword opened, which an `end` closes.
    fn innermost_block(&self) -> Option<&Frame> {
        self.open
            .iter()
            .rev()
            .find(|frame| matches!(frame.kind, Kind::Word(_)))
    }

    /// How a line that starts with `text`, past its indentation, starts here.
    fn start(&self, text: &[u8]) -> Start {
        if matches!(text.first(), Some(b')' | b']' | b'}')) {
            return Start::Closer;
        }
        if is_keyword_at(text, b"end") {
            return Start::End;
        }
        let top = self.open.last().map(|frame| frame.kind);
        if let Some(Kind::Word(word)) = top
            && MIDDLE_WORDS
                .iter()
                .any(|middle| is_keyword_at(text, middle))
            && (word == Word::Case || !is_keyword_at(text, b"in"))
        {
            return Start::Middle;
        }
        let chain = (text.starts_with(b".") && !text.starts_with(b"..")) || text.starts_with(b"&.");
        let before = self
            .previous
            .filter(|previous| previous.depth == self.depth())
            .map(|previous| previous.ends);
        let list = top.is_some_and(Kind::is_list);
        let continues = match before {
            None | Some(Ends::Statement) => chain,
            Some(Ends::Comma) => !list,
            Some(Ends::Chain | Ends::Operator | Ends::Ternary | Ends::Join(_) | Ends::Modifier) => {
                true
            }
        };
        if continues {
            let chain = chain || before == Some(Ends::Chain);
            Start::Continues { chain }
        } else {
            Start::New
        }
    }

    /// Where a line that goes on with the statement at hand goes: a chain's call, or another
    /// line of it.
    fn continued(&self, chain: bool, size: usize) -> usize {
        let ends = self.previous.map(|previous| previous.ends);
        if let Some(Ends::Join(column)) = ends {
            return column;
        }
        if let Some(frame) = self.open.last()
            && frame.kind.is_list()
        {
            return if chain {
                frame.statement.start.saturating_add(size)
            } else {
                frame.statement.start
            };
        }
        let statement = self.statement();
        let past = |column: Option<usize>| {
            column
                .map_or(statement.start, |column| column)
                .saturating_add(size)
        };
        if ends == Some(Ends::Modifier) {
            return statement.start.saturating_add(size);
        }
        match ends {
            _ if chain => past(statement.value),
            Some(Ends::Ternary) => past(statement.value),
            // A list's next item with no value to line up with, as `a, b,` then `c = d`.
            Some(Ends::Comma) => statement.value.unwrap_or(statement.start),
            _ => statement
                .value
                .unwrap_or_else(|| statement.start.saturating_add(size)),
        }
    }

    /// A statement starts in the block at hand: a loop's condition has ended, and a `do` no
    /// longer belongs to it.
    fn condition_ends(&mut self) {
        if let Some(frame) = self.open.last_mut() {
            frame.loop_do = false;
        }
    }

    /// Opens a block or bracket whose closer goes to `close` and whose inside to `body`.
    fn push(&mut self, kind: Kind, close: usize, body: usize) {
        if self.open.len() >= MAX_DEPTH || self.deeper > 0 {
            self.deeper = self.deeper.saturating_add(1);
            return;
        }
        if matches!(kind, Kind::Word(_)) {
            self.blocks += 1;
        }
        self.open.push(Frame {
            kind,
            close,
            body,
            statement: Statement::at(body),
            loop_do: false,
        });
    }

    /// Closes the innermost bracket of `kinds`, if it is the innermost frame.
    fn pop_bracket(&mut self, kinds: &[Kind]) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self
            .open
            .last()
            .is_some_and(|frame| kinds.contains(&frame.kind))
        {
            self.open.pop();
            self.kept = self.kept.min(self.open.len());
        }
    }

    /// Closes the innermost block a keyword opened, and the brackets left open in it.
    fn pop_block(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self.blocks == 0 {
            return;
        }
        if let Some(at) = self
            .open
            .iter()
            .rposition(|frame| matches!(frame.kind, Kind::Word(_)))
        {
            self.open.truncate(at);
            self.kept = self.kept.min(at);
            self.blocks -= 1;
        }
    }
}
