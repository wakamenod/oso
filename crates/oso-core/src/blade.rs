//! What the pieces of a Blade template are (ADR 0372): its echoes, directives, PHP and comments, for the
//! commands to share. What no piece holds is HTML.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads text.
//!
//! - A directive is an `@` with no word character before it and a name, any name, as a project can add
//!   its own. Its `( … )` may stand after blanks and go over lines, with PHP's strings read whole.
//!   An `@click="…"`, as some scripts have it, is an attribute.
//! - `@@name` and `@{{ … }}` are text, and so is all in an `@verbatim`.
//! - In the start tag of an `<x-…>`, the value of a `:name` holds PHP, but not that of a `::name`.
//! - What has no end yet is being typed, and ends with its line.
//! - A pass costs what the text's length does: nothing is read more than a few times, but for the first
//!   `MOST_OPEN` `( … )` with no end, of which no more than `MOST_ARGUMENTS` each are.

mod names;

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

pub(crate) use names::{Role, ends, own_end};

/// The longest `( … )` of a directive that is looked through for its end.
const MOST_ARGUMENTS: usize = 8 << 10;

/// How many `( … )` with no end are looked through before all others end with their lines.
const MOST_OPEN: usize = 64;

/// The at-rules of CSS that take a `( … )`, so that a `<style>` in a template has no PHP there.
const AT_RULES: [&str; 3] = ["media", "supports", "container"];

/// The directives that give what they hold a name, in their first argument.
const NAMING: [&str; 7] = [
    "section",
    "push",
    "pushOnce",
    "prepend",
    "prependOnce",
    "fragment",
    "slot",
];

/// What a piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `{{ … }}`, `{!! … !!}` or `{{{ … }}}`.
    Echo,
    /// `@name`, with its `( … )` if it has one.
    Directive,
    /// `@php … @endphp`, or `<?php … ?>`.
    Php,
    /// The value of a component's `:name`.
    Value,
    /// `{{-- … --}}`.
    Comment,
    /// `@verbatim … @endverbatim`, `@{{ … }}` or `@@name`.
    Text,
}

/// A piece of a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: Kind,
    pub range: Range<usize>,
    /// The PHP in it, without what is around it; in a comment and in text, what they hold.
    pub inner: Range<usize>,
    /// A directive's name, without its `@`.
    pub name: Range<usize>,
    /// Whether a directive has more than one argument.
    several: bool,
}

/// The pieces of `text`, in order and apart.
#[must_use]
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        pieces: Vec::new(),
        ended: Vec::new(),
        open: 0,
        tag: None,
    };
    reader.read();
    reader.pieces
}

/// The directives that hold others between them and their end, as pairs of places in `pieces`: `@if` and
/// its `@endif`. One with no end holds nothing, so a name that is not Laravel's needs no list.
#[must_use]
pub fn pairs(text: &str, pieces: &[Piece]) -> Vec<(usize, usize)> {
    let mut open: Vec<(Cow<'_, str>, usize)> = Vec::new();
    // Where each name stands in `open`, the last one last.
    let mut places: HashMap<Cow<'_, str>, Vec<usize>> = HashMap::new();
    let mut found = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        if piece.kind != Kind::Directive {
            continue;
        }
        let name = lowercase(&text[piece.name.clone()]);
        let own = name.strip_prefix("end");
        let openers = names::others_ended(&name).iter().copied().chain(own);
        let place = (openers.filter_map(|name| places.get(name)?.last().copied())).max();
        if let Some(place) = place {
            found.push((open[place].1, index));
            // What was opened inside it has no end.
            for (name, _) in open.drain(place..) {
                places.get_mut(&name).and_then(Vec::pop);
            }
        } else if !(name == "section" && piece.several) {
            places.entry(name.clone()).or_default().push(open.len());
            open.push((name, index));
        }
    }
    found.sort_unstable();
    found
}

/// `name` as names compare, which ignore case.
fn lowercase(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// What a template names, in order, each with where its name is: the `@section`s and the like, from the
/// directive to its end, and the `<x-slot>`s. One whose name is not written out is none.
#[must_use]
pub fn named(text: &str, pieces: &[Piece]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = Vec::new();
    let mut ends = vec![None; pieces.len()];
    for (open, close) in pairs(text, pieces) {
        ends[open] = Some(pieces[close].range.end);
    }
    let mut slots: Vec<(usize, Range<usize>)> = Vec::new();
    let mut from = 0;
    for (piece, end) in pieces.iter().zip(ends) {
        slot_tags(text, from..piece.range.start, &mut slots, &mut found);
        from = piece.range.end;
        if piece.kind == Kind::Directive && NAMING.contains(&&text[piece.name.clone()]) {
            let end = end.unwrap_or(piece.range.end);
            found.extend(
                first_string(text, &piece.inner).map(|name| (piece.range.start..end, name)),
            );
        }
    }
    slot_tags(text, from..text.len(), &mut slots, &mut found);
    found.sort_unstable_by_key(|(range, _)| (range.start, usize::MAX - range.end));
    found
}

/// What the string that `range` of `text` starts with holds, if it is one with nothing to work out.
fn first_string(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let held = &text[range.clone()];
    let start = held.len() - held.trim_start().len();
    let quote = *held.as_bytes().get(start)?;
    if !matches!(quote, b'"' | b'\'') {
        return None;
    }
    let end = string_end(held.as_bytes(), start, quote)?;
    let name = &held[start + 1..end];
    let plain = !name.is_empty() && !name.contains(['$', '\\', '\n']);
    plain.then(|| range.start + start + 1..range.start + end)
}

/// Adds the `<x-slot>`s that end in `gap` of `text`, HTML between two pieces, to `found`, and keeps in
/// `open` where each that has no end yet starts and what it is named.
fn slot_tags(
    text: &str,
    gap: Range<usize>,
    open: &mut Vec<(usize, Range<usize>)>,
    found: &mut Vec<(Range<usize>, Range<usize>)>,
) {
    let mut at = gap.start;
    while let Some(next) = text[at..gap.end].find("x-slot") {
        let (tag, after) = (at + next, at + next + "x-slot".len());
        at = after;
        let rest = &text[after..gap.end];
        let before = &text[gap.start..tag];
        if before.ends_with("</") {
            // `</x-slot>` or `</x-slot:name>`.
            let name = rest
                .bytes()
                .take_while(|&b| b != b'>' && b != b'<' && b != b'\n');
            let end = after + name.count();
            if let Some((start, name)) = open.pop()
                && !name.is_empty()
                && text[end..gap.end].starts_with('>')
            {
                found.push((start..end + 1, name));
            }
        } else if before.ends_with('<') {
            // `<x-slot:name>` or `<x-slot name="name">`.
            let named = (rest.strip_prefix(':').map(|_| 1))
                .or_else(|| rest.starts_with(" name=\"").then_some(" name=\"".len()));
            let name = named.map_or(after..after, |skip| {
                let len = (rest[skip..].bytes())
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    .count();
                after + skip..after + skip + len
            });
            open.push((tag - 1, name));
        }
    }
}

impl Piece {
    /// The PHP it holds, if it can hold any: in a directive, only between its brackets.
    #[must_use]
    pub fn code(&self) -> Option<Range<usize>> {
        let holds = match self.kind {
            Kind::Echo | Kind::Php | Kind::Value => true,
            Kind::Directive => self.inner.start > self.name.end,
            Kind::Comment | Kind::Text => false,
        };
        holds.then(|| self.inner.clone())
    }
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    pieces: Vec<Piece>,
    /// What is known to be nowhere after `at`.
    ended: Vec<&'static str>,
    /// How many `( … )` were found with no end.
    open: usize,
    /// In an `<x-…>`'s start tag, the quote of the value at hand, or 0.
    tag: Option<u8>,
}

impl Reader<'_> {
    fn read(&mut self) {
        while let Some(&b) = self.bytes.get(self.at) {
            let taken = match b {
                b'{' => self.echo(),
                b'@' => self.at_sign(),
                b'<' => self.angle(),
                _ => self.tag.is_some() && self.in_tag(b),
            };
            if !taken {
                self.at += 1;
            }
        }
    }

    fn rest(&self) -> &[u8] {
        &self.bytes[self.at..]
    }

    /// Where the line that holds `from` ends.
    fn line_end(&self, from: usize) -> usize {
        find(&self.bytes[from..], b"\n").map_or(self.bytes.len(), |found| from + found)
    }

    /// Where `closer` is after `from`.
    fn closer(&mut self, from: usize, closer: &'static str) -> Option<usize> {
        if self.ended.contains(&closer) {
            return None;
        }
        let found = self.text.get(from..)?.find(closer);
        if found.is_none() {
            self.ended.push(closer);
        }
        Some(from + found?)
    }

    fn push(&mut self, kind: Kind, end: usize, inner: Range<usize>, name: Range<usize>) {
        self.pieces.push(Piece {
            kind,
            range: self.at..end,
            inner,
            name,
            several: false,
        });
        self.at = end;
    }

    /// A piece from here on whose opener is `open` bytes long, to `closer`.
    fn closed(&mut self, kind: Kind, open: usize, closer: &'static str) -> bool {
        let from = self.at + open;
        let (inner, end) = match self.closer(from, closer) {
            Some(found) => (found, found + closer.len()),
            None => {
                let end = self.line_end(from);
                (end, end)
            }
        };
        self.push(kind, end, from..inner, 0..0);
        true
    }

    fn echo(&mut self) -> bool {
        let rest = self.rest();
        if rest.starts_with(b"{{--") {
            return self.closed(Kind::Comment, 4, "--}}");
        }
        let (open, close): (&[u8], &[u8]) = if rest.starts_with(b"{!!") {
            (b"{!!", b"!!}")
        } else if rest.starts_with(b"{{{") {
            (b"{{{", b"}}}")
        } else if rest.starts_with(b"{{") {
            (b"{{", b"}}")
        } else {
            return false;
        };
        let from = self.at + open.len();
        let (inner, end) = self.echo_end(from, open, close);
        self.push(Kind::Echo, end, from..inner, 0..0);
        true
    }

    /// Where the echo ends whose code starts at `from`: before its closer and after it. One with another
    /// opener before its closer is being typed.
    fn echo_end(&self, from: usize, open: &[u8], close: &[u8]) -> (usize, usize) {
        let mut at = from;
        while at < self.bytes.len() {
            let rest = &self.bytes[at..];
            if rest.starts_with(close) {
                return (at, at + close.len());
            }
            if rest.starts_with(open) {
                break;
            }
            at += 1;
        }
        // No further than was read, so that a line of openers costs its length.
        let end = find(&self.bytes[from..at], b"\n").map_or(at, |found| from + found);
        (end, end)
    }

    fn at_sign(&mut self) -> bool {
        let before = self.text[..self.at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return false;
        }
        let rest = &self.bytes[self.at + 1..];
        if rest.starts_with(b"{{") || rest.starts_with(b"{!!") {
            // The echo after it, as text.
            let (start, count) = (self.at, self.pieces.len());
            self.at += 1;
            self.echo();
            if let Some(piece) = self.pieces.get_mut(count) {
                piece.kind = Kind::Text;
                piece.range.start = start;
            }
            return true;
        }
        let escaped = rest.first() == Some(&b'@');
        let from = self.at + 1 + usize::from(escaped);
        let Some(len) = name_len(&self.bytes[from..]) else {
            return false;
        };
        let name = from..from + len;
        if let Some(more) = modifiers(&self.bytes[name.end..]) {
            self.at = name.end + more;
            return true;
        }
        if escaped {
            self.push(Kind::Text, name.end, name, 0..0);
            return true;
        }
        self.directive(name)
    }

    fn directive(&mut self, name: Range<usize>) -> bool {
        let word = &self.text[name.clone()];
        let blanks = (self.bytes[name.end..].iter())
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        let paren = name.end + blanks;
        let called = self.bytes.get(paren) == Some(&b'(') && !is_at_rule(word.as_bytes());
        let block = match word {
            "verbatim" => Some((Kind::Text, "@endverbatim")),
            "php" if !called => Some((Kind::Php, "@endphp")),
            _ => None,
        };
        if let Some((kind, closer)) = block
            && self.closer(name.end, closer).is_some()
        {
            return self.closed(kind, name.end - self.at, closer);
        }
        let (mut end, mut inner, mut several) = (name.end, name.end..name.end, false);
        if called {
            (inner, end, several) = self.arguments(paren + 1);
        }
        self.push(Kind::Directive, end, inner, name);
        if let Some(piece) = self.pieces.last_mut() {
            piece.several = several;
        }
        true
    }

    /// The arguments that start at `from`, after their `(`: what they hold, where they end past their `)`,
    /// and whether they are more than one.
    fn arguments(&mut self, from: usize) -> (Range<usize>, usize, bool) {
        if self.open < MOST_OPEN {
            let most = self.bytes.len().min(from + MOST_ARGUMENTS);
            let (mut at, mut depth, mut several) = (from, 0_usize, false);
            while at < most {
                match self.bytes[at] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' if depth == 0 => return (from..at, at + 1, several),
                    b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                    b',' if depth == 0 => several = true,
                    quote @ (b'"' | b'\'') => match string_end(&self.bytes[..most], at, quote) {
                        Some(end) => at = end,
                        // Nor have the brackets around it, so that nothing in it is read again.
                        None => break,
                    },
                    _ => {}
                }
                at += 1;
            }
            self.open += 1;
        }
        let end = self.line_end(from);
        (from..end, end, false)
    }

    fn angle(&mut self) -> bool {
        let rest = self.rest();
        if rest.starts_with(b"<?") && !rest.starts_with(b"<?xml") {
            let named = rest
                .get(2..5)
                .is_some_and(|name| name.eq_ignore_ascii_case(b"php"));
            let open = if named {
                5
            } else {
                2 + usize::from(rest.get(2) == Some(&b'='))
            };
            let from = self.at + open;
            // PHP needs no end tag at a file's end.
            let all = self.bytes.len();
            let (inner, end) = (self.closer(from, "?>")).map_or((all, all), |at| (at, at + 2));
            self.push(Kind::Php, end, from..inner, 0..0);
            return true;
        }
        if self.tag.is_none() && rest.starts_with(b"<x-") {
            self.tag = Some(0);
        }
        false
    }

    /// The byte `b` of an `<x-…>`'s start tag, and whether a piece starts at it.
    fn in_tag(&mut self, b: u8) -> bool {
        match (self.tag, b) {
            (Some(0), b'>') => self.tag = None,
            (Some(0), b'"' | b'\'') => self.tag = Some(b),
            (Some(quote), _) if quote == b => self.tag = Some(0),
            (Some(0), b':') => return self.value(),
            _ => {}
        }
        false
    }

    /// The value of the `:name` here, if it is one with a value.
    fn value(&mut self) -> bool {
        let blank = (self.at.checked_sub(1)).is_some_and(|at| self.bytes[at].is_ascii_whitespace());
        let name = (self.bytes[self.at + 1..].iter())
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
            .count();
        let equals = self.at + 1 + name;
        if !blank || name == 0 || self.bytes[self.at + 1] == b':' {
            return false;
        }
        let closer = match self.bytes.get(equals..equals + 2) {
            Some(b"=\"") => "\"",
            Some(b"='") => "'",
            _ => return false,
        };
        self.at = equals + 1;
        self.closed(Kind::Value, 1, closer)
    }
}

/// How long the name of a directive that `text` starts with is: letters, digits and `_`, with at most one
/// `::` in it.
pub(crate) fn name_len(text: &[u8]) -> Option<usize> {
    let word = |text: &[u8]| {
        text.iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count()
    };
    let first = word(text);
    if first == 0 {
        return None;
    }
    let second = text[first..].strip_prefix(b"::").map_or(0, word);
    Some(first + if second > 0 { 2 + second } else { 0 })
}

/// How long the modifiers after an `@name` are, if an `=` follows them: it is an attribute then, as
/// `@click.prevent="…"` or `@update:name="…"`.
pub(crate) fn modifiers(after: &[u8]) -> Option<usize> {
    let more = (after.iter())
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        .count();
    (after.get(more) == Some(&b'=')).then_some(more)
}

/// Whether `name` is an at-rule of CSS that takes a `( … )`.
pub(crate) fn is_at_rule(name: &[u8]) -> bool {
    AT_RULES.iter().any(|rule| rule.as_bytes() == name)
}

/// Where the string opened by the quote at `at` closes, if it does.
fn string_end(bytes: &[u8], at: usize, quote: u8) -> Option<usize> {
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b if b == quote => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    (haystack.windows(needle.len())).position(|window| window == needle)
}

#[cfg(test)]
mod tests;
