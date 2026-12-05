//! A line's inline markup, for [`inline`]: emphasis, verbatim and code between their markers,
//! and links, written from Org's syntax document and its emphasis rules.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! The line is read left to right once. Where a marker may open a span, the first marker of
//! the same kind after it that may close one is found by a cursor of that kind, which only
//! moves forward, so a line costs its length times the few kinds of markers and brackets.

use std::ops::Range;

/// What a span of a line's inline markup is. Each span's range takes in its markers, or its
/// brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// `*bold*`.
    Strong,
    /// `/italic/`.
    Emphasis,
    /// `_underlined_`.
    Underline,
    /// `+struck through+`.
    Strike,
    /// `=verbatim=`, whose text holds no markup.
    Verbatim,
    /// `~code~`, whose text holds no markup.
    Code,
    /// `[[target]]`, `[[target][description]]`, or a plain `http://` or `https://` address,
    /// which is its own target. The ranges are bytes in the line.
    Link {
        /// What it links to.
        target: Range<usize>,
        /// The text shown for it, if it has one.
        description: Option<Range<usize>>,
    },
}

/// The spans of inline markup in `line`, one line's text, in the order they start: emphasis,
/// verbatim, code and links. Spans of emphasis may hold other spans; verbatim, code and links
/// hold none. Ranges are bytes in `line`. The spans can be many for a long line, one every few
/// bytes, so a caller gives a line it shows, which highlighting bounds (ADR 0147).
pub fn inline(line: &str) -> Vec<(Range<usize>, Inline)> {
    spans(line).0
}

const MARKERS: [u8; 6] = [b'*', b'/', b'_', b'+', b'=', b'~'];

fn kind(marker: u8) -> Inline {
    match marker {
        b'*' => Inline::Strong,
        b'/' => Inline::Emphasis,
        b'_' => Inline::Underline,
        b'+' => Inline::Strike,
        b'=' => Inline::Verbatim,
        _ => Inline::Code,
    }
}

/// The character before `at`, a character boundary.
fn before(line: &str, at: usize) -> Option<char> {
    line.get(..at).and_then(|start| start.chars().next_back())
}

/// The character at `at`, a character boundary.
fn at_char(line: &str, at: usize) -> Option<char> {
    line.get(at..).and_then(|rest| rest.chars().next())
}

/// What may come before an opening marker: Org's `org-emphasis-regexp-components`' first part.
fn may_precede(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '(' | '\'' | '"' | '{')
}

/// What may come after a closing marker.
fn may_follow(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '.' | ',' | ':' | '!' | '?' | ';' | '\'' | '"' | ')' | '}' | '[' | '\\'
        )
}

fn opens(line: &str, at: usize) -> bool {
    before(line, at).is_none_or(may_precede)
        && at_char(line, at + 1).is_some_and(|c| !c.is_whitespace())
}

fn closes(line: &str, at: usize) -> bool {
    before(line, at).is_some_and(|c| !c.is_whitespace())
        && at_char(line, at + 1).is_none_or(may_follow)
}

/// The first position from a point, asked for points that never go back, where a test holds.
struct Cursor {
    /// The last found, or `None` once no more is.
    found: Option<usize>,
    /// Where the search goes on from.
    from: usize,
    exhausted: bool,
}

impl Cursor {
    const fn new() -> Self {
        Self {
            found: None,
            from: 0,
            exhausted: false,
        }
    }

    fn first(
        &mut self,
        at: usize,
        len: usize,
        work: &mut usize,
        test: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if let Some(found) = self.found
            && found >= at
        {
            return Some(found);
        }
        if self.exhausted {
            return None;
        }
        let mut position = self.from.max(at);
        while position < len {
            *work += 1;
            if test(position) {
                self.found = Some(position);
                self.from = position + 1;
                return Some(position);
            }
            position += 1;
        }
        self.exhausted = true;
        self.found = None;
        None
    }
}

/// The spans, and the work done for the tests: bytes looked at.
pub(super) fn spans(line: &str) -> (Vec<(Range<usize>, Inline)>, usize) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut work = 0;
    let mut spans = Vec::new();
    let mut closers = [const { Cursor::new() }; MARKERS.len()];
    let mut close_bracket = Cursor::new();
    let mut open_bracket = Cursor::new();
    let mut double_close = Cursor::new();
    // The closing markers of the spans of emphasis open, innermost last.
    let mut open: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < len {
        work += 1;
        if let Some(&end) = open.last()
            && at >= end
        {
            open.pop();
            if at == end {
                at += 1;
            }
            continue;
        }
        let limit = open.last().copied().unwrap_or(len);
        let byte = bytes[at];
        if byte == b'[' && bytes.get(at + 1) == Some(&b'[') {
            let link = bracket_link(
                bytes,
                at,
                &mut work,
                [&mut close_bracket, &mut open_bracket, &mut double_close],
            );
            if let Some((end, link)) = link
                && end <= limit
            {
                spans.push((at..end, link));
                at = end;
                continue;
            }
        } else if byte == b'h'
            && before(line, at).is_none_or(|c| !c.is_alphanumeric())
            && let Some(end) = plain_link(line, at, limit, &mut work)
        {
            spans.push((
                at..end,
                Inline::Link {
                    target: at..end,
                    description: None,
                },
            ));
            at = end;
            continue;
        } else if let Some(index) = MARKERS.iter().position(|&m| m == byte)
            && opens(line, at)
            && let Some(close) = closers[index].first(at + 2, len, &mut work, |p| {
                bytes[p] == byte && closes(line, p)
            })
            && close < limit
        {
            let kind = kind(byte);
            let literal = matches!(kind, Inline::Verbatim | Inline::Code);
            spans.push((at..close + 1, kind));
            if literal {
                at = close + 1;
            } else {
                open.push(close);
                at += 1;
            }
            continue;
        }
        at += 1;
    }
    (spans, work)
}

/// `[[target]]` or `[[target][description]]` at `at`: its end and its link. The target holds no
/// bracket; the description runs to the first `]]`.
fn bracket_link(
    bytes: &[u8],
    at: usize,
    work: &mut usize,
    [close, open, double]: [&mut Cursor; 3],
) -> Option<(usize, Inline)> {
    let len = bytes.len();
    let target_start = at + 2;
    let target_end = close.first(target_start, len, work, |p| bytes[p] == b']')?;
    let bracket = open.first(target_start, len, work, |p| bytes[p] == b'[');
    if target_end == target_start || bracket.is_some_and(|b| b < target_end) {
        return None;
    }
    let target = target_start..target_end;
    match bytes.get(target_end + 1) {
        Some(b']') => Some((
            target_end + 2,
            Inline::Link {
                target,
                description: None,
            },
        )),
        Some(b'[') => {
            let start = target_end + 2;
            let end = double.first(start, len, work, |p| {
                bytes[p] == b']' && bytes.get(p + 1) == Some(&b']')
            })?;
            (end > start).then_some((
                end + 2,
                Inline::Link {
                    target,
                    description: Some(start..end),
                },
            ))
        }
        _ => None,
    }
}

/// A plain `http://` or `https://` address at `at`, ending before `limit`: its end. It runs to
/// white space or a bracket, less the punctuation that ends a sentence.
fn plain_link(line: &str, at: usize, limit: usize, work: &mut usize) -> Option<usize> {
    let rest = &line.as_bytes()[at..limit];
    let scheme = if rest.starts_with(b"https://") {
        8
    } else if rest.starts_with(b"http://") {
        7
    } else {
        return None;
    };
    let mut end = scheme;
    while let Some(&byte) = rest.get(end) {
        *work += 1;
        if byte.is_ascii_whitespace()
            || matches!(byte, b'<' | b'>' | b'[' | b']' | b'(' | b')' | b'"')
        {
            break;
        }
        end += 1;
    }
    while end > scheme
        && matches!(
            rest[end - 1],
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\''
        )
    {
        end -= 1;
    }
    // Back to a character boundary, should the limit fall inside a character.
    while !line.is_char_boundary(at + end) {
        end -= 1;
    }
    (end > scheme).then_some(at + end)
}
