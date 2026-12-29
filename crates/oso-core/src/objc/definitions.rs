//! What an outline lists of Objective-C, and where each starts and ends, from the pieces the reader
//! gives: classes, categories and protocols, their methods, C's functions and types, and C++'s
//! classes and namespaces.
//!
//! Must not depend on: anything but the reader's own types.
//!
//! - A class lasts from its `@interface` to its `@end`, with no bracket to say so. What is in it
//!   stands in as many brackets as it does.
//! - A function is a name with arguments whose `{` follows, outside every bracket but a
//!   namespace's. One with a `;` is a declaration, and is not listed, but for a method's.
//! - A method's name is all of its parts, with the arguments between them: `a:(int)b c:`.
//! - Only the [`MAX_OPEN`] outermost of those open at a place are followed, so that what is kept
//!   along the text has a fixed size.

use std::ops::Range;

use super::{Inside, State, Token};

/// The most definitions, one in another, that are followed.
const MAX_OPEN: usize = 8;

/// The longest name, in bytes: a longer one is cut after its last part that fits, or names nothing.
const MAX_NAME: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An `@interface`, a category's too.
    Class,
    Implementation,
    Protocol,
    Method,
    Function,
    /// A `struct`, an `enum`, a `union`, an `NS_ENUM` or a C++ class.
    Type,
    /// A C++ namespace, or an `extern "C"`, which has no name and is not listed.
    Namespace,
}

impl Kind {
    /// Whether it lasts to an `@end`.
    fn ends_at_end(self) -> bool {
        matches!(self, Self::Class | Self::Implementation | Self::Protocol)
    }
}

/// How far a definition was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// Its body has not opened yet.
    Head,
    Body,
    /// A `typedef`'s body has ended: its name comes.
    Tail,
}

/// A definition, in the offsets of the text it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// From its line's first word to its end; to the last piece read while it is open.
    pub range: Range<usize>,
    /// Its name, in its range, as moving both past an edit needs; empty where none was read.
    pub name: Range<usize>,
    pub kind: Kind,
    /// How many brackets it is in.
    depth: u32,
    read: Read,
    /// Whether it has a name.
    named: bool,
    /// How long the name of a method is while parts may follow, which only fit up to a length.
    name_len: usize,
}

impl Definition {
    /// It, if it is one to list: it has a name, and a body where one is due.
    pub fn listed(self) -> Option<Self> {
        let whole = self.read != Read::Head || self.kind == Kind::Method;
        (self.named && whole).then_some(self)
    }

    /// What it is, as far as it was read, with all that the reader goes on from.
    pub fn read_so_far(&self) -> (Kind, u32, Read, bool, usize) {
        let name_len = if self.read == Read::Head {
            self.name_len
        } else {
            0
        };
        (self.kind, self.depth, self.read, self.named, name_len)
    }
}

/// What was read of the statement at hand, on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Statement {
    /// Nothing that says what it is.
    Start,
    /// `@interface` or the like: its name comes.
    Class(Kind),
    /// A class's name: a category's `(…)` may come.
    Category,
    /// In a category's `(…)`.
    InCategory,
    /// `struct` or the like: its name or its `{` comes.
    Type,
    /// `typedef`.
    Typedef,
    /// `NS_ENUM(`: a type, a comma and its name come.
    Macro,
    /// `namespace`: its name comes.
    Namespace,
    /// `extern`: a `"C"` may come.
    Extern,
    /// Anything else.
    Other,
}

/// Follows one line's statements.
struct Lines<'a, F> {
    line: (usize, &'a [u8]),
    open: &'a mut Vec<Definition>,
    defined: F,
    /// How many brackets the place at hand is in.
    depth: u32,
    /// Where the statement starts.
    first: Option<usize>,
    /// Where the name with arguments at hand starts, its `A::` with it.
    name: usize,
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
        let text = line.trim_start();
        let directive = self.directive || (self.inside == Inside::Code && text.starts_with('#'));
        let mut lines = Lines {
            line: (start, line.as_bytes()),
            open,
            defined,
            depth: self.brackets.depth,
            first: None,
            name: start,
            at: Statement::Start,
        };
        if directive {
            self.read(line, |_, _| {});
            // A branch of an `#if` starts with the brackets the first one did.
            lines.goes_back(self.brackets.depth);
            return;
        }
        // A method's head goes on over lines, whatever they start with.
        let mut first = self.inside == Inside::Code && !self.method;
        self.read(line, |range, token| {
            if token != Token::Comment {
                lines.piece(range, token, std::mem::take(&mut first));
            }
        });
        // A class's name is all of its head that is needed: its body starts with the next line.
        if let Some(last) = lines.open.last_mut().filter(|last| last.kind.ends_at_end()) {
            last.read = Read::Body;
        }
    }
}

impl<F: FnMut(Definition)> Lines<'_, F> {
    fn piece(&mut self, range: Range<usize>, token: Token, first_of_line: bool) {
        let line = self.line.1;
        let text = &line[range.clone()];
        let next = &line[range.end..];
        let at = self.line.0 + range.start..self.line.0 + range.end;
        if first_of_line {
            self.starts_line(range.start, token, text, at.start);
        }
        match token {
            Token::Open(depth) => self.opens(depth, text, &at),
            Token::Close(depth) => self.closes(depth, text, &at),
            Token::Semicolon => self.semicolon(at.end),
            Token::Keyword if text.starts_with(b"@") => self.at_word(&at, text),
            _ if self.goes_on_name(&at, token, next) => {}
            _ => {
                let first = *self.first.get_or_insert(at.start);
                self.at = self.next(first, &at, token, text, next);
            }
        }
    }

    /// The first piece of a line. A `-` or `+` at its start is a method's. What waits for a body that
    /// this line does not go on with has none.
    fn starts_line(&mut self, column: usize, token: Token, text: &[u8], start: usize) {
        let depth = self.depth;
        let method = column == 0
            && token == Token::Operator
            && matches!(text, b"-" | b"+")
            && self
                .line
                .1
                .get(1)
                .is_some_and(|&b| b == b'(' || b.is_ascii_whitespace());
        let goes_on = matches!(
            token,
            Token::Open(_) | Token::Close(_) | Token::Comma | Token::Directive
        ) || matches!(text, b":" | b"const" | b"noexcept" | b"-");
        if method || !goes_on {
            self.open.pop_if(|last| {
                last.read == Read::Head && last.depth >= depth && last.kind != Kind::Type
            });
        }
        if method && self.stands_free() && self.open.len() < MAX_OPEN {
            self.push(start, start..start, Kind::Method);
        }
    }

    /// Whether what stands here is outside every bracket but a namespace's, and in no function.
    fn stands_free(&self) -> bool {
        match self.open.last() {
            Some(last) if last.kind.ends_at_end() => self.depth == last.depth,
            Some(last) if last.kind == Kind::Namespace && last.read == Read::Body => {
                self.depth == last.depth.saturating_add(1)
            }
            Some(_) => false,
            None => self.depth == 0,
        }
    }

    fn push(&mut self, first: usize, name: Range<usize>, kind: Kind) {
        let named = !name.is_empty() && name.len() <= MAX_NAME;
        self.open.push(Definition {
            range: first..name.end.max(first),
            name: if named { name } else { first..first },
            kind,
            depth: self.depth,
            read: Read::Head,
            named,
            name_len: 0,
        });
    }

    /// Goes into the definition of `name`, if it stands where one is listed. One whose body has not
    /// come gives way to it: `struct a b() {`.
    fn define(&mut self, first: usize, name: Range<usize>, kind: Kind) {
        let depth = self.depth;
        self.open.pop_if(|last| {
            last.read == Read::Head && last.depth == depth && !last.kind.ends_at_end()
        });
        if self.stands_free() && self.open.len() < MAX_OPEN {
            self.push(first, name, kind);
        }
    }

    /// Takes a part of the name of the method whose head is open, or the name of a `typedef` whose
    /// body has ended. Whether the piece was read so.
    fn goes_on_name(&mut self, at: &Range<usize>, token: Token, next: &[u8]) -> bool {
        let depth = self.depth;
        let Some(last) = self.open.last_mut().filter(|last| last.depth == depth) else {
            return false;
        };
        if last.read == Read::Tail {
            if matches!(
                token,
                Token::Name | Token::Type | Token::Constant | Token::Call
            ) {
                last.name = at.clone();
                last.named = at.len() <= MAX_NAME;
            }
            last.range.end = at.end;
            return true;
        }
        if last.kind != Kind::Method || last.read != Read::Head {
            return false;
        }
        last.range.end = at.end;
        // What a macro says after the name, `API(a)`, is no part of it.
        let part = next.starts_with(b":");
        if token == Token::Call && (part || !last.named) {
            let end = at.end + usize::from(part);
            let start = if last.named {
                last.name.start
            } else {
                at.start
            };
            if end - start <= MAX_NAME {
                last.name = start..end;
                last.named = true;
                last.name_len = end - start;
            }
        }
        true
    }

    /// What the statement is after the piece `text`. Goes into what it defines.
    fn next(
        &mut self,
        first: usize,
        at: &Range<usize>,
        token: Token,
        text: &[u8],
        next: &[u8],
    ) -> Statement {
        use Statement::{
            Category, Class, Extern, InCategory, Macro, Namespace, Other, Start, Type, Typedef,
        };
        if !matches!(text, b":" | b"~") && !self.line.1[..at.start - self.line.0].ends_with(b"::") {
            self.name = at.start;
        }
        let is_name = matches!(
            token,
            Token::Name | Token::Type | Token::Constant | Token::Call
        );
        match (self.at, token) {
            (Class(kind), _) if is_name => {
                self.define(first, at.clone(), kind);
                Category
            }
            (InCategory, _) => InCategory,
            (Start | Typedef, Token::Keyword) => match text {
                b"typedef" => Typedef,
                b"struct" | b"union" | b"enum" | b"class" => {
                    self.define(first, first..first, Kind::Type);
                    Type
                }
                b"namespace" => {
                    self.define(first, first..first, Kind::Namespace);
                    Namespace
                }
                b"extern" => Extern,
                _ => self.at,
            },
            // `enum class A`, `struct __attribute__((packed)) A`.
            (Type, Token::Keyword | Token::Directive) => self.at,
            (Type | Namespace, _) if is_name => {
                let depth = self.depth;
                if let Some(last) = (self.open.last_mut())
                    .filter(|last| last.read == Read::Head && last.depth == depth && !last.named)
                {
                    last.name = at.clone();
                    last.named = at.len() <= MAX_NAME;
                    last.range.end = at.end;
                }
                // What a macro such as `API(a)` says stands before it: the last name is the type's.
                if token == Token::Call { self.at } else { Start }
            }
            (Extern, Token::String) if text == b"\"C\"" => {
                self.define(first, first..first, Kind::Namespace);
                Other
            }
            (Start | Typedef, Token::Call) if is_enum(text) => {
                self.define(first, first..first, Kind::Type);
                Macro
            }
            (Macro, _) if is_name => {
                // One in another type is not followed: its name is not that one's.
                if let Some(last) = (self.open.last_mut())
                    .filter(|last| last.kind == Kind::Type && last.read == Read::Head)
                {
                    last.name = at.clone();
                    last.named = at.len() <= MAX_NAME;
                    last.range.end = at.end;
                }
                Macro
            }
            (Start | Extern, Token::Call) if next.starts_with(b"(") => {
                self.define(first, self.name..at.end, Kind::Function);
                Start
            }
            (_, Token::Equals) => {
                let depth = self.depth;
                self.open
                    .pop_if(|last| last.read == Read::Head && last.depth == depth);
                Other
            }
            _ => self.at,
        }
    }

    fn at_word(&mut self, at: &Range<usize>, text: &[u8]) {
        let kind = match text {
            b"@end" => {
                self.depth = 0;
                self.ends_class(Some(at.end), at.start);
                self.at = Statement::Other;
                return;
            }
            // In a line, `@protocol(A)` names one.
            _ if at.start > self.line.0 => {
                self.at = Statement::Other;
                return;
            }
            b"@interface" => Kind::Class,
            b"@implementation" => Kind::Implementation,
            b"@protocol" => Kind::Protocol,
            _ => {
                self.at = Statement::Other;
                return;
            }
        };
        self.depth = 0;
        self.ends_class(None, at.start);
        self.first = Some(at.start);
        self.at = Statement::Class(kind);
    }

    /// Ends the class that is open, at its `@end` or before the next one, and all that is in it.
    fn ends_class(&mut self, end: Option<usize>, before: usize) {
        while let Some(mut ended) = self.open.pop() {
            let mut to = before;
            if ended.kind.ends_at_end() {
                // Its `@end` may be on its own line: `@protocol A <B> @end`.
                ended.read = Read::Body;
                to = end.unwrap_or(before);
            }
            ended.range.end = to.max(ended.range.end);
            ended.listed().into_iter().for_each(&mut self.defined);
        }
    }

    /// Ends what is open in more brackets than the branch that starts here has.
    fn goes_back(&mut self, depth: u32) {
        if depth >= self.depth {
            return;
        }
        let end = self.line.0;
        while let Some(mut ended) = self.open.pop_if(|last| {
            !last.kind.ends_at_end() && last.read == Read::Body && last.depth >= depth
        }) {
            ended.range.end = end.max(ended.range.end);
            ended.listed().into_iter().for_each(&mut self.defined);
        }
    }

    fn opens(&mut self, depth: u32, text: &[u8], at: &Range<usize>) {
        self.depth = depth.saturating_add(1);
        if self.at == Statement::Category && text == b"(" {
            self.at = Statement::InCategory;
            return;
        }
        if text != b"{" {
            return;
        }
        if let Some(last) = (self.open.last_mut()).filter(|last| {
            last.read == Read::Head && last.depth == depth && !last.kind.ends_at_end()
        }) {
            last.read = Read::Body;
            last.range.end = at.end;
        }
        self.starts();
    }

    fn closes(&mut self, depth: u32, text: &[u8], at: &Range<usize>) {
        self.depth = depth;
        if self.at == Statement::InCategory && text == b")" {
            if let Some(last) = self.open.last_mut().filter(|last| last.kind.ends_at_end()) {
                last.name.end = at.end;
                last.range.end = at.end;
            }
            self.at = Statement::Other;
            return;
        }
        if text != b"}" {
            if let Some(last) = self
                .open
                .last_mut()
                .filter(|last| last.read == Read::Head && last.depth == depth)
            {
                last.range.end = at.end;
            }
            return;
        }
        let ends = |last: &mut Definition| !last.kind.ends_at_end() && last.depth >= depth;
        while let Some(mut ended) = self.open.pop_if(ends) {
            ended.range.end = at.end;
            let waits = ended.kind == Kind::Type
                && !ended.named
                && ended.read == Read::Body
                && ended.depth == depth;
            if waits {
                ended.read = Read::Tail;
                self.open.push(ended);
                break;
            }
            ended.listed().into_iter().for_each(&mut self.defined);
        }
        self.starts();
    }

    fn semicolon(&mut self, end: usize) {
        let depth = self.depth;
        let ends = |last: &mut Definition| match last.read {
            Read::Head | Read::Tail => last.depth >= depth,
            Read::Body => false,
        };
        if let Some(mut ended) = self.open.pop_if(ends) {
            ended.range.end = end;
            ended.listed().into_iter().for_each(&mut self.defined);
        }
        self.starts();
    }

    /// Starts a statement at the place at hand.
    fn starts(&mut self) {
        (self.at, self.first) = (Statement::Start, None);
    }
}

/// Whether a macro of this name declares an enum: `NS_ENUM`, `NS_OPTIONS`, `CF_CLOSED_ENUM`.
fn is_enum(name: &[u8]) -> bool {
    name.ends_with(b"_ENUM") || name.ends_with(b"_OPTIONS")
}
