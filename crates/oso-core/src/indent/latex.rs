//! The indentation rules of LaTeX (ADR 0389, step 2): what an environment holds goes one size in from its `\begin`, unless
//! its first line says otherwise, and text outside them, as what `document` holds, stays where it is.
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - What is a command, math or text as it stands, the reader that the colours come from tells.
//! - **An environment whose first line stands flush with its `\begin` keeps its lines flush.** Its first line is the
//!   first that is neither blank nor a comment, whatever it starts with: an `\item` and a `\label` are one. What a
//!   command makes of a line can thus not change what the next one makes of it.
//! - **A line deeper than the first one stays as much deeper,** so that a drawing or a command's arguments keep their
//!   shape. An `\item` stands with the first line.
//! - **These stay as they are written:** text as it stands, with the line that ends it, as blanks before that `\end`
//!   are text too; lines in math over lines; and lines in braces or a `[` that a line before left open. A new line
//!   there goes where the line before is.
//! - The line of an `\end`, and of a `}`, a `]` or a `\]` that ends what a line before opened, stands with that line. An
//!   `\end` with no `\begin` stays.
//! - A pass starts at a section's command at column 0, or at the text's start, as a save does. One that starts at a
//!   section has read the text before it from the start, so that a line goes where a save puts it: what the document
//!   defined, what is open, and whether the section is but text as it stands. Past [`LOOK_BACK`] it knows of that
//!   only what was defined in so much of the text, as a preamble does.

use std::ops::Range;

use super::pass::{Head, Lexer, MAX_DEPTH, measure};
use super::{Answer, LINE_LOOKBACK, Settings};
use crate::latex::{State, Takes, Token, starts_section};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// How much of the text's start a pass that starts later reads for what the document defines.
const LOOK_BACK: usize = LINE_LOOKBACK;

/// What is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// An environment.
    Environment,
    /// One of items.
    List,
    /// An environment of math, or `\[`.
    Math,
    /// An environment of text as it stands.
    Verbatim,
    /// A `{`.
    Group,
    /// A `[` at a line's end.
    Bracket,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// The column its line is written at, and the one it gets.
    written: usize,
    at: usize,
    /// The column that its first line is written at, once it is known, and the one that line gets.
    first: Option<(usize, usize)>,
}

pub(super) struct Latex {
    settings: Settings,
    state: State,
    open: Vec<Open>,
    /// How many more than [`MAX_DEPTH`] are open.
    deeper: usize,
    /// Whether the line before opened the innermost one.
    just_opened: bool,
    /// The column of the nearest line before that is not blank.
    last: usize,
    /// The pieces of a line, kept for the next one's.
    pieces: Vec<(Range<usize>, Token)>,
    /// The text read from its start, and how far, for the passes that start later.
    start: Option<Box<(usize, Latex)>>,
}

/// What the environment `name` is, as `state` knows it, if it adds a level.
fn kind_of(name: &str, state: &State) -> Option<Kind> {
    Some(match (state.takes(name), name) {
        (Takes::AsItStands, _) => Kind::Verbatim,
        (Takes::Math, _) => Kind::Math,
        (Takes::Text, "document") => return None,
        (Takes::Text, "itemize" | "enumerate" | "description" | "thebibliography") => Kind::List,
        (Takes::Text, _) => Kind::Environment,
    })
}

/// Whether a line that starts with `head` ends an environment.
pub(crate) fn starts_with_end(head: &[u8]) -> bool {
    (head.strip_prefix(b"\\end")).is_some_and(|after| after.trim_ascii_start().starts_with(b"{"))
}

impl Latex {
    /// What `\end` ends: the innermost environment that stands in no group opened after it.
    fn environment(&self) -> Option<&Open> {
        (self.open.last()).filter(|open| !matches!(open.kind, Kind::Group | Kind::Bracket))
    }

    fn opens(&mut self, kind: Kind, written: usize, at: usize) {
        if self.open.len() < MAX_DEPTH {
            self.open.push(Open {
                kind,
                written,
                at,
                first: None,
            });
            self.just_opened = true;
        } else {
            self.deeper += 1;
        }
    }

    /// Ends the innermost one of those `is` holds for, with what was forgotten in it. What `\end` ends stands in no
    /// group opened after it, and so does math.
    fn closes(&mut self, is: impl Fn(Kind) -> bool, in_groups: bool) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let grouped = |kind| matches!(kind, Kind::Group | Kind::Bracket);
        let stops = |open: &Open| is(open.kind) || (!in_groups && grouped(open.kind));
        if let Some(at) = (self.open.iter()).rposition(stops)
            && is(self.open[at].kind)
        {
            self.open.truncate(at);
        }
    }

    /// Reads the lines of `rope` from `at` to `to`, a line's start, or to the last one within [`LOOK_BACK`].
    fn read_to(&mut self, at: &mut usize, rope: &Rope, to: usize) {
        let end = rope.clip_offset(to.min(LOOK_BACK), Bias::Left);
        if end <= *at {
            return;
        }
        let text: String = rope.chunks_in_range(*at..end).collect();
        for line in text.split_inclusive('\n') {
            if line.ends_with('\n') {
                let column = measure(line, self.settings.tab_width()).column;
                self.line(line.trim_end_matches(['\r', '\n']), column);
                *at += line.len();
            }
        }
    }

    /// The column of the lines of `open`, whose first line is written at `first`, or is a new one.
    fn holds(&self, open: &Open, first: Option<usize>) -> usize {
        match (open.first, first) {
            (Some((_, column)), _) => column,
            (None, Some(first)) if first <= open.written => open.at,
            (None, _) => open.at.saturating_add(self.settings.indent_size()),
        }
    }
}

impl Lexer for Latex {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            open: Vec::new(),
            deeper: 0,
            just_opened: false,
            last: 0,
            pieces: Vec::new(),
            start: None,
        }
    }

    /// A section may stand in an environment: a pass that comes to one goes on as it was.
    fn reset(&mut self, _settings: Settings) {}

    fn look_ahead(&mut self, rope: &Rope, from: usize, before: Option<&mut Self>) {
        if from == 0 {
            return;
        }
        let (defined, start) = match before {
            Some(before) => (Some(before.state), before.start.take()),
            None => (None, None),
        };
        let mut start = start.unwrap_or_else(|| Box::new((0, Self::fresh(self.settings))));
        start.1.read_to(&mut start.0, rope, from);
        let (at, read) = &*start;
        if *at == from {
            self.state = read.state;
            self.open.clone_from(&read.open);
            (self.deeper, self.just_opened, self.last) = (read.deeper, read.just_opened, read.last);
        } else {
            // A pass before this one knows what this one's start did, and more.
            self.state.knows(&defined.unwrap_or(read.state));
        }
        self.start = Some(start);
    }

    fn is_anchor(line: &[u8]) -> bool {
        starts_section(line)
    }

    fn is_inside(&self) -> bool {
        self.state.is_as_it_stands()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            self.state.read(text, |_, _| {});
            return;
        }
        let line = &text.as_bytes()[written.bytes..];
        // What never moves says nothing of where the others stand.
        let moves = !self.state.is_as_it_stands() && !self.state.is_in_displayed_math();
        if moves
            && line[0] != b'%'
            && !starts_with_end(line)
            && let Some(mut last) = self.open.pop()
        {
            last.first = last
                .first
                .or_else(|| Some((written.column, self.holds(&last, Some(written.column)))));
            self.open.push(last);
        }
        self.last = indent;
        self.just_opened = false;
        let mut before = None;
        // The pieces first: what an environment is, the state past them knows.
        let mut pieces = std::mem::take(&mut self.pieces);
        pieces.clear();
        (self.state).read(text, |range, token| pieces.push((range, token)));
        for (range, token) in pieces.drain(..) {
            let piece = &text[range];
            match token {
                Token::Environment if before == Some(Token::Begin) => {
                    if let Some(kind) = kind_of(piece, &self.state) {
                        self.opens(kind, written.column, indent);
                    }
                }
                Token::Environment if before == Some(Token::End) && piece != "document" => {
                    self.closes(|kind| !matches!(kind, Kind::Group | Kind::Bracket), false);
                }
                Token::Math if piece == "\\[" => self.opens(Kind::Math, written.column, indent),
                Token::Math if piece == "\\]" => self.closes(|kind| kind == Kind::Math, false),
                Token::Open | Token::TitleStart => self.opens(Kind::Group, written.column, indent),
                Token::Close | Token::TitleEnd => self.closes(|kind| kind == Kind::Group, true),
                _ => {}
            }
            before = Some(token);
        }
        self.pieces = pieces;
        let code = (text.trim_end().strip_suffix('%')).unwrap_or(text.trim_end());
        if !self.state.is_as_it_stands() && code.ends_with('[') && !code.ends_with("\\[") {
            self.opens(Kind::Bracket, written.column, indent);
        } else if line[0] == b']' {
            self.closes(|kind| kind == Kind::Bracket, true);
        }
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.state.is_as_it_stands() {
            return Some(if new {
                Answer::Column(self.last)
            } else {
                Answer::Keep
            });
        }
        if self.deeper > 0 {
            return None;
        }
        let text = head.text();
        if starts_with_end(text) {
            let document = text.starts_with(b"\\end{document}");
            return Some(match self.environment().filter(|_| !document) {
                Some(open) => Answer::Column(open.at),
                None if new => Answer::Column(self.last),
                None => Answer::Keep,
            });
        }
        let in_math = self.state.is_in_displayed_math();
        // Outside all, as in what `document` holds, a line stands where it is written.
        let Some(open) = self.open.last() else {
            return Some(if new {
                Answer::Column(self.last)
            } else {
                Answer::Keep
            });
        };
        let ends = match open.kind {
            Kind::Group => text.first() == Some(&b'}'),
            Kind::Bracket => text.first() == Some(&b']'),
            Kind::Math => text.starts_with(b"\\]"),
            _ => false,
        };
        if ends {
            return Some(Answer::Column(open.at));
        }
        let kept = in_math || matches!(open.kind, Kind::Group | Kind::Bracket | Kind::Math);
        Some(if new {
            Answer::Column(if kept && !self.just_opened {
                self.last
            } else {
                self.holds(open, None)
            })
        } else if kept || (open.first.is_none() && text.first() == Some(&b'%')) {
            Answer::Keep
        } else {
            let column = self.holds(open, Some(head.column()));
            let first = open.first.map_or(head.column(), |(written, _)| written);
            let item = open.kind == Kind::List && text.starts_with(b"\\item");
            let deeper = if item {
                0
            } else {
                head.column().saturating_sub(first)
            };
            Answer::Column(column.saturating_add(deeper))
        })
    }
}
