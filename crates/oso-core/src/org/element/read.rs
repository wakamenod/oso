//! Reading a section's lines into Org's elements, as Org 9.8's element parser reads them: the
//! kinds a line starts, and how far each element reaches.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - An element starts where the one before it ended, past blank lines at its container's
//!   start, and ends past the blank lines after it, up to its container's contents' end.
//! - A block, a drawer and a property drawer need their closing line before the container
//!   ends, else their first line starts a paragraph; a paragraph ends at a blank line or at
//!   the first line that starts another element, those that need a closing line only with
//!   one.
//! - A plain list reads down from its first item as Org's element parser does: an item ends at
//!   the next item indented no more, the list at text indented no more than its least
//!   indented item, at two blank lines, or at the container's end.

use super::{Element, Kind, is_heading_line};
use crate::org::list::{Lines, is_blank, is_drawer, is_item, unindented};

/// The elements of a section's lines: a headline holding its section, or the section before
/// the first heading.
pub(super) fn top(lines: &Lines) -> Vec<Element> {
    let reader = Reader { lines };
    let start = lines.base();
    let end = lines.end();
    if start < end && is_heading_line(lines.text(start)) {
        let first = lines.next(start);
        let contents = reader.skip_blank(first, end);
        let section = (contents < end).then(|| Element {
            kind: Kind::Section,
            begin: contents,
            post_affiliated: contents,
            contents: Some(contents..end),
            end,
            children: reader.elements(contents, end, Mode::First { heading: start }),
        });
        return vec![Element {
            kind: Kind::Headline,
            begin: start,
            post_affiliated: start,
            contents: section.as_ref().map(|section| section.begin..end),
            end,
            children: section.into_iter().collect(),
        }];
    }
    let contents = reader.skip_blank(start, end);
    if contents >= end {
        return Vec::new();
    }
    vec![Element {
        kind: Kind::Section,
        begin: start,
        post_affiliated: start,
        contents: Some(start..end),
        end,
        children: reader.elements(contents, end, Mode::Normal),
    }]
}

/// What the next element may be, as Org's parser modes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    /// The first in the section below the heading line at `heading`: a planning line or a
    /// property drawer may come.
    First {
        heading: usize,
    },
    /// Rows of a table.
    Rows,
    /// Node properties of a property drawer.
    Properties,
}

struct Reader<'a> {
    lines: &'a Lines,
}

impl Reader<'_> {
    /// The elements from `from` to `to`, the first in `mode`.
    fn elements(&self, from: usize, to: usize, mode: Mode) -> Vec<Element> {
        let mut elements = Vec::new();
        let mut pos = self.skip_blank(from, to);
        let mut mode = mode;
        while pos < to {
            let element = self.element(pos, to, mode);
            mode = match (mode, element.kind) {
                (Mode::First { heading }, Kind::Planning) => Mode::First { heading },
                (Mode::First { .. }, _) => Mode::Normal,
                (mode, _) => mode,
            };
            pos = element.end.max(pos + 1);
            elements.push(element);
        }
        elements
    }

    /// From `pos`, past whole blank lines, no further than `limit`.
    fn skip_blank(&self, pos: usize, limit: usize) -> usize {
        let mut at = pos;
        while at < limit && self.lines.start_of(at) == at && is_blank(self.lines.text(at)) {
            at = self.lines.next(at);
        }
        // Inside a line, past its spaces, and past the line if nothing else is on it.
        if at < limit && self.lines.start_of(at) != at {
            let rest = &self.lines.text(self.lines.start_of(at))[at - self.lines.start_of(at)..];
            if is_blank(rest) {
                return self.skip_blank(self.lines.next(at), limit);
            }
            return at + (rest.len() - rest.trim_start_matches([' ', '\t']).len());
        }
        at.min(limit)
    }

    /// The start of the line after the last one with text at or before `at`, no further than
    /// `limit`: where contents end before their trailing blank lines.
    fn before_blank(&self, at: usize, limit: usize) -> usize {
        self.lines.end_before_blank(at, limit)
    }

    /// The element at `pos`, no further than `limit`, in `mode`.
    fn element(&self, pos: usize, limit: usize, mode: Mode) -> Element {
        let start = self.lines.start_of(pos);
        if start != pos {
            return self.paragraph(pos, pos, limit);
        }
        let line = self.lines.text(pos);
        match mode {
            Mode::Rows => return self.line_element(Kind::TableRow, pos, pos, limit, false),
            Mode::Properties => {
                return self.line_element(Kind::NodeProperty, pos, pos, limit, false);
            }
            Mode::First { heading } => {
                let previous = self.lines.previous(pos);
                let after_heading = previous == heading && pos != heading;
                if after_heading && is_planning(line) {
                    return self.line_element(Kind::Planning, pos, pos, limit, true);
                }
                let after_planning = previous != heading
                    && is_planning(self.lines.text(previous))
                    && self.lines.previous(previous) == heading;
                if (after_heading || after_planning)
                    && let Some(drawer) = self.property_drawer(pos, limit)
                {
                    return drawer;
                }
            }
            Mode::Normal => {}
        }
        if starts_with_ignore_case(unindented(line).0, "CLOCK:") {
            return self.line_element(Kind::Clock, pos, pos, limit, true);
        }
        // Affiliated keywords, then what they belong to, unless nothing does.
        let mut at = pos;
        while at < limit && is_affiliated(self.lines.text(at)) {
            at = self.lines.next(at);
        }
        if at > pos && (at >= limit || is_blank(self.lines.text(at))) {
            return self.line_element(Kind::Keyword, pos, pos, limit, true);
        }
        self.after_affiliated(pos, at, limit)
    }

    /// The element whose first line is at `at`, with its affiliated keywords from `begin`.
    fn after_affiliated(&self, begin: usize, at: usize, limit: usize) -> Element {
        let line = self.lines.text(at);
        let (rest, indent) = unindented(line);
        if is_drawer(line) {
            if let Some(end) = self.find(at, limit, is_drawer_end) {
                return self.container(Kind::Drawer, begin, at, end, limit);
            }
            return self.paragraph(begin, at, limit);
        }
        if is_fixed_width(rest) {
            return self.run(Kind::FixedWidth, begin, at, limit, |line| {
                is_fixed_width(unindented(line).0)
            });
        }
        if let Some(keyword) = rest.strip_prefix("#+") {
            if let Some(name) = strip_prefix_ignore_case(keyword, "BEGIN_") {
                let name: String = name.chars().take_while(|c| !c.is_whitespace()).collect();
                if !name.is_empty() {
                    let Some(end) =
                        self.find(self.lines.next(at), limit, |line| is_block_end(line, &name))
                    else {
                        return self.paragraph(begin, at, limit);
                    };
                    return self.block(&name, begin, at, end, limit);
                }
            }
            if starts_with_ignore_case(keyword, "CALL:") {
                return self.line_element(Kind::BabelCall, begin, at, limit, true);
            }
            if is_keyword(keyword) {
                return self.line_element(Kind::Keyword, begin, at, limit, true);
            }
            return self.paragraph(begin, at, limit);
        }
        if is_comment(rest) {
            return self.run(Kind::Comment, begin, at, limit, |line| {
                is_comment(unindented(line).0)
            });
        }
        if indent == 0 && is_footnote(line) {
            return self.footnote(begin, at, limit);
        }
        if is_rule(rest) {
            return self.line_element(Kind::HorizontalRule, begin, at, limit, true);
        }
        if indent == 0 && line.starts_with("%%(") {
            return self.line_element(Kind::DiarySexp, begin, at, limit, true);
        }
        if rest.starts_with('|') {
            return self.table(begin, at, limit);
        }
        if is_item(line) {
            return self.plain_list(begin, at, limit);
        }
        self.paragraph(begin, at, limit)
    }

    /// A one-line element at `at`, with affiliated keywords from `begin`, and the blank lines
    /// after it if `blank`.
    fn line_element(
        &self,
        kind: Kind,
        begin: usize,
        at: usize,
        limit: usize,
        blank: bool,
    ) -> Element {
        let next = self.lines.next(at).min(limit);
        let end = if blank {
            self.skip_blank(next, limit)
        } else {
            next
        };
        let contents = (kind == Kind::TableRow)
            .then(|| self.row_contents(at))
            .flatten();
        Element {
            kind,
            begin,
            post_affiliated: at,
            contents,
            end,
            children: Vec::new(),
        }
    }

    /// A table row's cells: from past its first `|` to its last character that is not a
    /// space or a tab; none for a rule.
    fn row_contents(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let line = self.lines.text(at);
        let (rest, indent) = unindented(line);
        if rest.starts_with("|-") {
            return None;
        }
        let start = at + indent + 1;
        let end = at + line.trim_end_matches([' ', '\t']).len();
        Some(start..end.max(start))
    }

    /// Lines from `at` while `matches` says so, then the blank lines after.
    fn run(
        &self,
        kind: Kind,
        begin: usize,
        at: usize,
        limit: usize,
        matches: impl Fn(&str) -> bool,
    ) -> Element {
        let mut next = self.lines.next(at);
        while next < limit && matches(self.lines.text(next)) {
            next = self.lines.next(next);
        }
        Element {
            kind,
            begin,
            post_affiliated: at,
            contents: None,
            end: self.skip_blank(next.min(limit), limit),
            children: Vec::new(),
        }
    }

    /// The first line from `at` on, ending no further than `limit`, that `matches`.
    fn find(&self, at: usize, limit: usize, matches: impl Fn(&str) -> bool) -> Option<usize> {
        let mut line = at;
        while line < limit {
            if self.lines.line_end(line) > limit {
                return None;
            }
            if matches(self.lines.text(line)) {
                return Some(line);
            }
            line = self.lines.next(line);
        }
        None
    }

    /// A drawer or a greater block from its first line at `at` to its closing line at
    /// `close`, its contents read as elements.
    fn container(
        &self,
        kind: Kind,
        begin: usize,
        at: usize,
        close: usize,
        limit: usize,
    ) -> Element {
        let first = self.skip_blank(self.lines.next(at), close);
        let contents = (first < close).then_some(first..close);
        let children = contents
            .as_ref()
            .map(|contents| self.elements(contents.start, contents.end, Mode::Normal))
            .unwrap_or_default();
        Element {
            kind,
            begin,
            post_affiliated: at,
            contents,
            end: self.skip_blank(self.lines.next(close).min(limit), limit),
            children,
        }
    }

    /// A block named `name` from `at` to its closing line at `close`.
    fn block(&self, name: &str, begin: usize, at: usize, close: usize, limit: usize) -> Element {
        let kind = match name.to_ascii_lowercase().as_str() {
            "center" => Kind::CenterBlock,
            "quote" => Kind::QuoteBlock,
            "comment" => Kind::CommentBlock,
            "example" => Kind::ExampleBlock,
            "export" => Kind::ExportBlock,
            "src" => Kind::SrcBlock,
            "verse" => Kind::VerseBlock,
            _ => Kind::SpecialBlock,
        };
        if kind.is_greater() {
            return self.container(kind, begin, at, close, limit);
        }
        // A verse block's lines are its contents; the other lesser blocks have none.
        let first = self.lines.next(at);
        let contents = (kind == Kind::VerseBlock && first < close).then_some(first..close);
        Element {
            kind,
            begin,
            post_affiliated: at,
            contents,
            end: self.skip_blank(self.lines.next(close).min(limit), limit),
            children: Vec::new(),
        }
    }

    /// The property drawer at `at` right below a heading or its planning line, if its lines
    /// are node properties up to an `:END:` before `limit`.
    fn property_drawer(&self, at: usize, limit: usize) -> Option<Element> {
        let (rest, _) = unindented(self.lines.text(at));
        if !(starts_with_ignore_case(rest, ":PROPERTIES:")
            && is_blank(&rest[":PROPERTIES:".len()..]))
        {
            return None;
        }
        let mut line = self.lines.next(at);
        loop {
            if line >= limit {
                return None;
            }
            let text = self.lines.text(line);
            if is_drawer_end(text) {
                break;
            }
            if !is_node_property(text) {
                return None;
            }
            line = self.lines.next(line);
        }
        let first = self.lines.next(at);
        let contents = (first < line).then_some(first..line);
        let children = contents
            .as_ref()
            .map(|contents| self.elements(contents.start, contents.end, Mode::Properties))
            .unwrap_or_default();
        Some(Element {
            kind: Kind::PropertyDrawer,
            begin: at,
            post_affiliated: at,
            contents,
            end: self.skip_blank(self.lines.next(line).min(limit), limit),
            children,
        })
    }

    /// A table's rows from `at`, its `#+TBLFM:` lines, then the blank lines after.
    fn table(&self, begin: usize, at: usize, limit: usize) -> Element {
        let mut next = self.lines.next(at);
        while next < limit && unindented(self.lines.text(next)).0.starts_with('|') {
            next = self.lines.next(next);
        }
        let rows_end = next.min(limit);
        while next < limit
            && starts_with_ignore_case(unindented(self.lines.text(next)).0, "#+TBLFM:")
        {
            next = self.lines.next(next);
        }
        Element {
            kind: Kind::Table,
            begin,
            post_affiliated: at,
            contents: Some(at..rows_end),
            end: self.skip_blank(next.min(limit), limit),
            children: self.elements(at, rows_end, Mode::Rows),
        }
    }

    /// A paragraph from `at`, which may be inside a line, to the first line after it that
    /// starts another element, then the blank lines after.
    fn paragraph(&self, begin: usize, at: usize, limit: usize) -> Element {
        let mut next = self.lines.next(at);
        while next < limit && !self.separates(next, limit) {
            next = self.lines.next(next);
        }
        let end_of_text = self
            .before_blank(next.min(limit), limit)
            .max(self.lines.next(at).min(limit));
        Element {
            kind: Kind::Paragraph,
            begin,
            post_affiliated: at,
            contents: Some(at..end_of_text),
            end: self.skip_blank(end_of_text, limit),
            children: Vec::new(),
        }
    }

    /// Whether the line at `at` ends a paragraph above it, as `org-element-paragraph-separate`
    /// matches it and Org checks again what needs a closing line.
    fn separates(&self, at: usize, limit: usize) -> bool {
        let line = self.lines.text(at);
        let (rest, indent) = unindented(line);
        if is_blank(line) || is_heading_line(line) || is_item(line) || is_rule(rest) {
            return true;
        }
        if indent == 0 && (is_footnote(line) || line.starts_with("%%(")) {
            return true;
        }
        if rest.starts_with('|') || is_comment(rest) || is_fixed_width(rest) {
            return true;
        }
        if starts_with_ignore_case(rest, "CLOCK:") {
            return true;
        }
        if is_drawer(line) {
            return self.find(at, limit, is_drawer_end).is_some();
        }
        if let Some(keyword) = rest.strip_prefix("#+") {
            if let Some(name) = strip_prefix_ignore_case(keyword, "BEGIN_") {
                let name: String = name.chars().take_while(|c| !c.is_whitespace()).collect();
                if !name.is_empty() {
                    return self
                        .find(at, limit, |line| is_block_end(line, &name))
                        .is_some();
                }
            }
            if let Some(dual) = dual_keyword(keyword) {
                return DUAL.iter().any(|name| name.eq_ignore_ascii_case(dual));
            }
            return is_keyword(keyword);
        }
        false
    }

    /// A footnote definition from `at` to the next one, a heading or two blank lines.
    fn footnote(&self, begin: usize, at: usize, limit: usize) -> Element {
        let mut next = self.lines.next(at);
        let mut end = limit;
        while next < limit {
            let line = self.lines.text(next);
            if is_footnote(line) || is_heading_line(line) {
                end = next;
                break;
            }
            if self.lines.ends_list(next) {
                end = self.skip_blank(next, limit);
                break;
            }
            next = self.lines.next(next);
        }
        let line = self.lines.text(at);
        let label_end = at + line.find(']').map_or(line.len(), |close| close + 1);
        let first = self.skip_blank(label_end, end);
        let contents_end = self.before_blank(end, end);
        let contents = (first < end).then(|| {
            let start = if self.lines.start_of(first) == at {
                first
            } else {
                self.lines.start_of(first)
            };
            start..contents_end
        });
        let children = contents
            .as_ref()
            .map(|contents| self.elements(contents.start, contents.end, Mode::Normal))
            .unwrap_or_default();
        Element {
            kind: Kind::FootnoteDefinition,
            begin,
            post_affiliated: at,
            contents,
            end,
            children,
        }
    }
}

mod lines;
mod list;

use lines::{
    DUAL, dual_keyword, is_affiliated, is_block_end, is_comment, is_drawer_end, is_fixed_width,
    is_footnote, is_keyword, is_node_property, is_planning, is_rule, starts_with_ignore_case,
    strip_prefix_ignore_case,
};
