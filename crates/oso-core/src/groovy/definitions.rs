//! What an outline lists of Groovy, and where each starts and ends, from the pieces the reader
//! gives: types and methods, a build file's blocks and tasks, and a Jenkinsfile's stages.
//!
//! Must not depend on: anything but the reader's own types.
//!
//! - A block is a call with a closure that starts a statement, outside everything or right in a
//!   block that is: `android { defaultConfig {`. A task or a stage named by a string is one
//!   at any depth of blocks, under that name.
//! - A call with a closure in a method's body is no block, and a method needs a type, `def` or a
//!   modifier before its name, or its type's name.
//! - A head's name is on its line. Its `{` may be on the next.
//! - Only the [`MAX_OPEN`] outermost of those open at a place are followed, so that what is kept
//!   along the text has a fixed size.

use std::ops::Range;

use super::{Inside, State, Token};

/// The most definitions, one in another, that are followed.
const MAX_OPEN: usize = 8;

/// The longest name, in bytes: a longer one names nothing.
const MAX_NAME: usize = 200;

/// How deep in blocks a plain block is listed.
const BLOCK_LEVELS: usize = 2;

/// The calls that a string names: a Jenkinsfile's stage, and Gradle's tasks.
const NAMED: &[&[u8]] = &[b"stage", b"register", b"create", b"task"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A class, an enum, a trait or a record.
    Type,
    Interface,
    Method,
    /// A call with a closure, a task or a stage.
    Block,
}

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its line's first word to its body's end; to the last piece read while it is open.
    pub range: Range<usize>,
    /// Its name, without quotes.
    pub name: Range<usize>,
    pub kind: Kind,
    /// How many brackets it is in.
    depth: u32,
    /// Whether its body has opened.
    opened: bool,
}

impl Definition {
    /// It, if it is one to list: a block, which is known by its body, has one.
    pub fn listed(self) -> Option<Self> {
        (self.opened || self.kind != Kind::Block).then_some(self)
    }

    /// What it is, as far as it was read, with all that the reader goes on from.
    pub fn read_so_far(&self) -> (Kind, u32, bool) {
        (self.kind, self.depth, self.opened)
    }
}

/// What was read of the statement at hand, on its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Statement {
    /// Nothing, or annotations.
    #[default]
    Start,
    /// Types, `def` and modifiers: a call that comes declares a method.
    Declares,
    /// `class` or the like: its name comes.
    Names(Kind),
    /// `tasks` or `tasks.named`: a call that comes may be a block.
    Chain,
    /// Gradle's `task`: its name comes.
    Task,
    /// `stage(` or the like: a string that comes names it.
    Named,
    /// Anything else.
    Other,
}

/// Follows one line's statements.
struct Lines<'a, F> {
    line: (usize, &'a [u8]),
    open: &'a mut Vec<Definition>,
    defined: F,
    /// How many brackets the place at hand is in, and the statement at hand.
    depth: u32,
    within: u32,
    /// Where the statement starts, its modifiers and annotations with it.
    first: Option<usize>,
    /// Where the name of the statement's call ends, for a block that its string does not name.
    called: usize,
    at: Statement,
}

impl State {
    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in
    /// `open` the definitions it is in, the outermost first, and one whose body has not opened yet.
    /// Gives `defined` each to list that ends in the line, the inner before the outer.
    pub fn read_definitions(
        &mut self,
        (start, line): (usize, &str),
        open: &mut Vec<Definition>,
        defined: impl FnMut(Definition),
    ) {
        let goes_on = self.inside != Inside::Code || self.holes[0].is_some();
        let mut lines = Lines {
            line: (start, line.as_bytes()),
            open,
            defined,
            depth: self.depth,
            within: self.depth,
            first: None,
            called: start,
            // A line that goes on with a string starts no statement.
            at: if goes_on {
                Statement::Other
            } else {
                Statement::Start
            },
        };
        // A head on a line before, whose body or whose `throws` this one may start with.
        let mut waits = !goes_on;
        self.read(line, |range, token| {
            if token != Token::Comment {
                lines.piece(range, token, std::mem::take(&mut waits));
            }
        });
        // A block's `{` is on its line.
        (lines.open).pop_if(|last| !last.opened && last.kind == Kind::Block);
    }
}

impl<F: FnMut(Definition)> Lines<'_, F> {
    fn piece(&mut self, range: Range<usize>, token: Token, first_of_line: bool) {
        let line = self.line.1;
        let text = &line[range.clone()];
        let calls = line.get(range.end) == Some(&b'(');
        let range = self.line.0 + range.start..self.line.0 + range.end;
        if first_of_line
            && text != b"{"
            && !matches!(text, b"extends" | b"implements" | b"throws" | b"permits")
        {
            self.end_waiting();
        }
        match token {
            Token::Open(depth) => {
                self.depth = depth.saturating_add(1);
                if text == b"{" {
                    if let Some(last) =
                        (self.open.last_mut()).filter(|last| !last.opened && last.depth == depth)
                    {
                        last.opened = true;
                        last.range.end = range.end;
                    }
                    self.starts();
                }
            }
            Token::Close(depth) => {
                self.depth = depth;
                if text == b"}" {
                    self.end_waiting();
                    while let Some(mut ended) = self.open.pop_if(|last| last.depth >= depth) {
                        ended.range.end = range.end;
                        ended.listed().into_iter().for_each(&mut self.defined);
                    }
                    self.starts();
                } else if let Some(last) =
                    (self.open.last_mut()).filter(|last| !last.opened && last.depth == depth)
                {
                    last.range.end = range.end;
                }
            }
            Token::Semicolon => {
                self.end_waiting();
                self.starts();
            }
            Token::Operator if text == b"->" => self.starts(),
            // An annotation's, a call's or a list's.
            _ if self.depth > self.within && self.at != Statement::Named => {}
            _ => {
                let first = *self.first.get_or_insert(range.start);
                self.at = self.next(first, range, token, text, calls);
            }
        }
    }

    /// Starts a statement at the place at hand.
    fn starts(&mut self) {
        (self.at, self.first, self.within) = (Statement::Start, None, self.depth);
    }

    /// What the statement is after the piece `text`, of which `calls` says whether a `(` follows
    /// it. Goes into what it defines.
    fn next(
        &mut self,
        first: usize,
        range: Range<usize>,
        token: Token,
        text: &[u8],
        calls: bool,
    ) -> Statement {
        use Statement::{Chain, Declares, Named, Names, Other, Start, Task};
        match (self.at, token) {
            (Start | Declares, Token::Annotation) => self.at,
            (Start | Declares, Token::Keyword) => match text {
                b"class" | b"enum" | b"trait" | b"record" => Names(Kind::Type),
                b"interface" | b"@interface" => Names(Kind::Interface),
                b"def" | b"var" | b"void" | b"boolean" | b"byte" | b"char" | b"double"
                | b"float" | b"int" | b"long" | b"short" | b"public" | b"protected"
                | b"private" | b"abstract" | b"static" | b"final" | b"native" | b"synchronized"
                | b"strictfp" | b"sealed" | b"default" => Declares,
                _ => Other,
            },
            // A type's name may be in capitals, as a constant's is.
            (Names(kind), Token::Type | Token::Name | Token::Call | Token::Constant) => {
                self.define(first, range, kind);
                Other
            }
            // A type and its parameters: `Map<K, List<V>> a(`.
            (Start | Declares, Token::Type) => Declares,
            (Start | Declares, Token::Constant) if text[0].is_ascii_uppercase() => Declares,
            (Declares, Token::Operator) if matches!(text, b"<" | b">" | b"?" | b".") => Declares,
            (Declares, Token::Comma | Token::Property) => Declares,
            (Declares, Token::Call) if calls => {
                self.define(first, range, Kind::Method);
                Other
            }
            // A test's name: `def "adds two numbers"() {`.
            (Declares, Token::String) if calls => {
                if let Some(name) = quoted(&range, text) {
                    self.define(first, name, Kind::Method);
                }
                Other
            }
            (Start | Chain, Token::Name | Token::Property) => Chain,
            (Chain, Token::Operator) if text == b"." => Chain,
            (Start, Token::Call) if text == b"task" && !calls => {
                self.called = range.end;
                Task
            }
            (Start | Chain, Token::Call) if NAMED.contains(&text) && calls => {
                self.called = range.end;
                Named
            }
            (Start, Token::Call) if calls && self.constructs(text) => {
                self.define(first, range, Kind::Method);
                Other
            }
            (Start | Chain, Token::Call) => {
                self.define_block(first, range.end);
                Other
            }
            (Task, Token::Name | Token::Call | Token::Type) => {
                self.define(first, range, Kind::Block);
                Other
            }
            (Task | Named, Token::String) => {
                match quoted(&range, text) {
                    Some(name) => self.define(first, name, Kind::Block),
                    // `stage("Build ${name}")`: a block as any other.
                    None => self.define_block(first, self.called),
                }
                Other
            }
            (Named, _) => {
                self.define_block(first, self.called);
                Other
            }
            _ => Other,
        }
    }

    /// Whether a call of `name` may be a constructor: right in a type, with a capital letter.
    fn constructs(&self, name: &[u8]) -> bool {
        name[0].is_ascii_uppercase() && self.open.last().is_some_and(|last| last.kind == Kind::Type)
    }

    /// Goes into the block of the call from `first` to `end`, if it is not too deep to be listed.
    fn define_block(&mut self, first: usize, end: usize) {
        if self.open.len() < BLOCK_LEVELS {
            self.define(first, first..end, Kind::Block);
        }
    }

    /// Goes into the definition of `name`, if it stands where one is listed: right in those that are
    /// followed, and in no method; a block in blocks alone.
    fn define(&mut self, first: usize, name: Range<usize>, kind: Kind) {
        let right_in = match self.open.last() {
            Some(last) => {
                let holds =
                    last.kind != Kind::Method && (kind != Kind::Block || last.kind == Kind::Block);
                holds && last.opened && self.within == last.depth.saturating_add(1)
            }
            None => self.within == 0,
        };
        if right_in && self.open.len() < MAX_OPEN && (1..=MAX_NAME).contains(&name.len()) {
            self.open.push(Definition {
                range: first..name.end,
                name,
                kind,
                depth: self.within,
                opened: false,
            });
        }
    }

    /// Gives a head that no body followed, as an interface's method.
    fn end_waiting(&mut self) {
        let depth = self.depth;
        if let Some(ended) = self.open.pop_if(|last| !last.opened && last.depth >= depth) {
            ended.listed().into_iter().for_each(&mut self.defined);
        }
    }
}

/// The text of the string `text`, at `range`, between its quotes, if it is whole and has no code.
fn quoted(range: &Range<usize>, text: &[u8]) -> Option<Range<usize>> {
    match text {
        [open @ (b'"' | b'\''), name @ .., close] if open == close && !name.contains(open) => {
            Some(range.start + 1..range.end - 1)
        }
        _ => None,
    }
}
