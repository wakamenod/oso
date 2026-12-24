//! What a line of a Makefile is (ADR 0349): whether it is in a rule's recipe, whose lines must
//! start with a TAB, for the keys that keep that TAB.
//!
//! Must not depend on: `buffer`; it reads a rope.
//!
//! A rule's recipe goes on over recipe lines, blank lines, comments and conditionals. The lines
//! are read forward, in one pass over the places asked about, from at most [`LINE_LOOKBACK`]
//! before each, within the command's [`Budget`]. A long line is known by its first
//! [`LINE_HEAD`] bytes.

use std::ops::Range;

use super::{Budget, LINE_COST, LINE_LOOKBACK};
use crate::rope::Rope;

/// The first bytes kept of a line, with those it goes on over.
const LINE_HEAD: usize = 4096;

/// The targets that are settings of `make`'s and take no recipe. `.DEFAULT` takes one.
const SPECIAL_TARGETS: [&[u8]; 15] = [
    b".PHONY",
    b".SUFFIXES",
    b".PRECIOUS",
    b".INTERMEDIATE",
    b".NOTINTERMEDIATE",
    b".SECONDARY",
    b".SECONDEXPANSION",
    b".DELETE_ON_ERROR",
    b".IGNORE",
    b".LOW_RESOLUTION_TIME",
    b".SILENT",
    b".EXPORT_ALL_VARIABLES",
    b".NOTPARALLEL",
    b".ONESHELL",
    b".POSIX",
];

/// What a line is, with those before it that end in a backslash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MakeLine {
    Blank,
    /// A recipe's, with its TAB.
    Recipe,
    /// A recipe's by where it is, but with no TAB.
    Untabbed,
    /// A rule's that may have a recipe after it.
    Rule,
    /// In the body of a `define`, or its `endef`.
    Defined,
    /// Anything else: an assignment, a directive, a conditional, a comment, a special target.
    Other,
}

/// `make`'s functions: a call has a blank after the name.
const FUNCTIONS: [&[u8]; 39] = [
    b"abspath",
    b"addprefix",
    b"addsuffix",
    b"and",
    b"basename",
    b"call",
    b"dir",
    b"error",
    b"eval",
    b"file",
    b"filter",
    b"filter-out",
    b"findstring",
    b"firstword",
    b"flavor",
    b"foreach",
    b"guile",
    b"if",
    b"info",
    b"intcmp",
    b"join",
    b"lastword",
    b"let",
    b"notdir",
    b"or",
    b"origin",
    b"patsubst",
    b"realpath",
    b"shell",
    b"sort",
    b"strip",
    b"subst",
    b"suffix",
    b"value",
    b"warning",
    b"wildcard",
    b"word",
    b"wordlist",
    b"words",
];

/// What is known of a place asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MakePlace {
    /// What the line is, as read up to the place.
    pub(crate) line: MakeLine,
    /// Whether a recipe line may be here: a rule is above, with only its recipe between.
    pub(crate) in_recipe: bool,
    /// Whether the line before ends with a backslash that joins this one to it.
    pub(crate) goes_on: bool,
    /// Where the first of the lines so joined starts.
    pub(crate) head: usize,
}

/// What is at each of `ats`, ascending offsets, each line read up to there. `None` where a
/// `.RECIPEPREFIX` above says that recipes start with something else, and past the budget.
pub(crate) fn places(rope: &Rope, ats: &[usize], budget: &mut Budget) -> Vec<Option<MakePlace>> {
    let mut scan: Option<Scan> = None;
    ats.iter()
        .map(|&at| {
            let start = rope.line_start(rope.offset_to_point(at).row);
            let from = scan_start(rope, start);
            let scan = match &mut scan {
                Some(scan) if (from..=start).contains(&scan.at) => scan,
                stale => stale.insert(Scan::new(from)),
            };
            if !scan.read_to(rope, start, budget) {
                return None;
            }
            scan.place(rope, start..at, budget)
        })
        .collect()
}

/// The starts, ascending, of the lines in `spans` that are a recipe's but have no TAB, told from
/// all they are joined to. A line that `make` reads itself with spaces before it is none of them,
/// as a TAB would change what it means: a rule, a call of one of `make`'s functions, or nothing
/// but a variable. `spans` are ascending runs of whole lines; one pass reads each line
/// once. Of lines joined by backslashes only the first counts, and none after a `.RECIPEPREFIX`
/// does. The spans past the budget are left out. Lines outside the spans may be among them.
pub(crate) fn untabbed(
    rope: &Rope,
    spans: impl IntoIterator<Item = Range<usize>>,
    budget: &mut Budget,
) -> Vec<usize> {
    let mut found = Vec::new();
    let mut scan: Option<Scan> = None;
    for span in spans {
        let from = scan_start(rope, span.start);
        let mut at = match scan.take() {
            Some(scan) if (from..=span.start).contains(&scan.at) => scan,
            _ => Scan::new(from),
        };
        if !at.read_to(rope, span.end, budget) {
            break;
        }
        found.append(&mut at.untabbed);
        scan = Some(at);
    }
    // The last line, if it goes on past the spans.
    if let Some(mut scan) = scan
        && scan.joined.goes_on
    {
        scan.pass_line();
        found.append(&mut scan.untabbed);
    }
    found
}

/// Where a pass for the line that starts at `start` starts: the first whole line within reach,
/// or the line itself.
fn scan_start(rope: &Rope, start: usize) -> usize {
    let from = start.saturating_sub(LINE_LOOKBACK);
    if from == 0 {
        return 0;
    }
    let row = rope
        .offset_to_point(rope.clip_offset(from, crate::sum_tree::Bias::Right))
        .row;
    rope.line_start(row + 1).min(start)
}

/// Whether `text`, a line with no line break, is a rule's that may have a recipe.
pub(crate) fn is_rule(text: &[u8]) -> bool {
    text.first().is_some_and(|byte| !is_blank(*byte)) && class(text, false) == Class::Rule
}

/// The pass over the lines, at the start of one.
#[derive(Debug)]
struct Scan {
    at: usize,
    /// Whether a rule is above, with only its recipe between.
    recipe: bool,
    /// How many `define`s are open.
    defines: usize,
    /// Whether a `.RECIPEPREFIX` was set.
    prefix: bool,
    /// The lines joined by backslashes so far, if the next is joined to them, and where they
    /// start.
    joined: Joined,
    /// Where the lines read that lack their TAB start.
    untabbed: Vec<usize>,
}

/// Lines joined by backslashes.
#[derive(Clone, Debug, Default)]
struct Joined {
    text: Vec<u8>,
    head: usize,
    goes_on: bool,
}

/// One line as its pieces are read: its first bytes, and the backslashes it ends with.
#[derive(Debug, Default)]
struct Reading {
    text: Vec<u8>,
    slashes: usize,
    /// Whether the last byte read is a carriage return, which may be the line end's.
    returned: bool,
}

impl Reading {
    fn feed(&mut self, piece: &[u8]) {
        let room = LINE_HEAD.saturating_sub(self.text.len());
        self.text.extend_from_slice(&piece[..piece.len().min(room)]);
        let body = piece.strip_suffix(b"\r").unwrap_or(piece);
        if !body.is_empty() {
            let slashes = body.iter().rev().take_while(|&&b| b == b'\\').count();
            let all = slashes == body.len() && !self.returned;
            self.slashes = if all { self.slashes + slashes } else { slashes };
            self.returned = false;
        }
        self.returned |= body.len() < piece.len();
    }

    /// Adds the line, which starts at `start`, to `joined`.
    fn join(&self, start: usize, joined: &mut Joined) {
        if !joined.goes_on {
            joined.text.clear();
            joined.head = start;
        }
        joined.goes_on = self.slashes % 2 == 1;
        let text = self.text.strip_suffix(b"\r").unwrap_or(&self.text);
        let text = match text.strip_suffix(b"\\") {
            Some(text) if joined.goes_on => text,
            _ => text,
        };
        let room = LINE_HEAD.saturating_sub(joined.text.len());
        joined.text.extend_from_slice(&text[..text.len().min(room)]);
        if joined.goes_on && joined.text.len() < LINE_HEAD {
            joined.text.push(b' ');
        }
    }
}

impl Scan {
    fn new(at: usize) -> Self {
        Self {
            at,
            recipe: false,
            defines: 0,
            prefix: false,
            joined: Joined::default(),
            untabbed: Vec::new(),
        }
    }

    /// Reads the lines up to the one that starts at `to`; false past the budget.
    fn read_to(&mut self, rope: &Rope, to: usize, budget: &mut Budget) -> bool {
        let rows = rope.offset_to_point(to).row - rope.offset_to_point(self.at).row;
        if !budget.spend((to - self.at) + rows * LINE_COST) {
            return false;
        }
        let mut reading = Reading::default();
        let (mut start, mut base) = (self.at, self.at);
        for chunk in rope.chunks_in_range(self.at..to) {
            for piece in chunk.as_bytes().split_inclusive(|&byte| byte == b'\n') {
                base += piece.len();
                let Some(last) = piece.strip_suffix(b"\n") else {
                    reading.feed(piece);
                    continue;
                };
                reading.feed(last);
                reading.join(start, &mut self.joined);
                if !self.joined.goes_on {
                    self.pass_line();
                }
                reading = Reading::default();
                start = base;
            }
        }
        // The text's last line, with no line break.
        if start < base {
            reading.join(start, &mut self.joined);
            if !self.joined.goes_on {
                self.pass_line();
            }
        }
        self.at = to;
        true
    }

    /// What the line just read, with those joined to it, makes of the lines after it.
    fn pass_line(&mut self) {
        let text = &self.joined.text;
        if self.defines > 0 {
            match define_word(text) {
                Some(true) => self.defines += 1,
                Some(false) => self.defines -= 1,
                None => {}
            }
            return;
        }
        match class(text, self.recipe) {
            Class::Untabbed if !self.prefix && !is_make_s(text) => {
                self.untabbed.push(self.joined.head);
            }
            Class::Blank | Class::Recipe | Class::Untabbed | Class::Between => {}
            Class::Rule => self.recipe = true,
            Class::Define => (self.defines, self.recipe) = (1, false),
            Class::Prefix => (self.prefix, self.recipe) = (true, false),
            Class::Other => self.recipe = false,
        }
    }

    /// What `line`, a line's start and the place asked about on it, is: the lines before it are
    /// read.
    fn place(&self, rope: &Rope, line: Range<usize>, budget: &mut Budget) -> Option<MakePlace> {
        let end = rope.clip_offset(
            line.end.min(line.start + LINE_HEAD),
            crate::sum_tree::Bias::Left,
        );
        if self.prefix || !budget.spend((end - line.start).max(LINE_COST)) {
            return None;
        }
        let mut reading = Reading::default();
        for chunk in rope.chunks_in_range(line.start..end) {
            reading.feed(chunk.as_bytes());
        }
        let mut joined = self.joined.clone();
        let goes_on = joined.goes_on;
        reading.join(line.start, &mut joined);
        let class = class(&joined.text, self.recipe);
        Some(MakePlace {
            line: match class {
                _ if self.defines > 0 => MakeLine::Defined,
                Class::Blank => MakeLine::Blank,
                Class::Recipe => MakeLine::Recipe,
                Class::Untabbed => MakeLine::Untabbed,
                Class::Rule => MakeLine::Rule,
                Class::Between | Class::Define | Class::Prefix | Class::Other => MakeLine::Other,
            },
            in_recipe: self.recipe && self.defines == 0,
            goes_on,
            head: joined.head,
        })
    }
}

/// What a line does to the recipe it may be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Blank,
    Recipe,
    Untabbed,
    /// A comment or a conditional, which a recipe goes on after.
    Between,
    Rule,
    Define,
    /// An assignment of `.RECIPEPREFIX`.
    Prefix,
    Other,
}

/// What `text` is, a line with those joined to it, outside a `define`; `recipe` if a recipe line
/// may be there.
fn class(text: &[u8], recipe: bool) -> Class {
    if recipe && text.first() == Some(&b'\t') {
        return Class::Recipe;
    }
    let body = text.trim_ascii();
    let indented = text.first().is_some_and(|&byte| is_blank(byte));
    match body.first() {
        None => return Class::Blank,
        Some(b'#') => return Class::Between,
        // A call at the line's start, as `$(eval …)`, is `make`'s and no shell code.
        Some(b'$') if !indented => return Class::Other,
        Some(_) => {}
    }
    if let Some(class) = directive(body) {
        return class;
    }
    match operator(body) {
        Some((name, Operator::Assign)) if is_word(name) => {
            if name == b".RECIPEPREFIX" {
                Class::Prefix
            } else {
                Class::Other
            }
        }
        // `curl https://…` with spaces before it is a recipe line that lacks its TAB.
        Some((targets, Operator::Rule(rest))) if !(recipe && indented) => {
            let special = |target: &[u8]| SPECIAL_TARGETS.contains(&target);
            if words(targets).all(special) || sets_variable(rest) {
                Class::Other
            } else {
                Class::Rule
            }
        }
        _ if recipe => Class::Untabbed,
        _ => Class::Other,
    }
}

/// Whether `make` reads `text`, an indented line of [`Class::Untabbed`], itself, and does not
/// refuse it for want of a TAB: a rule, as in a conditional; `$(error …)` and its kin; or one
/// variable alone, which may hold rules or nothing. So is one too long to tell.
fn is_make_s(text: &[u8]) -> bool {
    let body = text.trim_ascii();
    text.len() >= LINE_HEAD
        || matches!(operator(body), Some((_, Operator::Rule(_))))
        || is_call(body)
}

/// Whether `body` starts with a call of one of [`FUNCTIONS`], or is one `$(…)`, `${…}` or `$a`.
fn is_call(body: &[u8]) -> bool {
    let Some(rest) = body.strip_prefix(b"$") else {
        return false;
    };
    let Some(inner) = rest.strip_prefix(b"(").or(rest.strip_prefix(b"{")) else {
        return rest.len() < 2;
    };
    let name = inner.split(|&byte| is_blank(byte)).next().unwrap_or(inner);
    if name.len() < inner.len() && FUNCTIONS.contains(&name) {
        return true;
    }
    let mut depth = 0usize;
    let end = rest.iter().position(|byte| {
        match byte {
            b'(' | b'{' => depth += 1,
            b')' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0
    });
    end.is_none_or(|end| end + 1 == rest.len())
}

/// What a line that starts with a directive's word is, if `body` is one: `export: a` is a rule,
/// and `define = a` an assignment.
fn directive(body: &[u8]) -> Option<Class> {
    let mut words = words(body);
    let word = words.next()?;
    let rest = body[word.len()..].trim_ascii_start();
    if matches!(rest, [b'=' | b':', ..] | [b'+' | b'?' | b'!', b'=', ..]) {
        return None;
    }
    match word {
        b"ifeq" | b"ifneq" | b"ifdef" | b"ifndef" | b"else" | b"endif" => Some(Class::Between),
        b"define" => Some(Class::Define),
        b"override" | b"export" | b"private" if words.next() == Some(b"define") => {
            Some(Class::Define)
        }
        b"override" | b"export" | b"unexport" | b"private" | b"undefine" | b"include"
        | b"-include" | b"sinclude" | b"vpath" | b"load" | b"-load" | b"endef" => {
            Some(Class::Other)
        }
        _ => None,
    }
}

/// Whether `text`, a line in a `define`, opens another (`true`) or closes one (`false`). A line
/// that starts with a TAB does neither.
fn define_word(text: &[u8]) -> Option<bool> {
    if text.first() == Some(&b'\t') {
        return None;
    }
    match words(text).next()? {
        b"define" => Some(true),
        b"endef" => Some(false),
        _ => None,
    }
}

/// The first operator of a line outside `$(…)` and `${…}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator<'a> {
    /// `=`, or `:=` and its kin.
    Assign,
    /// `:` or `::`, with what follows it.
    Rule(&'a [u8]),
}

/// The first operator of `body` before a comment, and what is before it.
fn operator(body: &[u8]) -> Option<(&[u8], Operator<'_>)> {
    let at = outside_calls(body, |byte| matches!(byte, b'=' | b':' | b'#'))?;
    let before = &body[..at];
    match body[at] {
        b'=' => {
            let name = before.strip_suffix(b"+").or(before.strip_suffix(b"?"));
            let name = name.or(before.strip_suffix(b"!")).unwrap_or(before);
            Some((name.trim_ascii_end(), Operator::Assign))
        }
        b':' => {
            let colons = body[at..].iter().take_while(|&&b| b == b':').count();
            let rest = &body[at + colons..];
            let operator = match rest.first() {
                Some(b'=') => Operator::Assign,
                _ => Operator::Rule(rest),
            };
            Some((before.trim_ascii_end(), operator))
        }
        _ => None,
    }
}

/// Whether `rest`, what follows a rule's colon, sets a variable for its targets, as
/// `a: CFLAGS += -g` does.
fn sets_variable(rest: &[u8]) -> bool {
    outside_calls(rest, |byte| matches!(byte, b'=' | b';' | b'#'))
        .is_some_and(|at| rest[at] == b'=')
}

/// Where the first byte of `text` that `is` takes is, outside `$(…)` and `${…}`.
fn outside_calls(text: &[u8], is: impl Fn(u8) -> bool) -> Option<usize> {
    let mut depth = 0usize;
    let mut before = 0;
    for (at, &byte) in text.iter().enumerate() {
        match byte {
            b'(' | b'{' if depth > 0 || before == b'$' => depth += 1,
            b')' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && before != b'\\' && is(byte) => return Some(at),
            _ => {}
        }
        before = byte;
    }
    None
}

/// Whether `name` is one word: a name with no blank outside `$(…)`.
fn is_word(name: &[u8]) -> bool {
    !name.is_empty() && outside_calls(name, is_blank).is_none()
}

fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&byte| is_blank(byte))
        .filter(|word| !word.is_empty())
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

#[cfg(test)]
mod tests;
