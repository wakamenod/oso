//! The kinds of a rope's lines in order: each line's shape, read in the light of the blocks and
//! drawers open around it, for [`super::lines`].
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::ops::Range;

use super::Element;
use super::line::{Shape, is_property, is_raw, shape};
use super::reader::{Line, Reader};
use super::scan::{Close, Scan};
use crate::rope::Rope;

/// A block or drawer open around the lines read, and what closes it.
#[derive(Clone, Copy)]
struct Open {
    /// The start of the line that closes it.
    end: usize,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A block whose lines are Org, such as `quote`.
    Greater,
    /// A drawer other than the properties drawer.
    Drawer,
    /// `:PROPERTIES:`, whose lines are properties.
    Properties,
}

/// The kinds of the lines from a line's start, through the line that holds `end`.
pub(super) struct Parse<'a> {
    reader: Reader<'a>,
    scan: Scan<'a>,
    text: String,
    /// Lines starting at or past it are not read, but for the first.
    end: usize,
    first: bool,
    /// The start of the line that ends the raw block the lines read are in.
    raw: Option<usize>,
    open: Vec<Open>,
    /// Whether a drawer is open, as one holds no other.
    in_drawer: bool,
    /// The line just read, in the reader's terms.
    pub line: Line,
}

impl<'a> Parse<'a> {
    /// Parses from `start`, a line's start outside every block and drawer, through the line
    /// that holds `end`, or that line alone when `end` is not past it.
    pub fn new(rope: &'a Rope, start: usize, end: usize) -> Self {
        Self {
            reader: Reader::new(rope, start),
            scan: Scan::new(rope, start),
            text: String::new(),
            end,
            first: true,
            raw: None,
            open: Vec::new(),
            in_drawer: false,
            line: Line {
                start,
                end: start,
                next: start,
            },
        }
    }

    /// The work done, in bytes read and index entries passed, for the tests.
    pub fn work(&self) -> usize {
        self.reader.read + self.scan.work()
    }

    /// The text of the line just read, without its line break.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The limit of a search for what closes an element opened here: the end of the element
    /// around it.
    fn limit(&self) -> usize {
        self.open.last().map_or(usize::MAX, |open| open.end)
    }

    fn kind(&mut self) -> Element {
        let line = self.line;
        if let Some(end) = self.raw {
            if line.start == end {
                self.raw = None;
                return Element::BlockEnd;
            }
            return Element::Text;
        }
        if let Some(open) = self.open.last().copied() {
            if line.start == open.end {
                self.open.pop();
                if open.kind != Kind::Greater {
                    self.in_drawer = false;
                }
                return match open.kind {
                    Kind::Greater => Element::BlockEnd,
                    Kind::Drawer | Kind::Properties => Element::DrawerEnd,
                };
            }
            if open.kind == Kind::Properties {
                return if is_property(&self.text) {
                    Element::Property
                } else {
                    Element::Text
                };
            }
        }
        let at = |range: Range<usize>| line.start + range.start..line.start + range.end;
        match shape(&self.text) {
            Shape::Heading { level, todo, tags } => {
                // Every element ends before the next heading, so none is open here.
                self.open.clear();
                self.in_drawer = false;
                Element::Heading {
                    level,
                    todo: todo.map(at),
                    tags: tags.map(at),
                }
            }
            Shape::BlockBegin { name } => self.block(name),
            Shape::DrawerBegin { properties } => self.drawer(properties),
            Shape::DrawerEnd => self.drawer(false),
            // A closing line with nothing open is text, as in Org.
            Shape::BlockEnd { .. } => Element::Text,
            Shape::Keyword => Element::Keyword,
            Shape::Comment => Element::Comment,
            Shape::TableRow => Element::TableRow,
            Shape::ListItem => Element::ListItem,
            Shape::Text => Element::Text,
        }
    }

    /// A line that opens a block named `name`, bytes in the line, if a line closes it.
    fn block(&mut self, name: Range<usize>) -> Element {
        let name = self.text[name].to_owned();
        let limit = self.limit();
        match self.scan.find(&Close::Block(&name), self.line.next, limit) {
            Some(end) if is_raw(&name) => {
                self.raw = Some(end);
                Element::BlockBegin
            }
            Some(end) => {
                self.open.push(Open {
                    end,
                    kind: Kind::Greater,
                });
                Element::BlockBegin
            }
            None => Element::Text,
        }
    }

    /// A line that opens a drawer, the properties drawer or another, if a line closes it.
    fn drawer(&mut self, properties: bool) -> Element {
        // A drawer holds no drawer.
        if self.in_drawer {
            return Element::Text;
        }
        let limit = self.limit();
        let Some(end) = self.scan.find(&Close::Drawer, self.line.next, limit) else {
            return Element::Text;
        };
        self.in_drawer = true;
        self.open.push(Open {
            end,
            kind: if properties {
                Kind::Properties
            } else {
                Kind::Drawer
            },
        });
        Element::DrawerBegin
    }
}

impl Iterator for Parse<'_> {
    type Item = (Range<usize>, Element);

    fn next(&mut self) -> Option<Self::Item> {
        // The line after the range is not read: it may be long.
        if !self.first && self.reader.at().is_none_or(|at| at >= self.end) {
            return None;
        }
        let line = self.reader.next(&mut self.text)?;
        self.first = false;
        self.line = line;
        let kind = self.kind();
        Some((line.start..line.end, kind))
    }
}
