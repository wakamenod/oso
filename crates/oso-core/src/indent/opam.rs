//! The indentation rules of opam's files (ADR 0378, step 6): a line in brackets goes one size in from the line that
//! opened the innermost one.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it reads the text itself.
//!
//! - What is a bracket, a string or a comment, the reader that the colours come from tells.
//! - A line that starts with a closing bracket stands with the line that opened it. What a line opens after it closed
//!   a bracket of a line before counts from that one, as in `"-p" name] {`.
//! - What goes on with a field's value outside brackets stands one size in from the field: after `synopsis:` at a line's
//!   end, and after a sign that asks for more.
//! - A field at the line's start stays there, unless it is right in a section: a bracket was forgotten before it.
//! - A line in a string or a comment over lines keeps its indentation.
//! - A string may hold any line, so no line proves where a pass can start: the rules read from the file's
//!   start, and past [`super::LINE_LOOKBACK`] a line gets the fallback's answer.

use super::pass::{Head, Lexer, MAX_DEPTH};
use super::{Answer, Settings};
use crate::opam::{Part, State, starts_field, starts_item};

pub(super) struct Opam {
    settings: Settings,
    state: State,
    /// The column of the line that opened each bracket open, and how many more are.
    brackets: Vec<usize>,
    deeper: usize,
    /// The column of the line of the field whose value may go on.
    field: Option<usize>,
    /// Whether it is a section's.
    in_section: bool,
    /// Whether more of its value must come.
    wants_more: bool,
}

impl Lexer for Opam {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            brackets: Vec::new(),
            deeper: 0,
            field: None,
            in_section: false,
            wants_more: false,
        }
    }

    const HAS_ANCHORS: bool = false;

    fn is_anchor(_line: &[u8]) -> bool {
        false
    }

    fn is_inside(&self) -> bool {
        self.state.is_inside()
    }

    fn is_in_comment(&self) -> bool {
        self.state.is_in_comment()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let (brackets, deeper) = (&mut self.brackets, &mut self.deeper);
        let (field, wants_more) = (&mut self.field, &mut self.wants_more);
        let in_section = &mut self.in_section;
        // What the line opens past what it closes stands with the line that opened that.
        let mut base = indent;
        self.state.scan(text, |_, part| {
            if part == Part::Comment {
                return;
            }
            *wants_more = matches!(part, Part::Sign);
            match part {
                Part::Open if brackets.len() < MAX_DEPTH => brackets.push(base),
                Part::Open => *deeper += 1,
                Part::Close(_) if *deeper > 0 => *deeper -= 1,
                Part::Close(depth) => {
                    base = brackets.pop().unwrap_or(base);
                    if depth == 0 && *in_section {
                        *field = None;
                    }
                }
                Part::Field(is_top) => {
                    // A top field ends what was left open.
                    if is_top {
                        brackets.clear();
                        *deeper = 0;
                    }
                    *field = Some(indent);
                    *in_section = !is_top;
                }
                Part::Section => {
                    brackets.clear();
                    *deeper = 0;
                    *field = None;
                }
                Part::Comment | Part::Word | Part::Text | Part::Sign => {}
            }
        });
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.state.is_inside() {
            return Some(Answer::Keep);
        }
        // It is a top one for the reader, so a bracket was forgotten before it.
        if !new && head.is_flush() && !self.state.is_among_items() && starts_field(head.text()) {
            return Some(Answer::Column(0));
        }
        if self.deeper > 0 {
            return None;
        }
        let size = self.settings.indent_size();
        let innermost = self.brackets.last().copied();
        let closes = matches!(head.first(), Some(b')' | b']' | b'}'));
        if let (Some(column), true) = (innermost, closes) {
            return Some(Answer::Column(column));
        }
        if let (Some(field), true) = (self.field, self.state.is_among_items()) {
            let goes_on = head.first().is_some_and(|first| first != b'#')
                && !head.text().starts_with(b"(*")
                && !closes
                && !starts_item(head.text());
            if self.wants_more && !starts_item(head.text()) || goes_on {
                return Some(Answer::Column(field + size));
            }
        }
        Some(Answer::Column(innermost.map_or(0, |column| column + size)))
    }
}
