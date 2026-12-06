//! Reading a plain list, as Org 9.8's element parser reads one down from its first item.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.

use super::super::{Element, Kind};
use super::lines::{is_block_end, is_drawer_end, strip_prefix_ignore_case};
use super::{Mode, Reader};
use crate::org::list::{indentation, is_blank, is_drawer, is_item, unindented};

impl Reader<'_> {
    /// A plain list from its first item at `at`, as Org's element parser reads it down: an
    /// item less indented than the first, or text indented no more, ends it.
    pub(super) fn plain_list(&self, begin: usize, at: usize, limit: usize) -> Element {
        // The items open, innermost last, and those closed: (start, indentation, end).
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut items: Vec<(usize, usize, usize)> = Vec::new();
        let mut top = usize::MAX;
        let mut line = at;
        let end = loop {
            if line >= limit {
                break self.before_blank(limit, limit);
            }
            if self.lines.ends_list(line) {
                break line;
            }
            let text = self.lines.text(line);
            let indent = indentation(text);
            if is_item(text) {
                // An item less indented than the first ends the list, as text does.
                if indent < top && line != at {
                    break self.before_blank(line, limit);
                }
                top = top.min(indent);
                while open.last().is_some_and(|&(_, open)| open >= indent) {
                    let (start, indent) = open.pop().unwrap_or_default();
                    items.push((start, indent, line));
                }
                open.push((line, indent));
                line = self.lines.next(line);
                continue;
            }
            if is_blank(text) {
                line = self.lines.next(line);
                continue;
            }
            if indent <= top {
                break self.before_blank(line, limit);
            }
            while open.last().is_some_and(|&(_, open)| open >= indent) {
                let (start, indent) = open.pop().unwrap_or_default();
                items.push((start, indent, line));
            }
            let rest = unindented(text).0;
            if let Some(name) = rest
                .strip_prefix("#+")
                .and_then(|rest| strip_prefix_ignore_case(rest, "BEGIN_"))
            {
                let name: String = name.chars().take_while(|c| !c.is_whitespace()).collect();
                if let Some(close) = self.find(self.lines.next(line), limit, |line| {
                    is_block_end(line, &name)
                }) {
                    line = close;
                }
            } else if is_drawer(text)
                && let Some(close) = self.find(line, limit, is_drawer_end)
            {
                line = close;
            }
            line = self.lines.next(line);
        };
        for (start, indent) in open.drain(..) {
            items.push((start, indent, end));
        }
        items.sort_unstable();
        let children = items
            .iter()
            .map(|&(start, _, end)| self.item_from(start, end))
            .collect::<Vec<_>>();
        let mut top: Vec<Element> = children_tree(children);
        for item in &mut top {
            self.fill(item);
        }
        Element {
            kind: Kind::PlainList,
            begin,
            post_affiliated: at,
            contents: Some(at..end),
            end: self.skip_blank(end, limit),
            children: top,
        }
    }

    /// The item at `at` that a list being read ends at `end`.
    pub(super) fn item_from(&self, at: usize, end: usize) -> Element {
        let line = self.lines.text(at);
        let first = self.skip_blank(at + item_text(line), end);
        let contents = (first < end).then(|| {
            let start = if self.lines.start_of(first) == at {
                first
            } else {
                self.lines.start_of(first)
            };
            start..self.before_blank(end, end)
        });
        Element {
            kind: Kind::Item,
            begin: at,
            post_affiliated: at,
            contents,
            end,
            children: Vec::new(),
        }
    }

    /// The contents of each item, read as elements, its sub-lists among them.
    pub(super) fn fill(&self, item: &mut Element) {
        if let Some(contents) = item.contents.clone() {
            item.children = self.elements(contents.start, contents.end, Mode::Normal);
        }
    }
}

/// Items in order, each read as its own list's: the sub-lists are read again from the
/// items' contents, so only the items of the outermost list are kept here.
fn children_tree(items: Vec<Element>) -> Vec<Element> {
    let mut top: Vec<Element> = Vec::new();
    for item in items {
        if top.last().is_some_and(|last| item.begin < last.end) {
            continue;
        }
        top.push(item);
    }
    top
}

/// Where the text of the item line `line` starts past its bullet, counter and checkbox.
fn item_text(line: &str) -> usize {
    let (rest, indent) = unindented(line);
    let bullet = rest.find([' ', '\t']).unwrap_or(rest.len());
    let mut at = bullet;
    let blanks = |at: usize| rest[at..].len() - rest[at..].trim_start_matches([' ', '\t']).len();
    at += blanks(at);
    if rest[at..].starts_with("[@")
        && let Some(close) = rest[at..].find(']')
    {
        at += close + 1;
        at += blanks(at);
    }
    for box_ in ["[ ]", "[X]", "[x]", "[-]"] {
        if rest[at..].starts_with(box_) {
            let after = at + box_.len();
            if after == rest.len() || rest[after..].starts_with([' ', '\t']) {
                at = after + blanks(after);
            }
            break;
        }
    }
    indent + at
}
