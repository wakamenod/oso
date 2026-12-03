//! Bash's indentation rules (ADR 0215), as Emacs's sh-mode indents with its defaults, over the
//! tokens their lexer (`scan`) finds: quoted strings, heredocs, comments, the blocks reserved
//! words open and close, `{ }` groups, `( )` subshells, `$( )` and the lists of `=( )`,
//! `$(( ))` and `${ }`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A block's body goes one level past the line its first word is on, or past a `;` before
//!   it on that line, and its closing word (and `then`, `elif`, `else`, `do`) back there: `if`
//!   to `fi`, `for`, `while`, `until` and `select` to `done`, `case` to `esac`, `{` to `}` and
//!   `(` to `)`. A case's patterns go one level past `case`, and their commands one past the
//!   pattern, or with the first command after it on its line.
//! - A body with more after `then`, `do`, `else`, a pattern's `)` or `{` on its line lines
//!   up with it, and that `{`'s `}` goes under the `{`.
//! - A line after one that ends with `&&`, `||` or `|` goes one level past its statement, two
//!   in a condition of `if`, `while` or `until` (one past its test's `[`), and one more each
//!   time the operator at a line's end changes, but from `|` to `&&` or `||`; a line that
//!   starts with an operator stays with the lines before it.
//! - A line after one that ends with `\` lines up with the command's first argument, or with
//!   none, goes one level past the command.
//! - A list over lines, in `=( )`, `$(( ))` or `${ }`, or a `$( )` or `( )` with more after
//!   its opener, lines up with the first after the opener.
//! - A line inside a quoted string or a heredoc keeps its indentation.

mod line;
mod scan;

pub(crate) use line::starts_with_closing_word;
use line::{closes, ends_pattern, is_code_word, is_keyword_at, opens};

use super::pass::{Head, Lexer, MAX_DEPTH};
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
    /// A string quoted by `close` that goes on past its line: `'`, `"` or `` ` ``. With
    /// `escapes`, a `\` escapes the byte after it, as in `"`, `` ` `` and `$'`.
    Quoted {
        close: u8,
        escapes: bool,
    },
    /// The bodies of the heredocs waiting, the first one's now.
    Heredoc,
    /// Past a heredoc whose end the lexer cannot tell: one past [`MAX_HEREDOCS`], with a
    /// terminator longer than [`ID_BYTES`], or one that goes on past its line. Every line
    /// after it keeps its indentation till the pass starts afresh, so that no line Bash reads
    /// as a body's is moved, which could make it the body's end.
    Lost,
}

/// A heredoc whose body follows the line it is named on.
#[derive(Clone, Copy, Debug)]
struct Heredoc {
    /// Its terminator, and its length.
    id: [u8; ID_BYTES],
    len: usize,
    /// Whether tabs may come before the terminator: `<<-`.
    tabs: bool,
}

impl Heredoc {
    /// Whether `line`, a body's line without its line break, ends it.
    fn ends_at(&self, line: &[u8]) -> bool {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let line = if self.tabs {
            let tabs = line.iter().take_while(|&&byte| byte == b'\t').count();
            &line[tabs..]
        } else {
            line
        };
        line.len() == self.len && self.id.get(..self.len).is_some_and(|id| line == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `if` to `fi`.
    If,
    /// `for`, `while`, `until` or `select` to `done`.
    Loop,
    /// `case` to `esac`.
    Case,
    /// A case's pattern, to `;;`, `;&`, `;;&` or `esac`.
    Pattern,
    /// A group's `{`, to `}`.
    Brace,
    /// Commands in `( )`, `$( )`, `<( )` or `>( )`.
    Paren,
    /// A list in `( )`: an array's `=(`, an extended pattern's, a test's.
    List,
    /// An arithmetic `((` or `$((`, to `))`.
    Arith,
    /// A parameter's `${`, to `}`.
    Param,
}

impl Kind {
    /// Whether what it holds is a list, whose lines line up with its first element.
    fn is_list(self) -> bool {
        matches!(self, Self::List | Self::Arith | Self::Param)
    }
}

/// An operator a line goes on after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    And,
    Or,
    /// `|` or `|&`.
    Pipe,
}

/// The statement at hand in a block, and the columns its lines that go on line up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Statement {
    /// Where its first line starts.
    start: usize,
    /// Where the simple command at hand starts.
    command: usize,
    /// The words of that command so far, as far as 2; 2 also past a reserved word whose
    /// words after it are no arguments, as `for`'s.
    words: u8,
    /// Where its first argument starts.
    argument: Option<usize>,
    /// Where a line after an operator goes, and the last operator.
    chain: Option<(usize, Op)>,
    /// Whether its first command is a test's `[` or `[[`.
    test: bool,
}

impl Statement {
    fn at(start: usize) -> Self {
        Self {
            start,
            command: start,
            ..Self::default()
        }
    }
}

/// Where in the frames kept the innermost of each kind a lookup needs is, counting the frame
/// that holds it, so that a closing word, `;;` or `<` finds its frame without a search.
#[derive(Clone, Copy, Debug, Default)]
struct Innermost {
    if_: Option<u16>,
    loop_: Option<u16>,
    case: Option<u16>,
    pattern: Option<u16>,
    brace: Option<u16>,
    paren: Option<u16>,
    /// Whether an arithmetic `((` is open.
    arith: bool,
}

impl Innermost {
    fn of(&self, kind: Kind) -> Option<u16> {
        match kind {
            Kind::If => self.if_,
            Kind::Loop => self.loop_,
            Kind::Case => self.case,
            Kind::Pattern => self.pattern,
            Kind::Brace => self.brace,
            Kind::Paren => self.paren,
            Kind::List | Kind::Arith | Kind::Param => None,
        }
    }

    /// These, with a frame of `kind` at `at` on top.
    fn with(mut self, kind: Kind, at: u16) -> Self {
        let slot = match kind {
            Kind::If => &mut self.if_,
            Kind::Loop => &mut self.loop_,
            Kind::Case => &mut self.case,
            Kind::Pattern => &mut self.pattern,
            Kind::Brace => &mut self.brace,
            Kind::Paren => &mut self.paren,
            Kind::Arith => {
                self.arith = true;
                return self;
            }
            Kind::List | Kind::Param => return self,
        };
        *slot = Some(at);
        self
    }
}

/// A block or bracket still open.
#[derive(Clone, Copy, Debug)]
struct Frame {
    kind: Kind,
    /// Where its closer goes, and a middle word such as `else`.
    close: usize,
    /// Where a statement inside it goes.
    body: usize,
    /// The statement at hand inside it.
    statement: Statement,
    /// In an `if` or a loop, whether its condition is at hand, before `then` or `do`; in a
    /// `case`, before `in`.
    head: bool,
    /// In a `case`, whether a pattern comes next.
    pattern: bool,
    /// The innermost frames of each kind, this one among them.
    innermost: Innermost,
}

/// How the code line before ended, for the line after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Statement,
    /// With `\`: the line after goes on with the command.
    Backslash,
    /// With `&&`, `||` or `|`: the line after goes on with the statement.
    Operator,
}

/// The code line before: how deep it ended and how.
#[derive(Clone, Copy, Debug)]
struct Previous {
    depth: usize,
    ends: Ends,
}

pub(super) struct Bash {
    settings: Settings,
    inside: Inside,
    heredocs: Vec<Heredoc>,
    open: Vec<Frame>,
    /// Blocks and brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// The statement at hand at top level.
    top: Statement,
    previous: Option<Previous>,
    /// Whether a command starts here, where a reserved word counts.
    command_start: bool,
    /// Whether a heredoc on the line at hand has an end the lexer cannot tell.
    lost: bool,
    /// Whether the pass started at an anchor past the buffer's start, so that the lexer
    /// cannot tell whether a heredoc it never saw open goes on around it.
    unsure: bool,
}

impl Lexer for Bash {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            heredocs: Vec::new(),
            open: Vec::new(),
            deeper: 0,
            top: Statement::default(),
            previous: None,
            command_start: true,
            lost: false,
            unsure: false,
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
        line::is_anchor(line)
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if opens(line) {
            column = column.saturating_add(size);
        }
        if closes(head) || ends_pattern(line) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn is_inside(&self) -> bool {
        self.inside != Inside::Code
    }

    fn line(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        if self.inside == Inside::Lost {
            return;
        }
        if self.inside == Inside::Heredoc {
            if self.heredocs.first().is_some_and(|doc| doc.ends_at(bytes)) {
                self.heredocs.remove(0);
                if self.heredocs.is_empty() {
                    self.inside = Inside::Code;
                }
            }
            return;
        }
        let lead = bytes
            .iter()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        let rest = &bytes[lead..];
        if rest.iter().all(|&byte| byte == b'\r') {
            return;
        }
        let code = self.inside == Inside::Code;
        let continued = self.continues() || scan::operator_at(rest).is_some();
        if code && !continued && !self.top_is_list() {
            *self.statement_mut() = Statement::at(indent);
            self.command_start = true;
        }
        if let Some(ends) = self.lex(text, lead, indent, code) {
            self.previous = Some(Previous {
                depth: self.depth(),
                ends,
            });
        }
        if self.lost {
            self.inside = Inside::Lost;
        } else if self.inside == Inside::Code && !self.heredocs.is_empty() {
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
        Some(Answer::Column(self.column(head.text())))
    }
}

impl Bash {
    fn depth(&self) -> usize {
        self.open.len().saturating_add(self.deeper)
    }

    fn statement(&self) -> &Statement {
        self.open.last().map_or(&self.top, |frame| &frame.statement)
    }

    fn statement_mut(&mut self) -> &mut Statement {
        match self.open.last_mut() {
            Some(frame) => &mut frame.statement,
            None => &mut self.top,
        }
    }

    fn top_is_list(&self) -> bool {
        self.open.last().is_some_and(|frame| frame.kind.is_list())
    }

    /// How the code line before ended, if it is as deep as the lexer is now.
    fn ends(&self) -> Ends {
        self.previous
            .filter(|previous| previous.depth == self.depth())
            .map_or(Ends::Statement, |previous| previous.ends)
    }

    /// Whether the next line goes on with the statement of the line before.
    fn continues(&self) -> bool {
        self.ends() != Ends::Statement
    }

    /// Where the innermost frames of each kind are.
    fn kept(&self) -> Innermost {
        self.open
            .last()
            .map_or_else(Innermost::default, |frame| frame.innermost)
    }

    /// The innermost frame of `kind`, one of those [`Innermost`] keeps.
    fn innermost(&self, kind: Kind) -> Option<&Frame> {
        self.open.get(usize::from(self.kept().of(kind)?))
    }

    /// The column for a line that starts with `text`, past its indentation, here.
    fn column(&self, text: &[u8]) -> usize {
        let size = self.settings.indent_size();
        let top = self.open.last();
        if let Some(frame) = top
            && frame.kind.is_list()
        {
            let closer = match frame.kind {
                Kind::Param => b'}',
                _ => b')',
            };
            return if text.first() == Some(&closer) {
                frame.close
            } else {
                frame.body
            };
        }
        let operator = scan::operator_at(text);
        match self.ends() {
            Ends::Operator => {
                if let Some((column, _)) = self.statement().chain {
                    return column;
                }
            }
            Ends::Backslash => {
                if let Some(op) = operator {
                    return self.chained(op, true);
                }
                let statement = self.statement();
                return statement
                    .argument
                    .unwrap_or_else(|| statement.command.saturating_add(size));
            }
            Ends::Statement => {}
        }
        if let Some(op) = operator {
            return self.chained(op, true);
        }
        let close = |kind: Kind| self.innermost(kind).map_or(0, |frame| frame.close);
        if text.first() == Some(&b')') {
            return close(Kind::Paren);
        }
        if is_keyword_at(text, b"}") {
            return close(Kind::Brace);
        }
        if [b"fi" as &[u8], b"then", b"elif", b"else"]
            .iter()
            .any(|word| is_keyword_at(text, word))
        {
            return close(Kind::If);
        }
        if is_keyword_at(text, b"done") || is_keyword_at(text, b"do") {
            return close(Kind::Loop);
        }
        if is_keyword_at(text, b"esac") {
            return close(Kind::Case);
        }
        top.map_or(0, |frame| frame.body)
    }

    /// Where a line after `op` goes in the statement at hand; with `leading`, a line that
    /// starts with it.
    fn chained(&self, op: Op, leading: bool) -> usize {
        let size = self.settings.indent_size();
        let statement = self.statement();
        match statement.chain {
            // A line that starts with an operator stays with the lines before it.
            Some((column, before)) if before == op || before == Op::Pipe || leading => column,
            Some((column, _)) => column.saturating_add(size),
            // In a condition, two levels past its word, or one past its test's `[`.
            None => match self.open.last() {
                Some(frame)
                    if frame.head
                        && !statement.test
                        && matches!(frame.kind, Kind::If | Kind::Loop) =>
                {
                    frame.close.saturating_add(size.saturating_mul(2))
                }
                _ => statement.start.saturating_add(size),
            },
        }
    }

    /// Opens a block or bracket whose closer goes to `close` and whose inside to `body`.
    /// False past [`MAX_DEPTH`].
    fn push(&mut self, kind: Kind, close: usize, body: usize) -> bool {
        if self.open.len() >= MAX_DEPTH || self.deeper > 0 {
            self.deeper = self.deeper.saturating_add(1);
            return false;
        }
        // MAX_DEPTH fits in `u16`.
        let at = u16::try_from(self.open.len()).unwrap_or(u16::MAX);
        let innermost = self.kept().with(kind, at);
        self.open.push(Frame {
            kind,
            close,
            body,
            statement: Statement::at(body),
            head: matches!(kind, Kind::If | Kind::Loop | Kind::Case),
            pattern: false,
            innermost,
        });
        true
    }

    /// Closes the innermost frame, if it is of `kind`.
    fn pop(&mut self, kind: Kind) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if self.open.last().is_some_and(|frame| frame.kind == kind) {
            self.open.pop();
        }
    }

    /// Closes the innermost frame of `kind` and those left open in it.
    fn pop_to(&mut self, kind: Kind) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        if let Some(at) = self.kept().of(kind) {
            self.open.truncate(usize::from(at));
        }
    }
}
