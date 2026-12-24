//! The marks inside one line of a reply (ADR 0165, "The look: Markdown"): code spans, `*` and
//! `_` emphasis and links, matched on the line, and the pieces left once they are hidden.
//!
//! Must not depend on: anything but the line's text.
//!
//! - A code span first, then emphasis and links outside of one, and none in an address. What
//!   has no partner on its line stays, as does a `*` that could be a wildcard, a pointer or
//!   arithmetic: one opens only after a space, a bracket, a quotation mark or a letter that is
//!   not ASCII, and before what a word starts with; one closes only after what a word ends
//!   with, and before no ASCII letter or digit.
//! - A `_` is as a `*`, but for names: none inside a word is a mark, of any letters, and one
//!   word between two pairs, as `__init__`, stays.
//! - A link's target is hidden only when the link's text is plain words, which no address can
//!   be written in, the target is a web address with no title and the only address of its
//!   line, and nothing next to the link or after it could read as a target; else it follows
//!   the text in parentheses, or is the text ([`super::signs`]).
//! - Emphasis with a letter no font slants has a style of its own (ADR 0351).
//! - Each kind of mark is matched in one pass over the line: O(line), and a sort of the marks.
//!   Each link's target is kept as read, which `RET` opens ([`link_target`], ADR 0198).

use std::ops::Range;

use oso_core::syntax::is_upright;

use super::Style;
use super::signs::{around_link, plain};

/// The longest run of backticks, and of asterisks or underscores, read as a mark.
const MAX_TICKS: usize = 8;
const MAX_STARS: usize = 3;

/// The target of the link whose words hold byte `at` of `line`, a line of a reply, as it is
/// drawn: the one link the marks read there, never another written in it (ADR 0198).
pub fn link_target(line: &str, at: usize) -> Option<&str> {
    let mut marks = Marks::default();
    marks.read(line, 0, None, true);
    marks.link_at(at).map(|target| &line[target])
}

/// The marks of a line.
#[derive(Default)]
pub(super) struct Marks<'a> {
    line: &'a str,
    from: usize,
    style: Option<Style>,
    /// A link's target may be hidden.
    may_hide: bool,
    /// Every word is drawn, and each mark that nothing else would tell.
    every: bool,
    cuts: Vec<Cut>,
    /// The emphasis opened and not closed: where, how many of its character, and which.
    open: Vec<(usize, usize, u8)>,
    /// Each link read: its words and its target, in the line.
    links: Vec<(Range<usize>, Range<usize>)>,
    /// Where the line's letters no font slants are, in order.
    upright: Vec<usize>,
}

/// How many emphases are open of each length: of asterisks, and of underscores.
type Counts<'a> = (
    &'a mut [usize; MAX_STARS + 1],
    &'a mut [usize; MAX_STARS + 1],
);

/// Bytes of the line not drawn, or drawn as `put`, and the styles that start or end there.
#[derive(Clone, Debug)]
struct Cut {
    range: Range<usize>,
    put: &'static str,
    span: Option<(Span, bool)>,
}

/// How many kinds of [`Span`] there are.
const SPANS: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    Code,
    Strong,
    PlainEmphasis,
    /// With a letter no font slants.
    Emphasis,
    Link,
    Target,
    /// One word between two pairs of underscores, drawn as written.
    Name,
}

/// A stretch of a line drawn: its bytes, what is drawn instead of them if not they, and its
/// style; `name` for a name's, which no parse's emphasis is of.
pub(super) struct Stretch {
    pub(super) range: Range<usize>,
    pub(super) put: Option<&'static str>,
    pub(super) style: Option<Style>,
    pub(super) name: bool,
}

impl<'a> Marks<'a> {
    /// Those of a text whose every word is drawn ([`walk_every`](super::walk_every)).
    pub(super) fn every() -> Self {
        Self {
            every: true,
            ..Self::default()
        }
    }

    /// Whether the line read last is a heading.
    pub(super) fn of_heading(&self) -> bool {
        self.style == Some(Style::Heading)
    }

    /// Reads the marks of `line` from byte `from` on, whose text is of `style` outside any;
    /// `may_hide` unless what is beside the line could read as a link's target.
    pub(super) fn read(
        &mut self,
        line: &'a str,
        from: usize,
        style: Option<Style>,
        may_hide: bool,
    ) {
        (self.line, self.from, self.style, self.may_hide) = (line, from, style, may_hide);
        self.cuts.clear();
        self.open.clear();
        self.links.clear();
        self.upright.clear();
        if !line.is_ascii() {
            let letters = line.char_indices().filter(|(_, c)| is_upright(*c));
            self.upright.extend(letters.map(|(at, _)| at));
        }
        let bytes = line.as_bytes();
        // The runs of backticks of each length with none after them on the line.
        let mut alone = [false; MAX_TICKS + 1];
        let (mut stars, mut underscores) = ([0usize; MAX_STARS + 1], [0usize; MAX_STARS + 1]);
        let mut link = None;
        let mut at = from;
        while at < bytes.len() {
            match bytes[at] {
                b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => at += 2,
                b'`' => at = self.code(at, &mut alone),
                mark @ (b'*' | b'_') => {
                    let len = run(bytes, at);
                    self.emphasis(at, len, (&mut stars, &mut underscores), mark);
                    at += len;
                }
                b'[' => {
                    // An image is drawn as written.
                    link = (at == from || bytes[at - 1] != b'!').then_some(at);
                    at += 1;
                }
                b']' => match link.take().and_then(|open| self.link(open, at)) {
                    Some(end) => at = end,
                    // As written: nor is its target read.
                    None if bytes.get(at + 1) == Some(&b'(') => at = address_end(line, at + 2),
                    None => at += 1,
                },
                b':' if bytes[at..].starts_with(b"://") => at = address_end(line, at),
                _ => at += 1,
            }
        }
        // One of no bytes, where a name starts or ends, goes before one that starts there.
        (self.cuts).sort_unstable_by_key(|cut| (cut.range.start, cut.range.end));
    }

    fn cut(&mut self, range: Range<usize>, put: &'static str, span: Option<(Span, bool)>) {
        self.cuts.push(Cut { range, put, span });
    }

    /// A code span from the backticks at `at`, or none; returns where to read on.
    fn code(&mut self, at: usize, alone: &mut [bool; MAX_TICKS + 1]) -> usize {
        let bytes = self.line.as_bytes();
        let len = run(bytes, at);
        let start = at + len;
        if len > MAX_TICKS || alone[len] {
            return start;
        }
        let mut end = start;
        while end < bytes.len() {
            if bytes[end] != b'`' {
                end += 1;
                continue;
            }
            let found = run(bytes, end);
            if found == len {
                let inside = &self.line[start..end];
                // A space at each end is the span's own: its code may start with a backtick.
                let padded = inside.len() > 2
                    && inside.starts_with(' ')
                    && inside.ends_with(' ')
                    && !inside.trim().is_empty();
                let pad = usize::from(padded);
                self.cut(at..start + pad, "", Some((Span::Code, true)));
                self.cut(end - pad..end + len, "", Some((Span::Code, false)));
                return end + len;
            }
            end += found;
        }
        alone[len] = true;
        start
    }

    /// A run of `len` asterisks or underscores, as `mark` says, at `at`: the end of an emphasis
    /// opened with as many, the start of one, or neither. The counts are of those open.
    fn emphasis(&mut self, at: usize, len: usize, (stars, underscores): Counts<'_>, mark: u8) {
        if len > MAX_STARS {
            return;
        }
        let name = mark == b'_';
        let before = self.line[self.from..at].chars().next_back().unwrap_or(' ');
        let after = self.line[at + len..].chars().next().unwrap_or(' ');
        // What a word starts with; for `**`, what a name in bold may.
        let starts = after.is_ascii_alphanumeric()
            || (!after.is_ascii() && !after.is_whitespace())
            || matches!(after, '`' | '[')
            || (name && after == '*')
            || (!name && len > 1 && after == '_')
            || (len > 1 && matches!(after, '"' | '\'' | '(' | '.' | '-' | '$' | '@' | '#' | '<'));
        let apart = matches!(before, ' ' | '\t' | '(' | '[' | '"' | '\'' | '_' | '*')
            && (name || before != '*');
        let opens = starts
            && (apart || !(before.is_ascii() || name && before.is_alphanumeric()))
            && !(is_quote(before) && is_quote(after));
        // What a word ends with, a stop among them; for `**`, also a name such as C++ or C#.
        let ends = before.is_ascii_alphanumeric()
            || (!before.is_ascii() && !before.is_whitespace())
            || matches!(
                before,
                '`' | ']' | ')' | '.' | ',' | ';' | '!' | '?' | ':' | '%' | '>'
            )
            || (name && before == '*')
            || (!name && len > 1 && before == '_')
            || (len > 1 && (is_quote(before) || matches!(before, '+' | '#')));
        let goes_on = after.is_ascii_alphanumeric()
            || (name && after.is_alphanumeric())
            || matches!(after, '/' | '(' | '[')
            || (is_quote(before) && is_quote(after));
        let closes = ends && !goes_on;
        let open = if name { &*underscores } else { &*stars };
        if closes && open[len] > 0 {
            // What opened since has no partner. Each is taken off once.
            while let Some((start, opened, by)) = self.open.pop() {
                let open = if by == b'_' {
                    &mut *underscores
                } else {
                    &mut *stars
                };
                open[opened] -= 1;
                if (opened, by) == (len, mark) {
                    if name && len == 2 && is_name(&self.line[start + len..at]) {
                        self.cut(start..start, "", Some((Span::Name, true)));
                        self.cut(at + len..at + len, "", Some((Span::Name, false)));
                        return;
                    }
                    let next = self.upright.partition_point(|letter| *letter < start);
                    let upright = self.upright.get(next).is_some_and(|letter| *letter < at);
                    let span = match (len, upright) {
                        (1, false) => Span::PlainEmphasis,
                        (1, true) => Span::Emphasis,
                        _ => Span::Strong,
                    };
                    self.cut(start..start + len, "", Some((span, true)));
                    self.cut(at..at + len, "", Some((span, false)));
                    return;
                }
            }
        }
        if opens {
            self.open.push((at, len, mark));
            let open = if name { underscores } else { stars };
            open[len] += 1;
        }
    }

    /// A link whose text starts past the `[` at `open` and ends at the `]` at `close`; returns
    /// where it ends, `None` for no link.
    fn link(&mut self, open: usize, close: usize) -> Option<usize> {
        let text = &self.line[open + 1..close];
        let rest = self.line[close + 1..].strip_prefix('(')?;
        // No title, no escapes, no parentheses: any other is drawn as written.
        let len =
            rest.find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '\\'))?;
        if !rest[len..].starts_with(')') || len == 0 || text.trim().is_empty() {
            return None;
        }
        let target = close + 2..close + 2 + len;
        let end = target.end + 1;
        self.links.push((open + 1..close, target.clone()));
        // A mark in the text is not drawn, or may not be once its partner is read.
        let marked = (self.cuts.last()).is_some_and(|cut| cut.range.start > open)
            || (self.open.last()).is_some_and(|(at, ..)| *at > open);
        let words = if !self.every && !marked && self.same(text, target.clone()) {
            Span::Target
        } else {
            Span::Link
        };
        self.cut(open..open + 1, "", Some((words, true)));
        if words == Span::Target || self.hides(open, text, target.clone()) {
            self.cut(close..end, "", Some((words, false)));
        } else {
            self.cut(close..close + 2, " (", Some((Span::Link, false)));
            self.cut(target.start..target.start, "", Some((Span::Target, true)));
            self.cut(target.end..target.end, "", Some((Span::Target, false)));
        }
        Some(end)
    }

    /// The target of the link whose words hold byte `at`, as [`Marks::read`] read it.
    pub(super) fn link_at(&self, at: usize) -> Option<Range<usize>> {
        let mut links = self.links.iter();
        links
            .find(|(words, _)| words.contains(&at))
            .map(|(_, target)| target.clone())
    }

    /// Whether a link's `text` is drawn as its `target` is written.
    fn same(&self, text: &str, target: Range<usize>) -> bool {
        text == &self.line[target] && !text.contains(['*', '`', '\\'])
    }

    /// Whether the `text` of a link that starts at `open` may stand for its `target`.
    fn hides(&self, open: usize, text: &str, target: Range<usize>) -> bool {
        let address = &self.line[target.clone()];
        let web = address.starts_with("https://") || address.starts_with("http://");
        self.may_hide
            && !self.every
            && web
            && text.chars().all(plain)
            && self.line.matches("://").nth(1).is_none()
            && !self.line.contains("www.")
            && around_link(&self.line[..open], &self.line[target.end + 1..])
    }

    /// The line's pieces, in order.
    pub(super) fn pieces(&self) -> impl Iterator<Item = Stretch> + use<'_, 'a> {
        let mut at = self.from;
        let mut next = 0;
        let mut depth = [0usize; SPANS];
        let mut pending: Option<Stretch> = None;
        std::iter::from_fn(move || {
            if let Some(put) = pending.take() {
                return Some(put);
            }
            let style = style_of(&depth, self.style);
            let name = depth[Span::Name as usize] > 0;
            let drawn = |range| Stretch {
                range,
                put: None,
                style,
                name,
            };
            let Some(cut) = self.cuts.get(next) else {
                let rest = at..self.line.len();
                at = self.line.len();
                return (!rest.is_empty()).then(|| drawn(rest));
            };
            let piece = at..cut.range.start;
            at = cut.range.end;
            next += 1;
            if !cut.put.is_empty() {
                pending = Some(Stretch {
                    range: cut.range.clone(),
                    put: Some(cut.put),
                    style: self.style,
                    name: false,
                });
            }
            if let Some((span, starts)) = cut.span {
                let deep = &mut depth[span as usize];
                *deep = if starts {
                    *deep + 1
                } else {
                    deep.saturating_sub(1)
                };
                let emphasis = matches!(span, Span::Strong | Span::PlainEmphasis | Span::Emphasis);
                if self.every && emphasis && style_of(&depth, self.style) == style {
                    pending = Some(Stretch {
                        range: cut.range.clone(),
                        put: None,
                        style: Some(Style::Mark),
                        name: false,
                    });
                }
            }
            Some(drawn(piece))
        })
    }
}

/// The style of text inside `depth` spans of each kind, `outside` any.
fn style_of(depth: &[usize; SPANS], outside: Option<Style>) -> Option<Style> {
    let inside = |span: Span| depth[span as usize] > 0;
    if inside(Span::Code) {
        let strong =
            inside(Span::Strong) || matches!(outside, Some(Style::Heading | Style::Strong));
        Some(if strong {
            Style::StrongCode
        } else {
            Style::Code
        })
    } else if inside(Span::Link) {
        Some(Style::Link)
    } else if inside(Span::Target) {
        Some(Style::Target)
    } else if outside.is_some() {
        outside
    } else if inside(Span::Strong) {
        Some(Style::Strong)
    } else if inside(Span::Emphasis) {
        Some(Style::Emphasis)
    } else {
        inside(Span::PlainEmphasis).then_some(Style::PlainEmphasis)
    }
}

/// Where the address, or what is written as a link's target, at byte `at` ends: at a space, a
/// backtick, a `](` or a Japanese stop or bracket.
fn address_end(line: &str, at: usize) -> usize {
    let rest = &line[at..];
    let end = rest.char_indices().find(|(index, c)| {
        c.is_whitespace()
            || matches!(c, '`' | '、' | '。' | '「' | '」' | '（' | '）')
            || rest[*index..].starts_with("](")
    });
    at + end.map_or(rest.len(), |(index, _)| index)
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'')
}

/// How many of the byte at `at` are there in a row.
fn run(bytes: &[u8], at: usize) -> usize {
    bytes[at..].iter().take_while(|b| **b == bytes[at]).count()
}

/// Whether `text`, between two pairs of underscores, is one word, as of `__init__`, a name.
fn is_name(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
