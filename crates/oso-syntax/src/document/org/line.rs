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
use oso_core::syntax::{Highlight, OrgClass, OrgLooks};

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
                class: Some(class),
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

/// The keywords whose value a person reads, as its author's name: it is text, where any other's
/// is a setting (ADR 0351, step 3). A title's has a class of its own.
const READ: [&str; 6] = [
    "subtitle",
    "author",
    "email",
    "date",
    "description",
    "caption",
];

/// A `#+KEY: VALUE` line: dim, but for a value a person reads ([`READ`]) and a title's.
fn keyword(line: &str, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    // The key's name and its colon.
    let name = (line[indent..].strip_prefix("#+")).and_then(|rest| rest.split_once(':'));
    let name = name.map_or("", |(name, _)| name);
    let title = name.eq_ignore_ascii_case("title");
    if !title && !READ.iter().any(|key| name.eq_ignore_ascii_case(key)) {
        add(0..line.len(), Highlight::OrgMeta);
        return;
    }
    let value = indent + "#+".len() + name.len() + ":".len();
    add(0..value, Highlight::OrgMeta);
    if title {
        add(value..line.len(), Highlight::OrgTitle);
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
/// brackets and a described link's target dim, and timestamps outside code and links. Markup
/// inside spans of emphasis takes their looks too, as [`Highlight::OrgNested`]; a span's own
/// markers do not take its look.
fn inline(line: &str, from: usize, add: &mut impl FnMut(Range<usize>, Highlight)) {
    let mut add = |range: Range<usize>, class: OrgClass, around: OrgLooks| {
        let highlight = if around == OrgLooks::default() {
            class.alone()
        } else {
            Highlight::OrgNested { class, around }
        };
        add(from + range.start..from + range.end, highlight);
    };
    let line = &line[from..];
    let spans = org::inline(line);
    // Code, verbatim text and links hold no timestamp: their ranges, in the order they start.
    let mut opaque = Vec::new();
    // The spans of emphasis, in the order they start, each with its look, for the timestamps.
    let mut emphases = Vec::new();
    // The spans of emphasis open where a span starts, the innermost last: they nest.
    let mut open = Around::default();
    for (range, span) in &spans {
        let around = open.at(range);
        let class = match span {
            Inline::Strong => OrgClass::Strong,
            // `paint` gives one that holds a letter no font slants its colour (ADR 0351).
            Inline::Emphasis => OrgClass::PlainEmphasis,
            Inline::Underline => OrgClass::Underline,
            Inline::Strike => OrgClass::Strike,
            Inline::Verbatim => OrgClass::Verbatim,
            Inline::Code => OrgClass::Code,
            Inline::Link {
                target,
                description,
            } => {
                opaque.push(range.clone());
                if !line[range.clone()].starts_with("[[") {
                    add(range.clone(), OrgClass::Link, around);
                    continue;
                }
                add(range.clone(), OrgClass::Meta, around);
                add(
                    description.clone().unwrap_or(target.clone()),
                    OrgClass::Link,
                    around,
                );
                continue;
            }
        };
        if let Some(look) = look(span) {
            emphases.push((range.clone(), look));
            open.push(range.end, look);
        } else {
            opaque.push(range.clone());
        }
        add(range.clone(), class, around);
        // A marker is one byte at each end.
        add(range.start..range.start + 1, OrgClass::Meta, around);
        add(range.end - 1..range.end, OrgClass::Meta, around);
    }
    opaque.sort_by_key(|range| range.start);
    let (mut next, mut next_emphasis) = (0, 0);
    let mut open = Around::default();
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
        while let Some((range, look)) = emphases
            .get(next_emphasis)
            .filter(|(range, _)| range.start <= date.start)
        {
            open.at(range);
            open.push(range.end, *look);
            next_emphasis += 1;
        }
        let around = open.at(&date);
        add(date, OrgClass::Date, around);
    }
}

/// A span of emphasis's look, or none for verbatim text, code and links.
fn look(span: &Inline) -> Option<OrgLooks> {
    let mut look = OrgLooks::default();
    match span {
        Inline::Strong => look.strong = true,
        Inline::Emphasis => look.emphasis = true,
        Inline::Underline => look.underline = true,
        Inline::Strike => look.strike = true,
        Inline::Verbatim | Inline::Code | Inline::Link { .. } => return None,
    }
    Some(look)
}

/// The spans of emphasis open at a point that only goes forward, the innermost last, each as its
/// end and the looks of it and every span under it: as spans nest, each is pushed once and
/// popped once, and the looks around a span are the top's, O(1).
#[derive(Default)]
struct Around(Vec<(usize, OrgLooks)>);

impl Around {
    /// Opens a span that ends at `end`, inside those open.
    fn push(&mut self, end: usize, look: OrgLooks) {
        let under = self
            .0
            .last()
            .map_or(OrgLooks::default(), |&(_, under)| under);
        let looks = OrgLooks {
            strong: look.strong || under.strong,
            emphasis: look.emphasis || under.emphasis,
            underline: look.underline || under.underline,
            strike: look.strike || under.strike,
        };
        self.0.push((end, looks));
    }

    /// The looks of the open spans that hold all of `range`, once those that end by its start
    /// are closed. A span that ends inside `range`, which only a timestamp can cross, is
    /// passed over, and so are those above it.
    fn at(&mut self, range: &Range<usize>) -> OrgLooks {
        while self.0.last().is_some_and(|&(end, _)| end <= range.start) {
            self.0.pop();
        }
        self.0
            .iter()
            .rev()
            .find(|&&(end, _)| end >= range.end)
            .map_or(OrgLooks::default(), |&(_, looks)| looks)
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
