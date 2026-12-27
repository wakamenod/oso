//! C's and C++'s indentation rules (ADR 0215), as Emacs's cc-mode indents in the Stroustrup
//! style at the buffer's indentation size, over the tokens their lexer (`scan`) finds:
//! strings, characters and numbers with digit separators, `//` and `/* */` comments, C++'s
//! raw strings, preprocessor lines, and the brackets `{ ( [` with `template`'s `<`.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A block's body goes one level past the statement that opens it, and its `}` back there;
//!   a namespace's and a class's body too, a class's `public:` (and Qt's `signals:` and
//!   `private slots:`) and a `switch`'s `case` with the block. A lambda's body goes one level
//!   past the line its `{` is on.
//! - A body with no braces, of `if`, `else`, `for`, `while` or `do`, goes one level past its
//!   statement, and bodies nest; an `else` goes with the `if` it belongs to.
//! - Inside `( [`, a line lines up with the first element; when the opener ends its line, the
//!   elements and a closer on its own line go one level past the opener's line, or inside
//!   brackets, past their first element. A brace list (`= {`) lines up the same, and its `}`
//!   goes back to its statement; in brackets, a level past its line for each bracket.
//! - A statement that goes on goes one level past its first line, once; a `<<` or `>>` lines
//!   up with the first; a declaration's next line goes with it; a constructor's or class's
//!   lines after `:` line up with the first after it, and a line that starts with `,` with
//!   the `:`.
//! - A line inside a `/* */` comment that starts with `*` or is new lines up as cc-mode
//!   lines it up: stars under stars, text under the text after `/*`. Any other there goes as
//!   far as the line the comment opens on, where cc-mode lines it up. A comment line already at column 0 stays there.
//! - A preprocessor line goes to column 0. A line inside a string, a raw string, or a
//!   preprocessor line or `//` comment that `\` goes on with, keeps its indentation.

mod answer;
mod braces;
mod line;
mod objc;
mod scan;

use super::pass::{Head, Lexer, MAX_DEPTH, is_word_byte};
use super::{Answer, Settings};
use answer::comment_line;
use line::{closes, opens};
use objc::Parts;

/// The longest delimiter of a C++ raw string, `R"delimiter(...)delimiter"`.
const RAW_DELIMITER: usize = 16;

/// Whether `word` is one a line starts with at column 0 that makes it an anchor, beside `}`:
/// one a declaration at top level starts with.
fn is_anchor_word(word: &[u8]) -> bool {
    matches!(
        word,
        b"int"
            | b"void"
            | b"char"
            | b"bool"
            | b"long"
            | b"short"
            | b"unsigned"
            | b"signed"
            | b"double"
            | b"float"
            | b"auto"
            | b"static"
            | b"const"
            | b"constexpr"
            | b"inline"
            | b"extern"
            | b"struct"
            | b"class"
            | b"union"
            | b"enum"
            | b"namespace"
            | b"template"
            | b"typedef"
            | b"using"
    )
}

/// What the lexer is inside at a line's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inside {
    Code,
    /// A `/* */` comment whose `/` is at `slash`, with `text` the column of the first text
    /// after `/*` on its first line, if any; `first` until a line after that one is read,
    /// and `star` the column of the last line read if it started with `*`.
    Comment {
        slash: usize,
        text: Option<usize>,
        first: bool,
        star: Option<usize>,
    },
    /// A C++ raw string, closed by `)`, its delimiter and `"`.
    Raw {
        delimiter: [u8; RAW_DELIMITER],
        len: u8,
    },
    /// A line that the `\` ending the line before goes on with: a preprocessor line's or a
    /// `//` comment's.
    Continued,
    /// A string or a character quoted by this byte, which a `\` at the end of a line goes on
    /// to the next.
    Quoted(u8),
}

/// What a frame's opener started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Paren,
    Bracket,
    /// `template`'s parameters, `<...>`.
    Angle,
    /// A brace list: an initializer, an `enum`'s values.
    List,
    /// A block of statements, and what it is the body of.
    Block(Owner),
    /// A class's, a struct's or a union's members.
    Class,
    /// A namespace's or an `extern "C"`'s declarations.
    Namespace,
}

impl Kind {
    /// Whether its lines are elements, lined up, rather than statements.
    fn is_list(self) -> bool {
        matches!(self, Self::Paren | Self::Bracket | Self::Angle | Self::List)
    }
}

/// What a block or a body without braces belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// A function's body, a block statement, a `try`'s: its `}` ends its statement.
    Plain,
    /// An `if`'s, whose `else` may follow.
    If,
    /// A `do`'s, whose `while` follows.
    Do,
    /// A lambda's: its statement goes on after its `}`.
    Lambda,
    /// An `else`'s, which an `if` may follow on its line.
    Else,
    /// A loop's, a `switch`'s or a `catch`'s.
    Other,
}

/// A statement's head that waits for its condition or its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Header {
    None,
    /// `if`, `for`, `while`, `switch` or `catch`, before its `( )` closes.
    Condition(Owner),
    /// Its body comes next, one level past the statement's start.
    Ready(Owner),
}

/// What declaration a statement's words say it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decl {
    None,
    Class,
    Enum,
    Namespace,
}

/// The last token read at a level, for what a `{` after it opens and how the next line goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    None,
    /// A name, or a keyword that is not one of the others.
    Word,
    /// `else`, `do`, `try`, `const`, `noexcept`, `override`, `final` or `mutable`: a block
    /// may follow.
    Blocky,
    /// `return`: a value follows.
    Return,
    /// `]`, or the `)` of a lambda's parameters, after `]`: a lambda's body may follow.
    Close,
    /// Any other `)`.
    Paren,
    /// `}`.
    Brace,
    /// `>`, closing template arguments.
    Angle,
    Comma,
    /// `=`, another operator, or an opener.
    Operator,
    /// A string, a character or a number.
    Literal,
}

/// The statement at hand at a level of statements: a block's, a class's, a namespace's or
/// the top level's.
#[derive(Clone, Copy, Debug)]
struct Statement {
    /// The column it starts at, or none between statements.
    start: Option<usize>,
    header: Header,
    decl: Decl,
    /// It has an `=` or a `return` at its level: a `{` in it opens a list or a lambda.
    value: bool,
    /// It has a `(` at its level, as a function's declaration does.
    paren: bool,
    /// It has a `->` at its level, as a trailing return type does.
    arrow: bool,
    /// The column of its first `<<` or `>>`, which a line that starts with one lines up with.
    stream: Option<usize>,
    /// The column of the first token after a constructor's or a class's `:`, which its next
    /// lines line up with; waiting for that token while `colon_next`. A line that starts
    /// with `,` lines up with the `:` itself, at `colon_at`.
    colon: Option<usize>,
    colon_next: bool,
    colon_at: Option<usize>,
    /// The column of the `do` whose body has ended, whose `while` comes next.
    after_do: Option<usize>,
    prev: Token,
    /// In Objective-C, the parts of a method's head.
    parts: Parts,
    /// In Objective-C, it ends with its line, as `@end` does.
    line: bool,
}

impl Statement {
    const NONE: Self = Self {
        start: None,
        header: Header::None,
        decl: Decl::None,
        value: false,
        paren: false,
        arrow: false,
        stream: None,
        colon: None,
        colon_next: false,
        colon_at: None,
        after_do: None,
        prev: Token::None,
        parts: Parts::NONE,
        line: false,
    };
}

/// A body without braces, open until its statement ends.
#[derive(Clone, Copy, Debug)]
struct Sub {
    /// Where its statement goes.
    body: usize,
    /// Where the statement it is the body of starts.
    header: usize,
    owner: Owner,
}

/// An open bracket, brace or template's `<`.
#[derive(Clone, Copy, Debug)]
struct Frame {
    kind: Kind,
    /// Where its closer goes.
    close: usize,
    /// Where an element or a statement inside it goes.
    body: usize,
    /// In a list, the column of its first element, which the others line up with.
    align: Option<usize>,
    /// In a list, the column where the element at hand starts.
    element: Option<usize>,
    /// For a `( )` after `if` and its kin, the owner of the body after it.
    condition: Option<Owner>,
    /// A `( )` after `]`: a lambda's parameters.
    params: bool,
    /// For a block, where the statement it is the body of starts, for an `else` after it.
    header: usize,
    /// The statement at hand, in a block, a class or a namespace.
    statement: Statement,
    /// The last token read in a list, and whether a `->` came since its last `,`.
    prev: Token,
    arrow: bool,
    /// In Objective-C, the parts of a message.
    parts: Parts,
    /// How many of [`C::subs`] and [`C::ifs`] were there when it opened.
    subs_from: usize,
    ifs_from: usize,
    /// The index past the frame of statements it is in, 0 for the top level.
    level_below: usize,
}

/// The rules of C, or of C++ when `CPP`, with Objective-C's when `OBJC`.
pub(super) struct C<const CPP: bool, const OBJC: bool = false> {
    settings: Settings,
    inside: Inside,
    open: Vec<Frame>,
    /// Frames opened past [`MAX_DEPTH`].
    deeper: usize,
    /// The index past the innermost frame of statements, 0 for the top level.
    level: usize,
    /// The top level's statement.
    top: Statement,
    /// Bodies without braces, oldest first.
    subs: Vec<Sub>,
    /// Where `if`s whose bodies ended start, innermost last, for an `else` that may follow.
    ifs: Vec<usize>,
}

impl<const CPP: bool, const OBJC: bool> Lexer for C<CPP, OBJC> {
    const MORE: &'static [&'static str] = super::pass::OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: Vec::new(),
            deeper: 0,
            level: 0,
            top: Statement::NONE,
            subs: Vec::new(),
            ifs: Vec::new(),
        }
    }

    fn reset(&mut self, settings: Settings) {
        let mut open = std::mem::take(&mut self.open);
        let mut subs = std::mem::take(&mut self.subs);
        let mut ifs = std::mem::take(&mut self.ifs);
        open.clear();
        subs.clear();
        ifs.clear();
        *self = Self::fresh(settings);
        self.open = open;
        self.subs = subs;
        self.ifs = ifs;
    }

    fn is_anchor(line: &[u8]) -> bool {
        match line.first() {
            Some(b'}') => true,
            Some(b'@' | b'-' | b'+') => OBJC && objc::is_anchor(line),
            // The first letters of the anchor words, so most lines cost one comparison.
            Some(b'a'..=b'f' | b'i' | b'l' | b'n' | b's' | b't' | b'u' | b'v') => {
                let end = line
                    .iter()
                    .position(|&byte| !is_word_byte(byte))
                    .unwrap_or(line.len());
                is_anchor_word(&line[..end])
            }
            _ => false,
        }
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

    fn is_in_comment(&self) -> bool {
        matches!(self.inside, Inside::Comment { .. })
    }

    fn line(&mut self, text: &str, indent: usize) {
        self.lex(text, indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        let text = head.text();
        match self.inside {
            Inside::Code => {}
            // As every mode's ([`Head::in_comment`]).
            Inside::Comment { .. } if !new && !matches!(head.first(), None | Some(b'*')) => {
                return Some(Answer::Keep);
            }
            Inside::Comment {
                slash,
                text: after,
                first,
                star,
            } => return Some(comment_line(text, slash, after, first, star)),
            Inside::Raw { .. } | Inside::Quoted(_) | Inside::Continued => {
                return Some(Answer::Keep);
            }
        }
        if text.first() == Some(&b'#') {
            return Some(Answer::Column(0));
        }
        if OBJC && objc::is_at_column_0(text, !new && head.is_flush()) {
            return Some(Answer::Column(0));
        }
        // As cc-mode, a comment line at column 0 stays there.
        if !new && head.is_flush() && (text.starts_with(b"//") || text.starts_with(b"/*")) {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        Some(Answer::Column(self.column_for(text)))
    }
}

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    fn statement(&self) -> &Statement {
        match self.level.checked_sub(1) {
            Some(at) => &self.open[at].statement,
            None => &self.top,
        }
    }

    fn statement_mut(&mut self) -> &mut Statement {
        match self.level.checked_sub(1) {
            Some(at) => &mut self.open[at].statement,
            None => &mut self.top,
        }
    }

    /// Where a statement goes at the level at hand: in the innermost body without braces, or
    /// in the frame of statements.
    fn base(&self) -> usize {
        let (subs_from, _) = self.level_from();
        match (self.subs[subs_from..].last(), self.level.checked_sub(1)) {
            (Some(sub), _) => sub.body,
            (None, Some(at)) => self.open[at].body,
            (None, None) => 0,
        }
    }

    /// Where the frame of statements at hand keeps its bodies and `if`s.
    fn level_from(&self) -> (usize, usize) {
        match self.level.checked_sub(1) {
            Some(at) => (self.open[at].subs_from, self.open[at].ifs_from),
            None => (0, 0),
        }
    }

    /// Whether the innermost frame is one of statements, or there is none.
    fn at_statements(&self) -> bool {
        self.open.len() == self.level
    }

    /// Opens a frame of `kind` whose closer goes to `close` and whose lines to `body`, the
    /// body of a statement that starts at `header`.
    fn push(&mut self, kind: Kind, close: usize, body: usize, header: usize) {
        if self.open.len() >= MAX_DEPTH {
            self.deeper += 1;
            return;
        }
        self.open.push(Frame {
            kind,
            close,
            body,
            align: None,
            element: None,
            condition: None,
            params: false,
            header,
            statement: Statement::NONE,
            prev: Token::Operator,
            arrow: false,
            parts: Parts::NONE,
            subs_from: self.subs.len(),
            ifs_from: self.ifs.len(),
            level_below: self.level,
        });
        if !kind.is_list() {
            self.level = self.open.len();
        }
    }

    /// Closes the innermost frame, and its bodies and `if`s with it.
    fn pop(&mut self) -> Option<Frame> {
        let frame = self.open.pop()?;
        self.subs.truncate(frame.subs_from);
        self.ifs.truncate(frame.ifs_from);
        self.level = frame.level_below;
        Some(frame)
    }

    /// Ends the statement at hand, and the bodies without braces it ends with it, keeping
    /// their `if`s, and `last_if` innermost, for an `else`.
    fn end_statement(&mut self, last_if: Option<usize>) {
        let (subs_from, _) = self.level_from();
        let mark = self.ifs.len();
        if let Some(column) = last_if {
            self.push_if(column);
        }
        let mut after_do = None;
        while self.subs.len() > subs_from {
            let Some(sub) = self.subs.pop() else {
                break;
            };
            match sub.owner {
                Owner::If => self.push_if(sub.header),
                Owner::Do => {
                    after_do = Some(sub.header);
                    break;
                }
                _ => {}
            }
        }
        self.ifs[mark..].reverse();
        let statement = self.statement_mut();
        *statement = Statement::NONE;
        // The `do`'s statement goes on with its `while`.
        statement.after_do = after_do;
    }

    /// The token read last at the level at hand.
    fn prev(&self) -> Token {
        if self.at_statements() {
            self.statement().prev
        } else {
            self.open.last().map_or(Token::None, |frame| frame.prev)
        }
    }

    /// Sets the token read last at the level at hand.
    fn set_prev(&mut self, token: Token) {
        if self.deeper > 0 {
            return;
        }
        if self.at_statements() {
            self.statement_mut().prev = token;
        } else if let Some(frame) = self.open.last_mut() {
            frame.prev = token;
        }
    }

    fn push_if(&mut self, column: usize) {
        if self.ifs.len() < MAX_DEPTH {
            self.ifs.push(column);
        }
    }

    /// Opens a body without braces for the statement at hand, which starts at `header`.
    fn push_sub(&mut self, owner: Owner, header: usize) {
        if self.subs.len() < MAX_DEPTH {
            let body = header + self.settings.indent_size();
            self.subs.push(Sub {
                body,
                header,
                owner,
            });
        }
    }
}
