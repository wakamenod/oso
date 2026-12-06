//! Org's indentation rule (ADR 0228, Org's `TAB` indentation): the column Org 9.8's
//! `org-indent-line` gives a line, with `org-adapt-indentation` nil as `org-indent-mode` sets
//! it, from the elements around it.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs; it reads the section around
//! a line from the rope.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did on generated
//!   documents (`org/corpus.txt`, made by `org/corpus.el`); no Org Lisp is copied.
//! - Headings, an item's first line and a src block's code lines keep their indentation here:
//!   Org never indents the first two, and indents the code by the block's language, which
//!   `org_src` does (ADR 0242).
//! - Elsewhere a line goes where its element's context puts it: the first line of an element
//!   as the element before it in its container, or at the column its container's contents
//!   start (an item's text, a drawer's or block's first line, column 0 in a section); a line
//!   inside an element as the line with text above it, at its container's contents' column
//!   right below the container's first line, and under its first line from a drawer's or a
//!   block's closing line on.
//! - A new line from `RET` is answered as the line it would be, in a copy of its section
//!   with the break in it and the spaces before the break gone.
//! - Costs the section's length for each section asked about, and a copy of it for each new
//!   line.

use super::{Answer, Budget, LINE_COST, Line};
use crate::org::element::{Element, Kind, Section, bounds, is_heading_line};
use crate::rope::Rope;

/// The columns a tab indents to the next multiple of: Org's `tab-width` is always 8.
const TAB_WIDTH: usize = 8;

/// The answers for `lines`, each read in the section around it.
pub(super) fn answers(rope: &Rope, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    let mut section: Option<Section> = None;
    lines
        .iter()
        .map(|&line| match line {
            Line::Row(row) => {
                let start = rope.line_start(row);
                let reuse = section
                    .as_ref()
                    .is_some_and(|section| section.range().contains(&start));
                if !reuse {
                    let range = bounds(rope, start);
                    if !budget.spend(range.len() + LINE_COST) {
                        return Answer::Keep;
                    }
                    section = Some(Section::read(rope, range));
                }
                section
                    .as_ref()
                    .and_then(|section| column(section, start))
                    .map_or(Answer::Keep, Answer::Column)
            }
            Line::New(at) => new_line(rope, at, budget).map_or(Answer::Keep, Answer::Column),
            Line::Empty(_) => Answer::Keep,
        })
        .collect()
}

/// The column of the line a break at `at` would start, `None` to keep what it has.
fn new_line(rope: &Rope, at: usize, budget: &mut Budget) -> Option<usize> {
    let range = bounds(rope, at);
    if !budget.spend(range.len() * 2 + LINE_COST) {
        return None;
    }
    let before: String = rope.chunks_in_range(range.start..at).collect();
    let after: String = rope.chunks_in_range(at..range.end).collect();
    let before = before.trim_end_matches([' ', '\t']);
    let text = format!("{before}\n{}", after.trim_start_matches([' ', '\t']));
    let copy = Rope::from(text.as_str());
    let section = Section::read(&copy, 0..copy.len());
    column(&section, before.len() + 1)
}

/// The column `org-indent-line` gives the line at `start` in `section`, `None` where it keeps
/// its indentation.
pub(crate) fn column(section: &Section, start: usize) -> Option<usize> {
    if is_heading_line(section.line(start)) {
        return None;
    }
    let path = section.at(start);
    let Some(&element) = path.last() else {
        return Some(0);
    };
    if matches!(element.kind, Kind::PlainList | Kind::Item) && element.post_affiliated == start {
        return None;
    }
    if element.kind == Kind::SrcBlock
        && start > element.post_affiliated
        && start < closing_line(section, element)
    {
        return None;
    }
    Some(Rule { section }.expected(Some(element), false, start))
}

/// The start of a block's closing line: its last line with text.
pub(super) fn closing_line(section: &Section, element: &Element) -> usize {
    let mut line = section.line_start(element.end.saturating_sub(1).max(element.begin));
    while line > element.post_affiliated && is_blank(section.line(line)) {
        line = section.previous_line(line);
    }
    line
}

struct Rule<'a> {
    section: &'a Section,
}

impl Rule<'_> {
    /// The indentation of the line that holds `offset`.
    fn indentation_at(&self, offset: usize) -> usize {
        indentation(self.section.line(self.section.line_start(offset)))
    }

    fn parent(&self, element: &Element) -> Option<&Element> {
        self.section.parent(element)
    }

    /// The column Org expects the line at `line` to take in `element`, or, with `contents`,
    /// the column `element`'s contents start at: `org--get-expected-indentation`.
    fn expected(&self, element: Option<&Element>, contents: bool, line: usize) -> usize {
        let Some(element) = element else {
            return 0;
        };
        if contents {
            return match element.kind {
                Kind::DiarySexp | Kind::FootnoteDefinition | Kind::Headline => 0,
                Kind::Section => self.expected(self.parent(element), true, line),
                Kind::Item | Kind::PlainList => self.body_column(element.post_affiliated),
                _ => self.indentation_at(element.begin),
            };
        }
        match element.kind {
            Kind::Headline | Kind::DiarySexp | Kind::FootnoteDefinition => 0,
            _ if line < element.begin => self.expected(self.parent(element), true, line),
            _ if line == element.begin => self.like_previous(element.begin),
            _ => self.inside(element, line),
        }
    }

    /// An element's first line, at `start`: as the element before it in its container, or at
    /// its container's contents' column if it is the first.
    fn like_previous(&self, start: usize) -> usize {
        let mut start = start;
        loop {
            if start == 0 {
                return 0;
            }
            let path = self.section.at(start - 1);
            // The outermost element there that ends by `start`, or the innermost.
            let mut index = path.len();
            let mut previous = None;
            while index > 0 && path[index - 1].end <= start {
                index -= 1;
                previous = Some(path[index]);
            }
            let previous = match previous {
                Some(previous) => previous,
                None => match path.last() {
                    Some(&innermost) => return self.expected(Some(innermost), true, start),
                    None => return 0,
                },
            };
            if previous.kind == Kind::FootnoteDefinition {
                start = previous.begin;
                continue;
            }
            if self.section.line_start(previous.begin) == previous.begin {
                return self.indentation_at(previous.begin);
            }
            return self.expected(self.parent(previous), true, start);
        }
    }

    /// A line past `element`'s first, at `line`.
    fn inside(&self, element: &Element, line: usize) -> usize {
        // The last line with text above.
        let mut above = self.section.previous_line(line);
        while above > self.section.range().start && is_blank(self.section.line(above)) {
            above = self.section.previous_line(above);
        }
        let above_end = above + self.section.line(above).trim_end_matches([' ', '\t']).len();
        let lines_between = {
            let mut count = 0;
            let mut at = above;
            while at < line {
                count += 1;
                at = self.section.next_line(at);
            }
            count
        };
        if matches!(element.kind, Kind::FootnoteDefinition | Kind::PlainList) && lines_between > 2 {
            return self.indentation_at(element.begin);
        }
        let parent = self.parent(element);
        if above < element.begin
            && parent
                .is_some_and(|parent| matches!(parent.kind, Kind::FootnoteDefinition | Kind::Item))
        {
            return self.expected(parent, true, line);
        }
        if above == element.post_affiliated {
            return self.expected(Some(element), true, line);
        }
        // Past a greater element's contents, or at or past a block's closing line.
        let after_contents = if element.kind.is_greater() {
            element
                .contents
                .as_ref()
                .is_some_and(|contents| contents.end <= line)
        } else {
            is_lesser_block(element.kind) && line >= closing_line(self.section, element)
        };
        if after_contents {
            if matches!(
                element.kind,
                Kind::FootnoteDefinition | Kind::Item | Kind::PlainList
            ) {
                let path = self.section.at(above_end);
                let last = path.last().copied();
                let is_item = last.is_some_and(|last| last.kind == Kind::Item);
                return self.expected(last, is_item, line);
            }
            return self.indentation_at(element.begin);
        }
        indentation(self.section.line(above))
    }

    /// The column an item's text starts at, from its line at `at`: one past its bullet, as
    /// `org-list-item-body-column` gives it.
    fn body_column(&self, at: usize) -> usize {
        let line = self.section.line(self.section.line_start(at));
        let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
        let bullet = line[indent_bytes..]
            .find([' ', '\t'])
            .map_or(line.len(), |end| indent_bytes + end);
        columns(&line[..bullet]) + 1
    }
}

/// Whether `kind` is a block whose lines are its text.
fn is_lesser_block(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::CommentBlock
            | Kind::ExampleBlock
            | Kind::ExportBlock
            | Kind::SrcBlock
            | Kind::VerseBlock
    )
}

fn is_blank(line: &str) -> bool {
    line.bytes().all(|byte| byte == b' ' || byte == b'\t')
}

/// The column the text of `line` starts at.
fn indentation(line: &str) -> usize {
    let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
    columns(&line[..blank])
}

/// The column `text` reaches from column 0, a tab going to the next multiple of 8.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |column, c| {
        if c == '\t' {
            (column / TAB_WIDTH + 1) * TAB_WIDTH
        } else {
            column + 1
        }
    })
}

mod region;

pub(crate) use region::region;

#[cfg(test)]
mod tests;
