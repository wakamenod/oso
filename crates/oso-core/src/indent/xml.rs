//! XML's indentation rules (ADR 0362), over the pieces `crate::xml` reads.
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - In an element a line goes one level past the line its start tag starts on, and its end tag
//!   back to that line. What a property list's `<plist>` holds goes at its own column, as Apple
//!   writes it. Which end tag ends which element is told by how many are open.
//! - In a tag, a line lines up with the first attribute if that is on the tag's first line, and
//!   goes one level past that line otherwise. A `>` or `/>` goes back to it.
//! - A line of text keeps its indentation, as its blanks may be data, and so does every line of an
//!   element with `xml:space="preserve"`, a CDATA section, an instruction, a comment and a value. A
//!   new line in a text goes where a tag would, and in the others but a value where the one
//!   before is.
//! - In a document type's `[…]` a declaration goes one level in.
//! - Only the buffer's start is an anchor: a line that starts with a `<` may be in any element.

use super::pass::{Columns, Head, Lexer, MAX_DEPTH, measure};
use super::{Answer, Settings};
use crate::xml::{State, Token};

/// An element that is open.
#[derive(Clone, Copy, Debug)]
struct Element {
    /// The indentation of the line its start tag starts on.
    indent: usize,
    /// Whether its blanks are kept.
    preserves: bool,
    /// Whether what it holds goes no level in.
    flat: bool,
}

/// A tag not ended yet.
#[derive(Clone, Copy, Debug)]
struct Tag {
    element: Element,
    /// Whether the line at hand is its first.
    first_line: bool,
    /// The column of the first attribute, if that is on its first line.
    attribute: Option<usize>,
    /// Whether the value to come is `xml:space`'s.
    space: bool,
}

pub(super) struct Xml {
    settings: Settings,
    state: State,
    open: Vec<Element>,
    /// Elements open past [`MAX_DEPTH`].
    deeper: usize,
    tag: Option<Tag>,
    /// The indentation of the last line that is not blank.
    last_indent: usize,
}

// What XML does otherwise than HTML, each in one place (ADR 0362, step 4).

/// The column of the attributes on the lines after a tag's first one: `first`'s, if an attribute is
/// on that line, or `level`, one level in.
fn attribute_column(first: Option<usize>, level: usize) -> usize {
    first.unwrap_or(level)
}

/// Whether an existing line that starts with `first` stays as it is: one of text, whose blanks may be
/// data.
fn keeps_text(first: Option<u8>) -> bool {
    first.is_some_and(|byte| byte != b'<')
}

/// Whether `xml:space` with the value `value` keeps the blanks of what its element holds.
fn keeps_blanks(value: &str) -> bool {
    value == "preserve"
}

/// Whether what an element `name` holds goes no level in: a property list's, as Apple writes it.
fn is_flat(name: &str) -> bool {
    name == "plist"
}

impl Xml {
    /// Where a line in the element at hand goes, or `ends` it.
    fn in_element(&self, ends: bool) -> usize {
        match self.open.last() {
            Some(element) if ends || element.flat => element.indent,
            Some(element) => (element.indent).saturating_add(self.settings.indent_size()),
            None => 0,
        }
    }

    fn end_element(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
        } else {
            self.open.pop();
        }
    }
}

impl Lexer for Xml {
    const HAS_ANCHORS: bool = false;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            open: Vec::new(),
            deeper: 0,
            tag: None,
            last_indent: 0,
        }
    }

    fn is_anchor(_: &[u8]) -> bool {
        false
    }

    fn is_inside(&self) -> bool {
        self.state.is_inside()
    }

    fn is_in_comment(&self) -> bool {
        self.state.is_in_comment()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            return;
        }
        self.last_indent = indent;
        // What starts on a line goes by that line's indentation; past the end of a tag begun on
        // another, by that one's.
        let mut from = indent;
        if let Some(tag) = &mut self.tag {
            tag.first_line = false;
        }
        let mut columns = Columns::new(text, written.bytes, indent, self.settings.tab_width());
        let mut state = self.state;
        state.read(text, |range, token| match token {
            Token::Open | Token::Close => {
                self.tag = Some(Tag {
                    element: Element {
                        indent: from,
                        preserves: self.open.last().is_some_and(|element| element.preserves),
                        flat: false,
                    },
                    first_line: true,
                    attribute: None,
                    space: false,
                });
            }
            Token::ElementName => {
                if let Some(tag) = &mut self.tag {
                    tag.element.flat = is_flat(&text[range]);
                }
            }
            Token::AttributeName(_) => {
                if let Some(tag) = &mut self.tag {
                    if tag.first_line && tag.attribute.is_none() {
                        tag.attribute = Some(columns.at(range.start));
                    }
                    tag.space = &text[range] == "xml:space";
                }
            }
            Token::Value => {
                if let Some(tag) = &mut self.tag
                    && std::mem::take(&mut tag.space)
                {
                    let value = text[range].trim_matches(['"', '\'']);
                    tag.element.preserves = keeps_blanks(value);
                }
            }
            Token::Opened(_) => {
                if let Some(tag) = self.tag.take() {
                    from = tag.element.indent;
                    if self.open.len() < MAX_DEPTH && self.deeper == 0 {
                        self.open.push(tag.element);
                    } else {
                        self.deeper += 1;
                    }
                }
            }
            Token::Emptied => {
                if let Some(tag) = self.tag.take() {
                    from = tag.element.indent;
                }
            }
            Token::Closed(_) => {
                self.tag = None;
                self.end_element();
            }
            _ => {}
        });
        self.state = state;
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        let text = head.text();
        if self.is_inside() {
            // A new line goes where the one before is, but in a value gets no blanks.
            return Some(if new && !self.state.is_in_value() {
                Answer::Column(self.last_indent)
            } else {
                Answer::Keep
            });
        }
        if self.deeper > 0 {
            return None;
        }
        if self.state.is_in_tag()
            && let Some(tag) = &self.tag
            && !text.starts_with(b"<")
        {
            let indent = tag.element.indent;
            return Some(Answer::Column(
                if text.starts_with(b">") || text.starts_with(b"/>") {
                    indent
                } else {
                    let level = indent.saturating_add(self.settings.indent_size());
                    attribute_column(tag.attribute, level)
                },
            ));
        }
        if self.state.is_in_doctype() {
            let ends = matches!(head.first(), Some(b']' | b'>'));
            let size = self.settings.indent_size();
            return Some(Answer::Column(if ends { 0 } else { size }));
        }
        if self.open.last().is_some_and(|element| element.preserves) {
            return Some(Answer::Keep);
        }
        if !new && keeps_text(head.first()) {
            return Some(Answer::Keep);
        }
        Some(Answer::Column(self.in_element(text.starts_with(b"</"))))
    }

    /// A level after a line that leaves an element or a tag open, and one less before an end tag.
    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut state = State::default();
        let (mut opened, mut in_tag) = (0usize, false);
        if let Ok(line) = std::str::from_utf8(line) {
            state.read(line, |_, token| match token {
                Token::Open => in_tag = true,
                Token::Close => in_tag = false,
                Token::Opened(_) => {
                    in_tag = false;
                    opened += 1;
                }
                Token::Emptied => in_tag = false,
                Token::Closed(_) => opened = opened.saturating_sub(1),
                _ => {}
            });
        }
        let mut column = column;
        if opened > 0 || in_tag {
            column = column.saturating_add(size);
        }
        if head.starts_with(b"</") {
            column = column.saturating_sub(size);
        }
        column
    }
}
