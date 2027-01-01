//! Where the parts of a Vue component are (ADR 0367): its scripts and styles with the language each
//! is in, the HTML around them, and each `{{ }}` in that, for highlighting and the commands to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads text.
//!
//! - A script, a style and a template start and end at a tag at a line's start ([`tag_at`]), as
//!   components are written. A script or a style may also end on the line it starts on
//!   ([`ends_on_its_line`]): `<script src="./a.ts" />`. All else is HTML, blocks of other names too.
//! - A template in another language than HTML, as Pug, is read by nothing.
//! - `{{` counts in text alone, not in a tag or a comment, and ends at the first `}}`, in a string
//!   too, as Vue has it. With another `{{` or the template's end before that, it is being typed, and
//!   ends with its line. `v-pre` is not looked at.
//! - A pass costs what the text's length does: nothing is read more than a few times.

use std::ops::Range;

/// The bytes after a `<` that tell a part's tag: `/template` and what ends the name.
pub(crate) const NAME_MAX: usize = 10;

/// How much of a tag's line is looked at for the part's end.
pub(crate) const MOST_LINE: usize = 1 << 10;

/// The most `{{ }}` told apart: each costs the parse of the HTML around it a little for every
/// token. What follows them is left to HTML.
pub const MOST_HOLES: usize = 1_000;

/// The most tags of parts told apart, as each part costs a parse as a `{{ }}` does. What follows
/// them stays in the last one's part.
pub const MOST_TAGS: usize = 1_000;

/// The parts of a component that have a tag of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Script,
    Style,
    Template,
}

/// What a part is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Html,
    JavaScript,
    TypeScript,
    Tsx,
    /// CSS, and Less and `PostCSS`, which are read as it.
    Css,
    Scss,
    /// A language oso does not read, as Pug or Stylus.
    Other,
}

/// A component's parts, each list in order and apart, and none meets another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Text and what it is in. HTML is cut at each of `holes` and `tags`.
    pub texts: Vec<(Range<usize>, Code)>,
    /// The start and end tags of scripts, styles and templates in another language than HTML.
    pub tags: Vec<Range<usize>>,
    /// Each `{{ }}`, with its braces.
    pub holes: Vec<Range<usize>>,
}

/// The tag of a part that `after` goes on with after a `<` at a line's start, and whether it is an
/// end tag. The first [`NAME_MAX`] bytes tell.
#[must_use]
pub fn tag_at(after: &[u8]) -> Option<(Block, bool)> {
    let (ends, name) = match after.strip_prefix(b"/") {
        Some(name) => (true, name),
        None => (false, after),
    };
    let blocks: [(&[u8], Block); 3] = [
        (b"script", Block::Script),
        (b"style", Block::Style),
        (b"template", Block::Template),
    ];
    let (_, block) = blocks.into_iter().find(|(tag, _)| {
        name.strip_prefix(*tag).is_some_and(|rest| {
            rest.first()
                .is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
        })
    })?;
    Some((block, ends))
}

/// Where the part ends whose start tag starts `line`, if it ends on that line: at the tag's own end
/// if it closes itself, or at its end tag.
#[must_use]
pub fn ends_on_its_line(line: &[u8]) -> Option<usize> {
    let line = &line[..line.len().min(MOST_LINE)];
    let line = &line[..find(line, b"\n").unwrap_or(line.len())];
    let (block, _) = tag_at(line.strip_prefix(b"<")?)?;
    let end = tag_end(line)?;
    if line[..end].ends_with(b"/>") {
        return Some(end);
    }
    let name = match block {
        Block::Script => &b"</script"[..],
        Block::Style => b"</style",
        Block::Template => b"</template",
    };
    Some(end + find(&line[end..], name)?)
}

/// Whether `text`, which starts with a part's start tag, starts with a style's in SCSS. No more than [`MOST_LINE`] bytes
/// tell.
#[must_use]
pub fn starts_scss(text: &str) -> bool {
    let bytes = &text.as_bytes()[..text.len().min(MOST_LINE)];
    let style = (bytes.strip_prefix(b"<")).and_then(tag_at) == Some((Block::Style, false));
    // As [`read`] has it: one with no end is its line.
    let whole = &bytes[..tags(bytes).nth(1).map_or(bytes.len(), |(next, ..)| next)];
    let end = tag_end(whole).or_else(|| find(whole, b"\n"));
    let tag = text.get(..end.unwrap_or(whole.len()));
    style && tag.is_some_and(|tag| code_of(Block::Style, tag) == Code::Scss)
}

/// The names and values of the attributes of `tag`, a start tag, in order; a value is without its
/// quotes, and there is none without an `=`.
pub fn attributes(tag: &str) -> impl Iterator<Item = (Range<usize>, Option<Range<usize>>)> + '_ {
    let bytes = tag.as_bytes();
    let from = move |at: usize, stops: fn(u8) -> bool| {
        bytes[at..]
            .iter()
            .position(|&b| stops(b))
            .map_or(bytes.len(), |found| at + found)
    };
    let mut at = from(0, |b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'));
    std::iter::from_fn(move || {
        let start = from(at, |b| {
            !(b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))
        });
        if start == bytes.len() {
            return None;
        }
        // A name of one byte at least, so that a stray `=` is passed.
        let name = start..from(start + 1, |b| {
            b.is_ascii_whitespace() || matches!(b, b'=' | b'>' | b'/')
        });
        let equals = from(name.end, |b| !b.is_ascii_whitespace());
        at = name.end;
        if bytes.get(equals) != Some(&b'=') {
            return Some((name, None));
        }
        let first = from(equals + 1, |b| !b.is_ascii_whitespace());
        let value = match bytes.get(first) {
            Some(&quote @ (b'"' | b'\'')) => {
                let end = find(&bytes[first + 1..], &[quote]);
                let end = end.map_or(bytes.len(), |found| first + 1 + found);
                at = (end + 1).min(bytes.len());
                first + 1..end
            }
            _ => {
                at = from(first, |b| b.is_ascii_whitespace() || b == b'>');
                first..at
            }
        };
        Some((name, Some(value)))
    })
}

/// The parts of `text`, a component.
#[must_use]
pub fn read(text: &str) -> Parts {
    let bytes = text.as_bytes();
    let mut parts = Parts::default();
    let mut tags = tags(bytes).take(MOST_TAGS).peekable();
    // Whether the text at hand is a template's in another language.
    let mut other = false;
    parts.html(
        bytes,
        0..tags.peek().map_or(bytes.len(), |(start, ..)| *start),
    );
    while let Some((start, block, ends)) = tags.next() {
        let next = tags.peek().map_or(bytes.len(), |(start, ..)| *start);
        let whole = &bytes[start..next];
        // One with no end is being typed, and is its line.
        let end = tag_end(whole).or_else(|| find(whole, b"\n"));
        let end = start + end.unwrap_or(whole.len());
        let code = match (block, ends) {
            (Block::Template, true) if !other => Code::Html,
            (_, true) => {
                other = false;
                parts.tags.push(start..end);
                parts.html(bytes, end..next);
                continue;
            }
            _ => code_of(block, &text[start..end]),
        };
        if code == Code::Html {
            parts.html(bytes, start..next);
            continue;
        }
        parts.tags.push(start..end);
        match ends_on_its_line(whole) {
            Some(close) => {
                let close = start + close;
                parts.push(end..close, code);
                let after = tag_end(&bytes[close..next])
                    .filter(|_| close > end || bytes[close..].starts_with(b"</"));
                let after = close + after.unwrap_or(0);
                if after > close {
                    parts.tags.push(close..after);
                }
                parts.html(bytes, after..next);
            }
            None => {
                other = code == Code::Other && block == Block::Template;
                parts.push(end..next, code);
            }
        }
    }
    parts
}

impl Parts {
    /// Adds `range` as text in `code`, joined to the last if that is the same and ends there.
    fn push(&mut self, range: Range<usize>, code: Code) {
        match self.texts.last_mut() {
            Some((last, same)) if *same == code && last.end == range.start => last.end = range.end,
            _ if range.is_empty() => {}
            _ => self.texts.push((range, code)),
        }
    }

    /// Adds `range` as HTML, less each `{{ }}` in its text.
    fn html(&mut self, bytes: &[u8], range: Range<usize>) {
        let (mut from, mut at) = (range.start, range.start);
        while at < range.end && self.holes.len() < MOST_HOLES {
            let rest = &bytes[at..range.end];
            let Some(found) = rest.iter().position(|b| matches!(b, b'<' | b'{')) else {
                break;
            };
            let rest = &rest[found..];
            at += found;
            if rest.starts_with(b"{{") {
                let end = at + hole_end(rest);
                self.push(from..at, Code::Html);
                self.holes.push(at..end);
                (from, at) = (end, end);
            } else if rest.starts_with(b"<!--") {
                at += find(rest, b"-->").map_or(rest.len(), |end| end + 3);
            } else if matches!(rest, [b'<', b'a'..=b'z' | b'A'..=b'Z' | b'/', ..]) {
                at += tag_end(rest).unwrap_or(rest.len());
            } else {
                at += 1;
            }
        }
        self.push(from..range.end, Code::Html);
    }
}

/// Where the `{{` that `rest` starts with ends.
fn hole_end(rest: &[u8]) -> usize {
    let mut pairs =
        (2..rest.len()).filter(|&at| matches!(rest.get(at..at + 2), Some(b"{{" | b"}}")));
    match pairs.next() {
        Some(at) if rest[at] == b'}' => at + 2,
        _ => find(rest, b"\n").unwrap_or(rest.len()),
    }
}

/// The parts' tags in `bytes`, each at a line's start: where, whose, and whether it is an end tag.
fn tags(bytes: &[u8]) -> impl Iterator<Item = (usize, Block, bool)> + '_ {
    let starts = bytes.iter().enumerate().filter(|&(_, &b)| b == b'<');
    starts.filter_map(|(at, _)| {
        if at > 0 && bytes[at - 1] != b'\n' {
            return None;
        }
        let (block, ends) = tag_at(&bytes[at + 1..])?;
        Some((at, block, ends))
    })
}

/// Where the tag that `rest` starts with ends, past its `>`, which counts outside quotes.
fn tag_end(rest: &[u8]) -> Option<usize> {
    let mut quote = None;
    let end = rest.iter().position(|&b| {
        match quote {
            Some(open) if b == open => quote = None,
            Some(_) => {}
            None if matches!(b, b'"' | b'\'') => quote = Some(b),
            None => return b == b'>',
        }
        false
    })?;
    Some(end + 1)
}

/// What the text after `tag`, `block`'s start tag, is in, as its `lang` says.
fn code_of(block: Block, tag: &str) -> Code {
    let lang = attributes(tag)
        .find(|(name, _)| &tag[name.clone()] == "lang")
        .and_then(|(_, value)| value)
        .map_or("", |value| &tag[value]);
    match (block, lang) {
        (Block::Template, "" | "html") => Code::Html,
        (Block::Script, "" | "js" | "jsx" | "javascript") => Code::JavaScript,
        (Block::Script, "ts" | "typescript") => Code::TypeScript,
        (Block::Script, "tsx") => Code::Tsx,
        (Block::Style, "" | "css" | "less" | "postcss") => Code::Css,
        (Block::Style, "scss") => Code::Scss,
        _ => Code::Other,
    }
}

/// Where `what` first is in `bytes`.
fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    let first = *what.first()?;
    let mut at = 0;
    loop {
        at += bytes[at..].iter().position(|&b| b == first)?;
        if bytes[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
}

#[cfg(test)]
mod tests;
