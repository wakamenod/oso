//! What tangling reads of an Org document, in one pass of the line parser: the headings with
//! whether each is commented or archived and its property drawer, the file's top property
//! drawer, the `#+PROPERTY` keywords, and the src blocks with their begin line read as Org
//! reads it, their `#+HEADER` lines, the names Babel finds them by, and their bodies.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! It also notes what would make Org 9.8.10 tangle differently from this reading, for the plan
//! to refuse: a carriage return, `#+SETUPFILE`, a `#+TODO` line, file-local variables, and a
//! `#+begin_src` or `#+end_src` line Babel would pair differently from Org's parser.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use regex::Regex;

use super::super::Element;
use crate::rope::Rope;

/// The patterns the reading uses, compiled once a plan.
pub(super) struct Patterns {
    src_begin: Regex,
    begin_line: Regex,
    end_line: Regex,
    affiliated: Regex,
    keyword_run: Regex,
    name_line: Regex,
    planning: Regex,
    drawer_begin: Regex,
    drawer_end: Regex,
    drawer_line: Regex,
    property: Regex,
    comment: Regex,
    priority: Regex,
    pub noweb: Regex,
    pub noweb_wrap: Regex,
    pub call: Regex,
}

/// Compiles a pattern written here; they are fixed and valid, so a failure is a bug.
#[expect(
    clippy::expect_used,
    reason = "the patterns are constants checked by the tests"
)]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a tangle pattern compiles")
}

impl Patterns {
    pub fn new() -> Self {
        Self {
            src_begin: compile(r"(?i)^[ \t]*#\+begin_src(?:[ \t]|$)"),
            begin_line: compile(
                r#"(?i)^[ \t]*#\+BEGIN_SRC(?: +(\S+))?((?: +(?:-(?:l ".+"|[ikr])|[-+]n(?: *[0-9]+)?))+)?(.*)[ \t]*$"#,
            ),
            end_line: compile(r"(?i)^[ \t]*#\+end_src"),
            affiliated: compile(
                r"(?i)^[ \t]*#\+(?:(?:CAPTION|RESULTS)(?:\[.*\])?|DATA|HEADERS?|LABEL|NAME|PLOT|RESNAME|RESULT|SOURCE|SRCNAME|TBLNAME|ATTR_[-_A-Za-z0-9]+):[ \t]*",
            ),
            keyword_run: compile(r"^[ \t]*#\+\S+:"),
            name_line: compile(r"(?i)^[ \t]*#\+name:[ \t]*(.*?)[ \t]*$"),
            planning: compile(r"^[ \t]*(?:CLOSED|DEADLINE|SCHEDULED):"),
            drawer_begin: compile(r"(?i)^[ \t]*:PROPERTIES:[ \t]*$"),
            drawer_end: compile(r"(?i)^[ \t]*:END:[ \t]*$"),
            drawer_line: compile(r"^[ \t]*:\S+:(?:[ \t].*)?$"),
            property: compile(r"^[ \t]*:(\S+):(?:$|[ \t]+(.*?))[ \t]*$"),
            comment: compile(r"^[ \t]*#(?: |$)"),
            priority: compile(r"(?i)^.*?\[#(?:[A-Z]|[0-9]|[1-5][0-9]|6[0-4])\] ?"),
            noweb: compile(r"(.*?)(<<([^ \t\n](?:.*?[^ \t\n])?)>>)"),
            noweb_wrap: compile(r"<<([^ \t\n](?:.*?[^ \t\n])?)>>"),
            call: compile(r"\(.*\)"),
        }
    }
}

/// A property line: its key in upper case, and its value.
pub(super) type Property = (String, String);

/// A heading.
pub(super) struct Heading {
    /// The heading around it, by index.
    pub parent: Option<usize>,
    /// Whether it or a heading around it is commented.
    pub commented: bool,
    /// Whether it or a heading around it is tagged `ARCHIVE`.
    pub archived: bool,
    /// Its property drawer's lines, if it has one.
    pub properties: Vec<Property>,
}

/// A src block as Org reads it.
pub(super) struct Block {
    /// The line index of its first `#+HEADER`, `#+NAME` or other affiliated line, or of its
    /// begin line.
    pub first: usize,
    /// The line index of `#+begin_src`.
    pub begin: usize,
    /// The line index of `#+end_src`.
    pub end: usize,
    /// The innermost heading around it, by index.
    pub heading: Option<usize>,
    pub language: Option<String>,
    pub switches: String,
    pub params: String,
    /// `#+HEADER` values, in order.
    pub headers: Vec<String>,
    /// The `#+NAME` values Babel's search for a name finds it by: those in the run of keyword
    /// lines just above it.
    pub names: Vec<String>,
    /// The lines between, each with its line break.
    pub raw: Range<usize>,
}

/// A document, as tangling reads it.
pub(super) struct Doc {
    pub text: String,
    /// Each line's range, without its line break.
    pub lines: Vec<Range<usize>>,
    pub headings: Vec<Heading>,
    /// The file's top property drawer.
    pub top: Vec<Property>,
    /// The `#+PROPERTY` values, key and value, in order.
    pub keywords: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    /// `ID` and `CUSTOM_ID` property values, case folded.
    pub ids: HashSet<String>,
    /// The first block with each `#+NAME`, by the name case folded.
    pub named: HashMap<String, usize>,
    /// The line indexes of what would make Org read the file differently, if any.
    pub carriage_return: Option<usize>,
    pub setup_file: Option<usize>,
    pub todo_keywords: Option<usize>,
    pub local_variables: Option<usize>,
    pub coding: Option<usize>,
    pub stray: Option<usize>,
    /// The bytes read, for the tests' count of work.
    pub read: usize,
}

impl Doc {
    /// Reads `rope`. A text whose every line break is CRLF, with no other carriage return, is
    /// read with LF line breaks, as Emacs reads it.
    pub fn read(rope: &Rope, patterns: &Patterns) -> Self {
        let text = rope.to_string();
        if is_crlf(&text) {
            let lf = Rope::from(text.replace("\r\n", "\n").as_str());
            return Self::read_text(&lf, lf.to_string(), patterns);
        }
        Self::read_text(rope, text, patterns)
    }

    fn read_text(rope: &Rope, text: String, patterns: &Patterns) -> Self {
        let mut kinds = Vec::new();
        let mut lines = Vec::new();
        for (range, element) in super::super::lines(rope, 0..rope.len()) {
            lines.push(range);
            kinds.push(element);
        }
        let mut doc = Self {
            read: text.len(),
            text,
            lines,
            headings: Vec::new(),
            top: Vec::new(),
            keywords: Vec::new(),
            blocks: Vec::new(),
            ids: HashSet::new(),
            named: HashMap::new(),
            carriage_return: None,
            setup_file: None,
            todo_keywords: None,
            local_variables: None,
            coding: None,
            stray: None,
        };
        doc.scan(&kinds, patterns);
        for (index, block) in doc.blocks.iter().enumerate() {
            for name in &block.names {
                doc.named.entry(fold(name)).or_insert(index);
            }
        }
        doc
    }

    /// The text of line `index`.
    pub fn line(&self, index: usize) -> &str {
        &self.text[self.lines[index].clone()]
    }

    /// The line index holding byte `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.lines
            .partition_point(|range| range.end < offset)
            .min(self.lines.len().saturating_sub(1))
    }

    fn scan(&mut self, kinds: &[Element], patterns: &Patterns) {
        if let Some(at) = self.text.find('\r') {
            self.carriage_return = Some(self.line_of(at));
        }
        self.local_variables();
        self.top = self.top_drawer(patterns);
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let mut open: Option<usize> = None;
        for (index, kind) in kinds.iter().enumerate() {
            if let Some(begin) = open {
                match kind {
                    Element::BlockEnd => {
                        open = None;
                        self.block(begin, index, stack.last().map(|&(h, _)| h), patterns);
                    }
                    // A line Babel would take for the block's end.
                    _ if patterns.end_line.is_match(self.line(index)) => {
                        self.stray.get_or_insert(index);
                    }
                    _ => {}
                }
                continue;
            }
            let line = self.line(index);
            let opens = *kind == Element::BlockBegin && patterns.src_begin.is_match(line);
            // A begin line that opens no src block: Babel's search would start there.
            let loose = !opens && is_loose_begin(line);
            let id = (*kind == Element::Property)
                .then(|| property(line, patterns))
                .flatten()
                .filter(|(key, _)| key == "ID" || key == "CUSTOM_ID");
            if loose {
                self.stray.get_or_insert(index);
            }
            if let Some((_, value)) = id {
                self.ids.insert(fold(&value));
            }
            match kind {
                Element::Heading { level, tags, .. } => {
                    while stack.last().is_some_and(|&(_, l)| l >= *level) {
                        stack.pop();
                    }
                    let parent = stack.last().map(|&(h, _)| h);
                    let tags = tags
                        .clone()
                        .map(|t| self.text[t].to_owned())
                        .unwrap_or_default();
                    let heading = self.heading(index, *level, parent, &tags, patterns);
                    stack.push((self.headings.len(), *level));
                    self.headings.push(heading);
                }
                Element::BlockBegin if opens => open = Some(index),
                Element::Keyword => self.keyword(index),
                _ => {}
            }
        }
    }

    /// A heading at line `index`.
    fn heading(
        &self,
        index: usize,
        level: usize,
        parent: Option<usize>,
        tags: &str,
        patterns: &Patterns,
    ) -> Heading {
        let line = self.line(index);
        let parent_heading = parent.map(|p| &self.headings[p]);
        Heading {
            parent,
            commented: parent_heading.is_some_and(|p| p.commented)
                || commented(&line[level..], patterns),
            archived: parent_heading.is_some_and(|p| p.archived)
                || tags.split(':').any(|tag| tag == "ARCHIVE"),
            properties: self.drawer_after(index + 1, true, patterns),
        }
    }

    /// The property drawer starting at line `index`, or after a planning line there when
    /// `planning` allows one.
    fn drawer_after(&self, mut index: usize, planning: bool, patterns: &Patterns) -> Vec<Property> {
        if planning && index < self.lines.len() && patterns.planning.is_match(self.line(index)) {
            index += 1;
        }
        if index >= self.lines.len() || !patterns.drawer_begin.is_match(self.line(index)) {
            return Vec::new();
        }
        let mut properties = Vec::new();
        for at in index + 1..self.lines.len() {
            let line = self.line(at);
            if patterns.drawer_end.is_match(line) {
                return properties;
            }
            if !patterns.drawer_line.is_match(line) {
                return Vec::new();
            }
            if let Some(found) = property(line, patterns) {
                properties.push(found);
            }
        }
        Vec::new()
    }

    /// The file's top property drawer: after blank lines, then comment lines.
    fn top_drawer(&self, patterns: &Patterns) -> Vec<Property> {
        let mut index = 0;
        while index < self.lines.len()
            && self
                .line(index)
                .bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b'\r'))
        {
            index += 1;
        }
        while index < self.lines.len() && patterns.comment.is_match(self.line(index)) {
            index += 1;
        }
        self.drawer_after(index, false, patterns)
    }

    fn keyword(&mut self, index: usize) {
        let line = self.line(index).trim_start_matches([' ', '\t']);
        let Some(rest) = line.get(2..) else { return };
        let Some((key, value)) = rest.split_once(':') else {
            return;
        };
        let value = value.trim_matches([' ', '\t']);
        if key.eq_ignore_ascii_case("PROPERTY") {
            self.keywords.push((key.to_owned(), value.to_owned()));
        } else if key.eq_ignore_ascii_case("SETUPFILE") {
            self.setup_file.get_or_insert(index);
        } else if ["TODO", "SEQ_TODO", "TYP_TODO"]
            .iter()
            .any(|k| key.eq_ignore_ascii_case(k))
        {
            self.todo_keywords.get_or_insert(index);
        }
    }

    /// The src block from line `begin` to line `end`.
    fn block(&mut self, begin: usize, end: usize, heading: Option<usize>, patterns: &Patterns) {
        let mut first = begin;
        let mut headers = Vec::new();
        while first > 0 {
            let line = self.line(first - 1);
            let Some(found) = patterns.affiliated.find(line) else {
                break;
            };
            let key = line[..found.end()]
                .trim_start_matches([' ', '\t'])
                .trim_start_matches("#+");
            if key.len() >= 6 && key[..6].eq_ignore_ascii_case("header") {
                headers.push(line[found.end()..].trim_matches([' ', '\t']).to_owned());
            }
            first -= 1;
        }
        headers.reverse();
        let mut names = Vec::new();
        let mut run = begin;
        while run > 0 && patterns.keyword_run.is_match(self.line(run - 1)) {
            run -= 1;
            if let Some(name) = patterns.name_line.captures(self.line(run)) {
                names.push(name[1].to_owned());
            }
        }
        names.reverse();
        let line = self.line(begin);
        let (language, switches, params) = match patterns.begin_line.captures(line) {
            Some(found) => (
                found.get(1).map(|m| m.as_str().to_owned()),
                found.get(2).map_or("", |m| m.as_str()).to_owned(),
                // Org trims the arguments.
                found
                    .get(3)
                    .map_or("", |m| m.as_str().trim_matches([' ', '\t', '\n', '\r']))
                    .to_owned(),
            ),
            None => (None, String::new(), String::new()),
        };
        let body_start = self
            .lines
            .get(begin + 1)
            .map_or(self.text.len(), |r| r.start);
        let body_end = self.lines[end].start.max(body_start);
        self.blocks.push(Block {
            first,
            begin,
            end,
            heading,
            language,
            switches,
            params,
            headers,
            names,
            raw: body_start..body_end,
        });
    }

    /// Notes the file-local variables Emacs would read, other than a `-*-` line naming the
    /// mode or UTF-8, and a coding other than UTF-8, which Emacs would read the file in.
    fn local_variables(&mut self) {
        let cookie_line = usize::from(self.text.starts_with("#!"));
        if !super::coding::xml_utf8(&self.text) {
            self.coding = Some(0);
        }
        for (key, value) in super::coding::cookie(&self.text).unwrap_or_default() {
            if key == "coding" {
                if !super::coding::is_utf8(&value) {
                    self.coding.get_or_insert(cookie_line);
                }
            } else if key != "mode" {
                self.local_variables.get_or_insert(cookie_line);
            }
        }
        if let Some(at) = super::coding::local_variables(&self.text) {
            self.local_variables.get_or_insert(self.line_of(at));
        }
    }
}

/// `text` case folded, as Emacs's case-insensitive search compares names.
pub(super) fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Whether every line break of `text` is CRLF and it holds no other carriage return.
fn is_crlf(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.contains('\r')
        && bytes.iter().enumerate().all(|(at, &b)| match b {
            b'\r' => bytes.get(at + 1) == Some(&b'\n'),
            b'\n' => at > 0 && bytes[at - 1] == b'\r',
            _ => true,
        })
}

/// Whether a line starts a `#+begin_src…` Babel's search matches though Org's parser opens no
/// src block there, as `#+begin_srcx`.
fn is_loose_begin(line: &str) -> bool {
    let rest = line.trim_start_matches([' ', '\t']);
    rest.get(.."#+begin_src".len())
        .is_some_and(|head| head.eq_ignore_ascii_case("#+begin_src"))
}

/// Whether a heading's title, after its stars, is commented: `COMMENT` after an optional
/// `TODO` or `DONE` and an optional priority cookie, then a space or the end.
fn commented(title: &str, patterns: &Patterns) -> bool {
    let mut rest = title.trim_start_matches([' ', '\t']);
    for keyword in ["TODO", "DONE"] {
        if let Some(after) = rest.strip_prefix(keyword)
            && (after.is_empty() || after.starts_with(' '))
        {
            rest = after.trim_start_matches([' ', '\t']);
            break;
        }
    }
    if let Some(found) = patterns.priority.find(rest) {
        rest = &rest[found.end()..];
    }
    rest.strip_prefix("COMMENT")
        .is_some_and(|after| after.is_empty() || after.starts_with(' '))
}

/// A property line's key in upper case and its value.
fn property(line: &str, patterns: &Patterns) -> Option<Property> {
    let found = patterns.property.captures(line)?;
    let value = found.get(2).map_or("", |m| m.as_str());
    Some((found[1].to_uppercase(), value.to_owned()))
}
