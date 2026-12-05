//! One line of Org painted (ADR 0228, step 3): what its kind gives it, its inline markup from
//! `oso_core::org::inline`'s spans with the markers dim, and its timestamps.
//!
//! Must not depend on: buffers, windows or faces; it sees one line's text and its kind, and
//! runs only on the worker.
//!
//! - Each line is read in one pass for its markup and one for its timestamps; a line is at most
//!   16 KiB, as in every grammar (ADR 0147).

use std::ops::Range;

use oso_core::org::{self, Inline};
use oso_core::syntax::Highlight;

use super::{Kind, Span};
use crate::paint::Capture;

/// How many heading levels have faces of their own: a deeper one takes the level its depth
/// comes to when they repeat, as Org's level faces do.
const LEVELS: usize = 8;

/// The most bytes a timestamp holds after its date and before its closing bracket: a weekday,
/// a time or a range of times, a repeater and a warning.
const MAX_DATE_TAIL: usize = 48;

/// The captures of one line, `line`, starting at `start` in `text`, of `kind`, or plain text.
pub(super) fn paint_line(
    start: usize,
    line: &str,
    kind: Option<Kind>,
    captures: &mut Vec<Capture>,
) {
    let mut add = |range: Range<usize>, class: Highlight| {
        if range.start < range.end {
            captures.push(Capture {
                range: start + range.start..start + range.end,
                layer: 0,
                pattern: 0,
                class,
            });
        }
    };
    let markup = match kind {
        Some(Kind::Heading { level, todo, tags }) => {
            heading(line, level, (todo, tags), &mut add);
            // The title's markup: the stars are none of it.
            inline(line, level.min(line.len()), &mut add);
            false
        }
        Some(Kind::Keyword) => {
            keyword(line, &mut add);
            false
        }
        Some(Kind::Delimiter) => {
            add(0..line.len(), Highlight::OrgMeta);
            false
        }
        Some(Kind::Property) => {
            let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
            let key = line[indent..]
                .find([' ', '\t'])
                .map_or(line.len(), |n| indent + n);
            add(indent..key, Highlight::OrgProperty);
            false
        }
        Some(Kind::ListItem) => {
            list_item(line, &mut add);
            true
        }
        Some(Kind::TableRow) => {
            add(0..line.len(), Highlight::Table);
            true
        }
        Some(Kind::Comment) => {
            add(0..line.len(), Highlight::Comment);
            false
        }
        None if is_rule(line) => {
            add(0..line.len(), Highlight::Markup);
            false
        }
        None => true,
    };
    if markup {
        inline(line, 0, &mut add);
    }
}

/// A heading's stars dim, its title in its level's face, and its TODO keyword and tags, their
/// bytes in the line.
fn heading(
    line: &str,
    level: usize,
    (todo, tags): (Option<Span>, Option<Span>),
    add: &mut impl FnMut(Range<usize>, Highlight),
) {
    add(0..level.min(line.len()), Highlight::OrgMeta);
    let face = u8::try_from((level - 1) % LEVELS + 1).unwrap_or(1);
    add(level..line.len(), Highlight::OrgHeading(face));
    let within = |(start, end): Span| start as usize..end as usize;
    if let Some(todo) = todo.map(within) {
        let class = match line.get(todo.clone()) {
            Some("DONE") => Highlight::Done,
            _ => Highlight::Todo,
        };
        add(todo, class);
    }
    if let Some(tags) = tags.map(within) {
        add(tags, Highlight::Tag);
    }
}

/// A `#+KEY: VALUE` line: dim, but for a title's value.
fn keyword(line: &str, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let key_end = line[indent..]
        .find([' ', '\t'])
        .map_or(line.len(), |n| indent + n);
    let key = &line[indent..key_end];
    if key.eq_ignore_ascii_case("#+title:") {
        add(0..key_end, Highlight::OrgMeta);
        add(key_end..line.len(), Highlight::OrgTitle);
    } else {
        add(0..line.len(), Highlight::OrgMeta);
    }
}

/// A list item's bullet, and its checkbox if it has one.
fn list_item(line: &str, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let bytes = line.as_bytes();
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut end = indent;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    // A number's `.` or `)`, or the bullet itself.
    end += 1;
    let end = end.min(line.len());
    add(indent..end, Highlight::Bullet);
    let rest = line[end..].trim_start_matches([' ', '\t']);
    let at = line.len() - rest.len();
    let checkbox = rest.as_bytes();
    if checkbox.len() >= 3
        && checkbox[0] == b'['
        && matches!(checkbox[1], b' ' | b'X' | b'x' | b'-')
        && checkbox[2] == b']'
        && checkbox.get(3).is_none_or(|&b| b == b' ' || b == b'\t')
    {
        add(at..at + 3, Highlight::Checkbox);
    }
}

/// Whether `line` is a horizontal rule: five dashes or more, and nothing else but blanks
/// before them.
fn is_rule(line: &str) -> bool {
    let rule = line.trim_matches([' ', '\t']);
    rule.len() >= 5 && rule.bytes().all(|b| b == b'-')
}

/// The markup of `line` from `from`: emphasis and code with their markers dim, links with their
/// brackets and a described link's target dim, and timestamps outside code and links.
fn inline(line: &str, from: usize, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let mut add = |range: Range<usize>, class| add(from + range.start..from + range.end, class);
    let line = &line[from..];
    let spans = org::inline(line);
    // Code, verbatim text and links hold no timestamp: their ranges, in the order they start.
    let mut opaque = Vec::new();
    for (range, span) in &spans {
        let class = match span {
            Inline::Strong => Highlight::Strong,
            Inline::Emphasis => Highlight::Emphasis,
            Inline::Underline => Highlight::Underline,
            Inline::Strike => Highlight::Strike,
            Inline::Verbatim => Highlight::Verbatim,
            Inline::Code => Highlight::Code,
            Inline::Link {
                target,
                description,
            } => {
                opaque.push(range.clone());
                if !line[range.clone()].starts_with("[[") {
                    add(range.clone(), Highlight::Link);
                    continue;
                }
                add(range.clone(), Highlight::OrgMeta);
                add(
                    description.clone().unwrap_or(target.clone()),
                    Highlight::Link,
                );
                continue;
            }
        };
        if matches!(span, Inline::Verbatim | Inline::Code) {
            opaque.push(range.clone());
        }
        add(range.clone(), class);
        // A marker is one byte at each end.
        add(range.start..range.start + 1, Highlight::OrgMeta);
        add(range.end - 1..range.end, Highlight::OrgMeta);
    }
    opaque.sort_by_key(|range| range.start);
    let mut next = 0;
    for date in dates(line) {
        while opaque
            .get(next)
            .is_some_and(|range| range.end <= date.start)
        {
            next += 1;
        }
        if opaque.get(next).is_some_and(|range| range.start < date.end) {
            continue;
        }
        add(date, Highlight::Date);
    }
}

/// The timestamps in `line`, in order: `<YYYY-MM-DD>` or `[YYYY-MM-DD]`, with up to
/// [`MAX_DATE_TAIL`] bytes after a blank before the closing bracket, and no other bracket
/// inside. Each `<` or `[` reads a bounded stretch, so a line costs its length.
fn dates(line: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let bytes = line.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            let start = at;
            at += 1;
            let close = match bytes[start] {
                b'<' => b'>',
                b'[' => b']',
                _ => continue,
            };
            if let Some(end) = date_at(bytes, start, close) {
                at = end;
                return Some(start..end);
            }
        }
        None
    })
}

/// The end of a timestamp opened by the bracket at `start` and closed by `close`, if one is
/// there.
fn date_at(bytes: &[u8], start: usize, close: u8) -> Option<usize> {
    let date = bytes.get(start + 1..start + 11)?;
    let digit = |at: usize| date[at].is_ascii_digit();
    let shape = (0..4).all(digit)
        && date[4] == b'-'
        && (5..7).all(digit)
        && date[7] == b'-'
        && (8..10).all(digit);
    if !shape {
        return None;
    }
    let after = start + 11;
    match bytes.get(after) {
        Some(&b) if b == close => return Some(after + 1),
        Some(b' ') => {}
        _ => return None,
    }
    let tail = &bytes[after..bytes.len().min(after + 1 + MAX_DATE_TAIL)];
    for (n, &b) in tail.iter().enumerate() {
        if b == close {
            return Some(after + n + 1);
        }
        // No bracket of either kind inside.
        if matches!(b, b'<' | b'>' | b'[' | b']') {
            return None;
        }
    }
    None
}
