//! What Org hides of its lines' markup (ADR 0244, 2), as Org with `org-hide-emphasis-markers`
//! and `org-link-descriptive`, and org-modern's keywords, show them; found from Org's syntax
//! and what Emacs was seen to show, nothing of either copied (ADR 0020).
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`. The caller says which lines are in
//! a block whose lines are its text.
//!
//! - Emphasis, verbatim and code hide their markers, a span inside another too
//!   ([`super::inline`]); a link in brackets hides its brackets, and its target if it has a
//!   description. Plain addresses show as typed. Inside verbatim and code, emphasis hides too,
//!   as Emacs finds it anew after each opening marker, but links do not.
//! - Where: headings' titles, paragraphs, items, table rows (a span holding a cell's bar
//!   excepted), property lines and the blocks Org reads as Org; in a comment line, links only;
//!   the values of the keywords Org shows as a document's title, author, date and email. Not in
//!   src, example or export blocks, fixed-width lines, other keywords, table rules, or the
//!   lines that open and close blocks and drawers.
//! - A span may go on to the next line, once, between lines of text or items, as Org's
//!   emphasis may hold one line break: the lines are read in order, each from where the span
//!   that came from the line before ended.
//! - With org-modern's keywords, a keyword line's `#+`.
//! - A line longer than [`LINE_LIMIT`] hides nothing, and no span goes past it.
//! - The link at a place, for the echo area to say its target ([`link_target_at`]): where its
//!   line's links hide, whether they do or not.

use std::ops::Range;

use super::line::{Shape, shape};
use super::markup::{Inline, inline};

/// The longest line read for what it hides, as for glyphs (ADR 0240): a longer line shows as
/// typed.
pub(crate) const LINE_LIMIT: usize = 16 * 1024;

/// The keywords whose values Org shows as text, markup hidden: a document's title and the
/// like, ignoring case.
const INFO: [&str; 5] = ["title", "subtitle", "author", "date", "email"];

/// What Org hides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hiding {
    /// Emphasis's markers, as `org-hide-emphasis-markers`.
    pub(crate) emphasis: bool,
    /// Links' brackets and described links' targets, as `org-link-descriptive`.
    pub(crate) links: bool,
    /// Keyword lines' `#+`, as org-modern's `org-modern-keyword`.
    pub(crate) keywords: bool,
}

impl Hiding {
    /// Whether it hides anything.
    pub(crate) fn any(self) -> bool {
        self.emphasis || self.links || self.keywords
    }
}

/// One line as the finder reads it: its text without its line break, and whether it is in a
/// block whose lines are its text (src, example, export), which a heading never is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line<'a> {
    pub(crate) text: &'a str,
    pub(crate) protected: bool,
}

/// How a line is read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Class {
    /// For nothing.
    None,
    /// For its links only: a comment.
    Links,
    /// A keyword: its `#+` at `hash`, and the value read as text from `value` if the keyword
    /// shows one.
    Keyword { hash: usize, value: Option<usize> },
    /// As text from `from`: in a table row if `table`; and whether a span may go on to the next
    /// line, or come in from the line before, if `joins`.
    Text {
        from: usize,
        table: bool,
        joins: bool,
    },
}

fn class(line: Line<'_>) -> Class {
    let text = line.text;
    if text.len() > LINE_LIMIT {
        return Class::None;
    }
    let shape = shape(text);
    if line.protected && !matches!(shape, Shape::Heading { .. }) {
        return Class::None;
    }
    let rest = text.trim_start_matches([' ', '\t']);
    let indent = text.len() - rest.len();
    match shape {
        Shape::Heading { level, .. } => Class::Text {
            from: level + 1,
            table: false,
            joins: false,
        },
        Shape::BlockBegin { .. }
        | Shape::BlockEnd { .. }
        | Shape::DrawerBegin { .. }
        | Shape::DrawerEnd => Class::None,
        Shape::Keyword => {
            let colon = rest.find(':').map_or(rest.len(), |at| at);
            let key = &rest[2..colon];
            let value = INFO
                .iter()
                .any(|info| key.eq_ignore_ascii_case(info))
                .then_some(indent + colon + 1);
            Class::Keyword {
                hash: indent,
                value,
            }
        }
        Shape::Comment => Class::Links,
        Shape::TableRow if rest.starts_with("|-") => Class::None,
        Shape::TableRow => Class::Text {
            from: 0,
            table: true,
            joins: false,
        },
        Shape::ListItem | Shape::Text => {
            let bytes = rest.as_bytes();
            if bytes.first() == Some(&b':') && matches!(bytes.get(1), None | Some(b' ')) {
                // A fixed-width line.
                return Class::None;
            }
            Class::Text {
                from: 0,
                table: false,
                joins: !rest.is_empty() && bytes[0] != b':',
            }
        }
    }
}

/// Whether a span may come into `line` from the line before, or go on from it to the next:
/// for the caller to find where a run of lines that hold each other's spans starts.
pub(crate) fn joins(line: Line<'_>) -> bool {
    matches!(class(line), Class::Text { joins: true, .. })
}

/// What `lines`, consecutive lines read from the first, hide under `hiding`: each line's
/// ranges, bytes in its text, in order and apart. The first line is read from its start, as if
/// no span came in from the line before it. O(the lines' length).
pub(crate) fn conceals(lines: &[Line<'_>], hiding: Hiding) -> Vec<Vec<Range<usize>>> {
    let mut out: Vec<Vec<Range<usize>>> = vec![Vec::new(); lines.len()];
    if !hiding.any() {
        return out;
    }
    let classes: Vec<Class> = lines.iter().map(|&line| class(line)).collect();
    // Where the line's own spans start: past the span that came in from the line before.
    let mut start = 0;
    for (index, line) in lines.iter().enumerate() {
        let from = std::mem::take(&mut start);
        let text = line.text;
        match classes[index] {
            Class::None => {}
            Class::Links => {
                if hiding.links {
                    for (range, kind) in inline(text) {
                        link_brackets(text, &range, &kind, &mut out[index]);
                    }
                }
            }
            Class::Keyword { hash, value } => {
                if hiding.keywords {
                    out[index].push(hash..hash + 2);
                }
                if let Some(value) = value {
                    let found = spans(&text[value..], hiding, false);
                    out[index].extend(found.into_iter().map(|r| r.start + value..r.end + value));
                }
            }
            Class::Text {
                from: own,
                table,
                joins,
            } => {
                let from = from.max(own).min(text.len());
                let next = lines.get(index + 1).filter(|_| {
                    joins && matches!(classes[index + 1], Class::Text { joins: true, .. })
                });
                let Some(next) = next else {
                    let found = spans(&text[from..], hiding, table);
                    out[index].extend(found.into_iter().map(|r| r.start + from..r.end + from));
                    continue;
                };
                // The line and the next as one, for a span that goes on into it.
                let part = text.len() - from;
                let window = format!("{}\n{}", &text[from..], next.text);
                let (here, there, end) = window_spans(&window, part, hiding);
                out[index].extend(here.into_iter().map(|r| r.start + from..r.end + from));
                out[index + 1].extend(there);
                start = end;
            }
        }
    }
    for line in &mut out {
        line.sort_by_key(|range| range.start);
        line.dedup();
    }
    out
}

/// The target of the link at byte `at` of `line`, where Org reads the line's links: in what it
/// reads as text, in a comment, or in the value of a keyword it shows as text; none in verbatim
/// or code, as a link there is none. Its range in the line's text. O(the line).
pub(crate) fn link_target_at(line: Line<'_>, at: usize) -> Option<Range<usize>> {
    let from = match class(line) {
        Class::None => return None,
        Class::Links => 0,
        Class::Keyword { value, .. } => value?,
        Class::Text { from, .. } => from.min(line.text.len()),
    };
    inline(&line.text[from..])
        .into_iter()
        .find_map(|(range, kind)| match kind {
            Inline::Link { target, .. } if range.start + from <= at && at < range.end + from => {
                Some(target.start + from..target.end + from)
            }
            _ => None,
        })
}

/// The ranges `text`, a line or what is left of one, hides; spans holding a bar left out in a
/// table row.
fn spans(text: &str, hiding: Hiding, table: bool) -> Vec<Range<usize>> {
    let mut hidden = Vec::new();
    for (range, kind) in inline(text) {
        if table && is_emphasis(&kind) && text[range.clone()].contains('|') {
            continue;
        }
        hide(text, &range, &kind, hiding, &mut hidden);
    }
    hidden
}

/// For `window`, a line from where its spans start, a line break at `part`, and the next line:
/// what the line hides, what the next one hides of the spans that came from the line, and where
/// in the next line those end, for its own spans to start from.
fn window_spans(
    window: &str,
    part: usize,
    hiding: Hiding,
) -> (Vec<Range<usize>>, Vec<Range<usize>>, usize) {
    let found = inline(window);
    // Where the outermost span that goes past the line break ends.
    let crossing = found
        .iter()
        .filter(|(range, kind)| range.start < part && range.end > part && is_emphasis(kind))
        .map(|(range, _)| range.end)
        .max()
        .unwrap_or(0);
    let (mut here, mut there) = (Vec::new(), Vec::new());
    for (range, kind) in found {
        let from_line = range.start < part;
        // A link across the line break shows as typed: no line takes it.
        if from_line && range.end > part && !is_emphasis(&kind) {
            continue;
        }
        // A span on the next line inside the one that came from the line.
        let inside = range.start > part && range.end <= crossing;
        if !from_line && !inside {
            continue;
        }
        let mut hidden = Vec::new();
        hide(window, &range, &kind, hiding, &mut hidden);
        for range in hidden {
            // Each piece on its side of the line break.
            if range.start < part {
                here.push(range.start..range.end.min(part));
            }
            if range.end > part + 1 {
                there.push(range.start.max(part + 1) - part - 1..range.end - part - 1);
            }
        }
    }
    (here, there, crossing.saturating_sub(part + 1))
}

fn is_emphasis(kind: &Inline) -> bool {
    !matches!(kind, Inline::Link { .. })
}

/// What a span hides under `hiding`. Inside verbatim and code, emphasis's markers hide too,
/// as Emacs's emphasis is found anew after each opening marker; links there show as typed.
fn hide(
    text: &str,
    range: &Range<usize>,
    kind: &Inline,
    hiding: Hiding,
    out: &mut Vec<Range<usize>>,
) {
    if !is_emphasis(kind) {
        if hiding.links {
            link_brackets(text, range, kind, out);
        }
        return;
    }
    if !hiding.emphasis {
        return;
    }
    out.push(range.start..range.start + 1);
    out.push(range.end - 1..range.end);
    if matches!(kind, Inline::Verbatim | Inline::Code) {
        // From the opening marker, which opens nothing inside, so that what follows it reads
        // as after it.
        let inner = &text[range.start..range.end - 1];
        let emphasis = Hiding {
            links: false,
            ..hiding
        };
        for (span, kind) in inline(inner) {
            if span.start > 0 {
                let span = range.start + span.start..range.start + span.end;
                hide(text, &span, &kind, emphasis, out);
            }
        }
    }
}

/// A link's brackets, and its target if it has a description; nothing of a plain address.
fn link_brackets(text: &str, range: &Range<usize>, kind: &Inline, out: &mut Vec<Range<usize>>) {
    let Inline::Link { description, .. } = kind else {
        return;
    };
    if text.as_bytes()[range.start] != b'[' {
        return;
    }
    match description {
        Some(description) => {
            out.push(range.start..description.start);
            out.push(description.end..range.end);
        }
        None => {
            out.push(range.start..range.start + 2);
            out.push(range.end - 2..range.end);
        }
    }
}

#[cfg(test)]
mod tests;
