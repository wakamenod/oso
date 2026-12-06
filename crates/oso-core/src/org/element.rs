//! Org's elements around a line (ADR 0228, Org's `TAB` indentation): the section between two
//! headings that holds it, read into Org 9.8's element tree as `org-element-at-point` sees it,
//! for the indentation `org-indent-line` gives the line.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org's behaviour and checked against the elements `emacs -Q --batch` printed
//!   for generated documents (`indent/org/corpus.txt`, made by `indent/org/corpus.el`); no Org
//!   Lisp is copied.
//! - Each element has its start, where its affiliated keywords (`#+NAME:` and the like) end,
//!   its contents' range if it holds other elements or text, and its end past the blank lines
//!   after it. A container's contents end before its own trailing blank lines.
//! - The heading above is read as a headline that ends where the section does: what lies past
//!   the next heading is not read. Inline tasks, LaTeX environments, dynamic blocks and
//!   description lists' tags are not told apart: they read as the paragraphs and items around
//!   them.
//! - Costs the section's length: it is copied out of the rope once and read in one pass,
//!   with a search ahead for each block's or drawer's closing line.

use std::ops::Range;

use super::list::Lines;
use crate::rope::Rope;

mod read;

/// What an element is, by Org's names for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Headline,
    Section,
    Paragraph,
    PlainList,
    Item,
    Drawer,
    PropertyDrawer,
    NodeProperty,
    Planning,
    Clock,
    Keyword,
    BabelCall,
    Comment,
    FixedWidth,
    HorizontalRule,
    Table,
    TableRow,
    FootnoteDefinition,
    DiarySexp,
    CenterBlock,
    QuoteBlock,
    SpecialBlock,
    CommentBlock,
    ExampleBlock,
    ExportBlock,
    SrcBlock,
    VerseBlock,
}

impl Kind {
    /// Org's name for it, as `org-element-type` gives it: the corpus's.
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Headline => "headline",
            Self::Section => "section",
            Self::Paragraph => "paragraph",
            Self::PlainList => "plain-list",
            Self::Item => "item",
            Self::Drawer => "drawer",
            Self::PropertyDrawer => "property-drawer",
            Self::NodeProperty => "node-property",
            Self::Planning => "planning",
            Self::Clock => "clock",
            Self::Keyword => "keyword",
            Self::BabelCall => "babel-call",
            Self::Comment => "comment",
            Self::FixedWidth => "fixed-width",
            Self::HorizontalRule => "horizontal-rule",
            Self::Table => "table",
            Self::TableRow => "table-row",
            Self::FootnoteDefinition => "footnote-definition",
            Self::DiarySexp => "diary-sexp",
            Self::CenterBlock => "center-block",
            Self::QuoteBlock => "quote-block",
            Self::SpecialBlock => "special-block",
            Self::CommentBlock => "comment-block",
            Self::ExampleBlock => "example-block",
            Self::ExportBlock => "export-block",
            Self::SrcBlock => "src-block",
            Self::VerseBlock => "verse-block",
        }
    }

    /// Whether it holds other elements, as Org's `org-element-greater-elements`.
    pub(crate) fn is_greater(self) -> bool {
        matches!(
            self,
            Self::Headline
                | Self::Section
                | Self::PlainList
                | Self::Item
                | Self::Drawer
                | Self::PropertyDrawer
                | Self::Table
                | Self::FootnoteDefinition
                | Self::CenterBlock
                | Self::QuoteBlock
                | Self::SpecialBlock
        )
    }
}

/// An element: offsets are bytes in the rope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Element {
    pub(crate) kind: Kind,
    /// Its start, at its first affiliated keyword if it has any.
    pub(crate) begin: usize,
    /// Where its affiliated keywords end: its own first line.
    pub(crate) post_affiliated: usize,
    /// What it holds, if anything: other elements for a greater element, else its text.
    pub(crate) contents: Option<Range<usize>>,
    /// Its end, past the blank lines after it.
    pub(crate) end: usize,
    pub(crate) children: Vec<Element>,
}

/// The elements of the section around an offset, with the heading above it.
pub(crate) struct Section {
    lines: Lines,
    /// A headline holding the section, or the section of the text before the first heading.
    top: Vec<Element>,
}

impl Section {
    /// The elements of `range` of `rope`, a heading's line or the text's start up to the next
    /// heading or the text's end.
    pub(crate) fn read(rope: &Rope, range: Range<usize>) -> Self {
        let lines = Lines::new(rope, range);
        let top = read::top(&lines);
        Self { lines, top }
    }

    /// The bytes it covers.
    pub(crate) fn range(&self) -> Range<usize> {
        self.lines.base()..self.lines.end()
    }

    /// The elements Org reads at `pos`, from the outermost in, as `org-element-at-point` finds
    /// the last: the innermost element there, but the outermost one whose own first line
    /// starts at `pos`, past its affiliated keywords, and never a section. Empty past the section, or where only blank lines are.
    pub(crate) fn at(&self, pos: usize) -> Vec<&Element> {
        // At the text's end, Org reads the element before the blanks that end it.
        let pos = if pos == self.lines.end() && pos > self.lines.base() {
            self.last_text().unwrap_or(pos)
        } else {
            pos
        };
        let mut path = Vec::new();
        let mut elements = &self.top;
        loop {
            let index = elements.partition_point(|element| element.begin <= pos);
            let Some(element) = index.checked_sub(1).map(|index| &elements[index]) else {
                break;
            };
            if pos >= element.end && !(pos == element.end && pos == self.lines.end()) {
                break;
            }
            path.push(element);
            let inside = element
                .contents
                .as_ref()
                .is_some_and(|contents| contents.start <= pos && pos < contents.end);
            let descend = element.kind == Kind::Section
                || (element.post_affiliated != pos && inside && element.kind.is_greater());
            if !descend {
                break;
            }
            elements = &element.children;
        }
        // A section is never Org's answer.
        if path
            .last()
            .is_some_and(|element| element.kind == Kind::Section)
        {
            path.pop();
        }
        path
    }

    /// The offset of the last character of the text that is not a blank or a line break, if
    /// the section ends the text.
    fn last_text(&self) -> Option<usize> {
        let mut line = self.lines.start_of(self.lines.end());
        loop {
            let text = self.lines.text(line);
            let kept = text.trim_end_matches([' ', '\t', '\r']).len();
            if kept > 0 {
                return Some(line + kept - 1);
            }
            if line <= self.lines.base() {
                return None;
            }
            line = self.lines.previous(line);
        }
    }

    /// The text of the line that starts at `start`, without its line break.
    pub(crate) fn line(&self, start: usize) -> &str {
        self.lines.text(start)
    }

    /// The start of the line that holds `offset`.
    pub(crate) fn line_start(&self, offset: usize) -> usize {
        self.lines.start_of(offset)
    }

    /// The start of the line after the one at `start`, or the section's end.
    pub(crate) fn next_line(&self, start: usize) -> usize {
        self.lines.next(start)
    }

    /// The start of the line before the one at `start`, or the first line's.
    pub(crate) fn previous_line(&self, start: usize) -> usize {
        self.lines.previous(start)
    }

    /// The parent of `element` in the tree, if it is not at the top: the element of its kind
    /// and bounds, as a copy of it may be asked about.
    pub(crate) fn parent(&self, element: &Element) -> Option<&Element> {
        let mut path: Vec<&Element> = Vec::new();
        let mut elements = &self.top;
        loop {
            let found = elements.iter().find(|candidate| {
                candidate.begin <= element.begin && element.end <= candidate.end
            })?;
            if found.kind == element.kind
                && found.begin == element.begin
                && found.end == element.end
            {
                return path.last().copied();
            }
            path.push(found);
            elements = &found.children;
        }
    }
}

/// From the heading line at or above `at`, or the text's start, to the next heading line's
/// start, or the text's end.
pub(crate) fn bounds(rope: &Rope, at: usize) -> Range<usize> {
    let at = at.min(rope.len());
    let row = rope.offset_to_point(at).row;
    let mut up = row;
    while up > 0 && !is_heading(rope, rope.line_start(up)) {
        up -= 1;
    }
    let rows = rope.line_count();
    let mut down = row + 1;
    while down < rows && !is_heading(rope, rope.line_start(down)) {
        down += 1;
    }
    let end = if down < rows {
        rope.line_start(down)
    } else {
        rope.len()
    };
    rope.line_start(up)..end
}

/// Whether the line at `start` is a heading's: stars, then a space.
fn is_heading(rope: &Rope, start: usize) -> bool {
    let mut at = start;
    while rope.byte_at(at) == Some(b'*') {
        at += 1;
    }
    at > start && rope.byte_at(at) == Some(b' ')
}

/// Whether `line` is a heading's: stars, then a space.
pub(crate) fn is_heading_line(line: &str) -> bool {
    let rest = line.trim_start_matches('*');
    rest.len() < line.len() && rest.starts_with(' ')
}

#[cfg(test)]
mod tests;
