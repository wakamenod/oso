//! Reads one line's pieces, and keeps the state as it goes.
//!
//! Must not depend on: anything but the reader's own types; it sees one line's bytes.
//!
//! - It works on bytes: every sign that means something is ASCII, and the bytes of any other character belong to
//!   the text around them, so a piece never ends inside a character.
//! - Each step passes at least a byte. An argument is looked for to its end on the line, and no farther than
//!   [`MAX_ARGUMENT`], so that a line of commands whose arguments never end costs its length.

use std::hash::{DefaultHasher, Hasher as _};
use std::ops::Range;

use super::{Inside, Math, State, Takes, Token};

/// The sectioning commands, the widest first.
pub(super) const SECTIONS: [&[u8]; 7] = [
    b"part",
    b"chapter",
    b"section",
    b"subsection",
    b"subsubsection",
    b"paragraph",
    b"subparagraph",
];

/// The environments of math; each may have a `*`.
const MATH: [&[u8]; 9] = [
    b"equation",
    b"align",
    b"gather",
    b"multline",
    b"eqnarray",
    b"flalign",
    b"alignat",
    b"math",
    b"displaymath",
];

/// The environments whose text is taken as it stands; each may have a `*`.
const VERBATIM: [&[u8]; 12] = [
    b"verbatim",
    b"Verbatim",
    b"BVerbatim",
    b"LVerbatim",
    b"alltt",
    b"semiverbatim",
    b"lstlisting",
    b"minted",
    b"tcblisting",
    b"Highlighting",
    b"comment",
    b"filecontents",
];

/// The commands that define such an environment, by the name in their first argument.
const DEFINING_VERBATIM: [&[u8]; 6] = [
    b"lstnewenvironment",
    b"DefineVerbatimEnvironment",
    b"RecustomVerbatimEnvironment",
    b"newtcblisting",
    b"NewTCBListing",
    b"newminted",
];

/// The commands whose argument in math is text.
const BOXES: [&[u8]; 8] = [
    b"text",
    b"mbox",
    b"hbox",
    b"textrm",
    b"textbf",
    b"textit",
    b"textnormal",
    b"intertext",
];

/// The commands that define the one after them.
const DEFINING: [&[u8]; 8] = [
    b"newcommand",
    b"renewcommand",
    b"providecommand",
    b"DeclareRobustCommand",
    b"def",
    b"edef",
    b"gdef",
    b"let",
];

/// The commands whose first argument names something, beside those that end in `ref` or hold `cite`.
const NAMING: [&[u8]; 12] = [
    b"label",
    b"input",
    b"include",
    b"includegraphics",
    b"usepackage",
    b"RequirePackage",
    b"documentclass",
    b"LoadClass",
    b"bibliography",
    b"bibliographystyle",
    b"addbibresource",
    b"hyperref",
];

/// The most bytes of an argument that is looked for to its end: a longer one is read as text.
const MAX_ARGUMENT: usize = 1 << 10;

pub(super) struct Reader<'a, F> {
    state: &'a mut State,
    line: &'a [u8],
    at: usize,
    /// The command just before defines the next one.
    defines: bool,
    /// Past the line's last `}` and its last `]`: no argument ends from there on.
    closes: [usize; 2],
    piece: F,
}

/// How many bytes at the start of `text` are such as `is` holds for.
fn run(text: &[u8], is: impl Fn(u8) -> bool) -> usize {
    (text.iter())
        .position(|&byte| !is(byte))
        .unwrap_or(text.len())
}

/// Where `name`, with no `*`, is among `names`, and whether it has one.
fn among(names: &[&[u8]], name: &[u8]) -> Option<(u8, bool)> {
    let (plain, star) = match name.strip_suffix(b"*") {
        Some(plain) => (plain, true),
        None => (name, false),
    };
    let at = names.iter().position(|one| *one == plain)?;
    Some((u8::try_from(at).ok()?, star))
}

/// The hash of an environment's name, never 0.
fn hash(name: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(name);
    hasher.finish().max(1)
}

/// As [`State::takes`].
pub(super) fn takes(state: &State, name: &[u8]) -> Takes {
    if among(&VERBATIM, name).is_some() || state.defined.contains(&hash(name)) {
        Takes::AsItStands
    } else if among(&MATH, name).is_some() {
        Takes::Math
    } else {
        Takes::Text
    }
}

/// As [`super::starts_section`].
pub(super) fn starts_section(text: &[u8]) -> bool {
    let Some(command) = text.strip_prefix(b"\\") else {
        return false;
    };
    let (name, after) = command.split_at(run(command, |byte| byte.is_ascii_alphabetic()));
    let after = after.strip_prefix(b"*").unwrap_or(after);
    SECTIONS.contains(&name) && matches!(after.first(), Some(b'{' | b'['))
}

impl<'a, F: FnMut(Range<usize>, Token)> Reader<'a, F> {
    pub(super) fn new(state: &'a mut State, line: &'a str, piece: F) -> Self {
        let line = line.as_bytes();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let past = |sign: u8| {
            line.iter()
                .rposition(|&byte| byte == sign)
                .map_or(0, |at| at + 1)
        };
        Self {
            state,
            line,
            at: 0,
            defines: false,
            closes: [past(b'}'), past(b']')],
            piece,
        }
    }

    pub(super) fn line(&mut self) {
        if self.line.trim_ascii().is_empty() {
            self.paragraph_ends();
            return;
        }
        while self.at < self.line.len() {
            match self.state.inside {
                Inside::Verbatim(name) => self.verbatim(name),
                _ => self.step(),
            }
        }
    }

    /// What no blank line may stand in ends at one.
    fn paragraph_ends(&mut self) {
        let state = &mut *self.state;
        if !matches!(
            state.inside,
            Inside::Verbatim(_) | Inside::Math(Math::Environment)
        ) {
            state.inside = Inside::Text;
        }
        (state.boxed, state.braces, state.title) = (0, 0, 0);
    }

    fn rest(&self) -> &'a [u8] {
        &self.line[self.at..]
    }

    /// Gives the next `len` bytes as `token`, if there are any.
    fn give(&mut self, len: usize, token: Token) {
        let start = self.at;
        self.at = (start + len).min(self.line.len());
        if self.at > start {
            (self.piece)(start..self.at, token);
        }
    }

    /// How long the group is that starts `past` bytes from here with a `{`, or a `[` if `square`, to its end on this
    /// line, those in it counted.
    fn group(&self, past: usize, square: bool) -> Option<usize> {
        let start = self.at + past;
        if start >= self.closes[usize::from(square)] {
            return None;
        }
        let (open, close) = if square { (b'[', b']') } else { (b'{', b'}') };
        let text = &self.line[start..self.line.len().min(start + MAX_ARGUMENT)];
        let (mut depth, mut at) = (0usize, 0);
        while let Some(&byte) = text.get(at) {
            match byte {
                b'\\' => at += 1,
                _ if byte == open => depth += 1,
                _ if byte == close => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(at + 1);
                    }
                }
                _ => {}
            }
            if depth == 0 {
                return None;
            }
            at += 1;
        }
        None
    }

    /// Whether what is at hand is math, and no text in it.
    fn in_math(&self) -> bool {
        matches!(self.state.inside, Inside::Math(_)) && self.state.boxed == 0
    }

    /// The text of an environment that takes it as it stands, to its `\end{…}`.
    fn verbatim(&mut self, name: u64) {
        let rest = self.rest();
        let ends = |at: &usize| {
            (rest[*at..].strip_prefix(b"\\end{")).is_some_and(|after| {
                let after = &after[..after.len().min(MAX_ARGUMENT)];
                let close = after.iter().position(|&byte| byte == b'}');
                close.is_some_and(|close| hash(&after[..close]) == name)
            })
        };
        match (0..rest.len()).find(ends) {
            Some(at) => {
                self.give(at, Token::Verbatim);
                self.state.inside = Inside::Text;
            }
            None => self.give(rest.len(), Token::Verbatim),
        }
    }

    fn step(&mut self) {
        let rest = self.rest();
        let defines = std::mem::take(&mut self.defines);
        match rest[0] {
            b'%' => self.give(rest.len(), Token::Comment),
            b'\\' => self.command(defines),
            b'$' if self.state.boxed == 0 => self.dollar(),
            b'{' => self.brace(1),
            b'}' => self.brace(-1),
            _ => {
                let len = match run(rest, |byte| {
                    !matches!(byte, b'%' | b'\\' | b'$' | b'{' | b'}')
                }) {
                    // A `$` in a `\text{…}`.
                    0 => 1,
                    len => len,
                };
                self.text(len);
                // `\def \section`.
                self.defines = defines && rest[..len].iter().all(u8::is_ascii_whitespace);
            }
        }
    }

    /// The next `len` bytes, as text of what is at hand.
    fn text(&mut self, len: usize) {
        if self.in_math() {
            self.give(len, Token::Math);
        } else if self.state.title > 0 {
            self.give(len, Token::Title);
        } else {
            self.at += len;
        }
    }

    fn brace(&mut self, by: i8) {
        let state = &mut *self.state;
        if state.boxed > 0 {
            state.boxed = state.boxed.saturating_add_signed(by);
            self.at += 1;
        } else if state.title > 0 {
            state.title = state.title.saturating_add_signed(by);
            let ended = state.title == 0;
            self.give(1, if ended { Token::TitleEnd } else { Token::Title });
        } else {
            if matches!(state.inside, Inside::Math(math) if math != Math::Environment) {
                match state.braces.checked_add_signed(by) {
                    Some(braces) => state.braces = braces,
                    // The braces end that the math stands in.
                    None if by < 0 => state.inside = Inside::Text,
                    None => {}
                }
            }
            self.plain_brace(by);
        }
    }

    fn plain_brace(&mut self, by: i8) {
        if self.in_math() {
            self.give(1, Token::Math);
        } else {
            self.give(1, if by > 0 { Token::Open } else { Token::Close });
        }
    }

    /// A `$` or a `$$`, which starts math, ends its own, and means nothing in any other.
    fn dollar(&mut self) {
        let two = self.rest().starts_with(b"$$");
        let (len, inside) = match (self.state.inside, two) {
            (Inside::Text, true) => (2, Inside::Math(Math::Dollars)),
            (Inside::Text, false) => (1, Inside::Math(Math::Dollar)),
            (Inside::Math(Math::Dollars), true) => (2, Inside::Text),
            (Inside::Math(Math::Dollar), _) => (1, Inside::Text),
            (inside, _) => (1, inside),
        };
        self.give(len, Token::Math);
        if inside != self.state.inside {
            (self.state.inside, self.state.braces) = (inside, 0);
        }
    }

    /// The `\` at hand, with the name or the sign after it.
    fn command(&mut self, defined: bool) {
        let rest = self.rest();
        let expl = self.state.expl;
        let letter = |byte: u8| {
            byte.is_ascii_alphabetic() || byte == b'@' || (expl && matches!(byte, b'_' | b':'))
        };
        let len = run(&rest[1..], letter);
        if len == 0 {
            return self.sign();
        }
        let name = &rest[1..=len];
        let after = &rest[1 + len..];
        if defined {
            return self.give(1 + len, Token::Command);
        }
        match name {
            b"begin" | b"end" => self.environment(name == b"begin"),
            b"verb" | b"lstinline" | b"mintinline" => self.verb(1 + len, name),
            b"url" | b"path" | b"href" => {
                self.give(1 + len, Token::Command);
                self.named();
            }
            b"ExplSyntaxOn" | b"ExplSyntaxOff" => {
                self.state.expl = name.ends_with(b"On");
                self.give(1 + len, Token::Command);
            }
            _ if DEFINING_VERBATIM.contains(&name) => {
                self.give(1 + len, Token::Command);
                self.defines_verbatim(name == b"newminted");
            }
            _ if BOXES.contains(&name) && self.in_math() && after.first() == Some(&b'{') => {
                self.give(1 + len, Token::Command);
                self.state.boxed = 1;
                self.at += 1;
            }
            _ if NAMING.contains(&name)
                || name.ends_with(b"ref")
                || name.windows(4).any(|part| part == b"cite") =>
            {
                self.give(1 + len, Token::Command);
                self.named();
            }
            _ => match SECTIONS.iter().position(|one| *one == name) {
                Some(level) => self.section(1 + len, level),
                None => {
                    self.defines = DEFINING.contains(&name);
                    self.give(1 + len, Token::Command);
                }
            },
        }
    }

    /// A `\` and a sign, which may start or end math. At the line's end the `\` is alone.
    fn sign(&mut self) {
        let rest = self.rest();
        let inside = self.state.inside;
        let math = match rest.get(1) {
            Some(b'(') if inside == Inside::Text => Some(Inside::Math(Math::Parenthesis)),
            Some(b'[') if inside == Inside::Text => Some(Inside::Math(Math::Bracket)),
            Some(b')') if inside == Inside::Math(Math::Parenthesis) => Some(Inside::Text),
            Some(b']') if inside == Inside::Math(Math::Bracket) => Some(Inside::Text),
            _ => None,
        };
        if let Some(inside) = math {
            self.give(2, Token::Math);
            (self.state.inside, self.state.boxed, self.state.braces) = (inside, 0, 0);
            return;
        }
        // The whole of the character after it.
        let more = run(rest.get(2..).unwrap_or_default(), |byte| {
            byte & 0xC0 == 0x80
        });
        self.give(2 + more, Token::Command);
    }

    /// `\begin` or `\end`, and the name in its braces.
    fn environment(&mut self, begins: bool) {
        let token = if begins { Token::Begin } else { Token::End };
        self.give(if begins { 6 } else { 4 }, token);
        let rest = self.rest();
        let blanks = run(rest, |byte| byte.is_ascii_whitespace());
        let Some(len) = self.group(blanks, false) else {
            return;
        };
        self.at += blanks + 1;
        let name = &rest[blanks + 1..blanks + len - 1];
        self.give(name.len(), Token::Environment);
        self.at += 1;
        let state = &mut *self.state;
        if !begins {
            if among(&MATH, name).is_some() && state.inside == Inside::Math(Math::Environment) {
                (state.inside, state.boxed) = (Inside::Text, 0);
            }
        } else {
            match takes(state, name) {
                Takes::AsItStands => state.inside = Inside::Verbatim(hash(name)),
                Takes::Math if state.inside == Inside::Text => {
                    state.inside = Inside::Math(Math::Environment);
                }
                Takes::Math | Takes::Text => {}
            }
        }
    }

    /// The environment that the command just read defines: `{name}`, or for minted `[name]`, or `{lang}` for `langcode`.
    fn defines_verbatim(&mut self, minted: bool) {
        let named = if minted { self.group(0, true) } else { None };
        let square = named.is_some();
        if !minted {
            self.options();
        }
        let Some(len) = named.or_else(|| self.group(0, false)) else {
            return;
        };
        let name = &self.rest()[1..len - 1];
        let hash = if minted && !square {
            hash(&[name, b"code"].concat())
        } else {
            hash(name)
        };
        let defined = &mut self.state.defined;
        if let Some(free) = (defined.iter()).position(|&one| one == hash || one == 0) {
            defined[free] = hash;
        }
        self.at += 1;
        self.give(len - 2, Token::Environment);
        self.at += 1;
    }

    /// Passes blanks and the `[…]` after a command.
    fn options(&mut self) {
        loop {
            let rest = self.rest();
            let blanks = run(rest, |byte| byte.is_ascii_whitespace());
            let Some(len) = self.group(blanks, true) else {
                return;
            };
            self.at += blanks + len;
        }
    }

    /// The argument of the command just read that names something, after its options.
    fn named(&mut self) {
        if self.rest().first() == Some(&b'*') {
            self.at += 1;
        }
        self.options();
        if let Some(len) = self.group(0, false) {
            self.at += 1;
            self.give(len - 2, Token::Key);
            self.at += 1;
        }
    }

    /// The command of `len` bytes that starts a section, its options, and the brace of its title.
    fn section(&mut self, len: usize, level: usize) {
        let after = &self.rest()[len..];
        let after = after.strip_prefix(b"*").unwrap_or(after);
        if !matches!(after.first(), Some(b'{' | b'[')) || self.state.title > 0 {
            return self.give(len, Token::Command);
        }
        let star = usize::from(self.rest()[len] == b'*');
        self.give(
            len + star,
            Token::Section(u8::try_from(level).unwrap_or(u8::MAX)),
        );
        self.options();
        if self.rest().first() == Some(&b'{') {
            self.state.title = 1;
            self.give(1, Token::TitleStart);
        }
    }

    /// `\verb|…|`, whose text stands between two signs of any kind, and those that may have braces or options too.
    fn verb(&mut self, len: usize, name: &[u8]) {
        self.give(len, Token::Command);
        if name == b"verb" {
            self.at += usize::from(self.rest().first() == Some(&b'*'));
        } else {
            self.options();
        }
        if name == b"mintinline"
            && let Some(len) = self.group(0, false)
        {
            self.at += len;
        }
        let rest = self.rest();
        let braces = (name != b"verb").then(|| self.group(0, false)).flatten();
        let len = braces.or_else(|| {
            let &sign = rest.first().filter(|byte| byte.is_ascii_punctuation())?;
            let most = &rest[1..rest.len().min(MAX_ARGUMENT)];
            let close = most.iter().position(|&byte| byte == sign)?;
            Some(close + 2)
        });
        self.give(len.unwrap_or(0), Token::Verbatim);
    }
}
