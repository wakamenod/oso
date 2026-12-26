//! A reply's Markdown highlights on its row (ADR 0165, part 2g; ADR 0111): which replies are
//! highlighted, and the runs a highlighted reply's text gives over its row as drawn.
//!
//! Must not depend on: the syntax threads, the editor or the theme; the host parses the text
//! and puts the runs in the buffer.
//!
//! - A reply is highlighted only once it is whole: its block closed, by its message or by the
//!   end of its turn, and its text at most [`MAX_REPLY`] bytes. A reply that streams has
//!   the faces it is drawn with.
//! - Its row draws each line as `shown` says, after its indent, an empty line's without its
//!   spaces at the end, and its gap's blank line before them, as `render` does; the projection
//!   walks the same lines. What Markdown's hidden marks are around keeps
//!   the face `shown` gives it. A fence's code takes its language's highlights, or code's face
//!   when its language gave it none; what is drawn as written takes the parse's, a `_` emphasis
//!   or the code of a table that stays so among it. The break of a line of a fence's code is in
//!   code's face, for the band behind it (ADR 0351), and any other has none. O(runs + lines).
//! - What `RET` opens keeps the mark `render` gives it, found by `marks` as there (ADR 0207),
//!   over the parse's runs.
//! - Past [`MAX_RUNS`] runs the reply stays as drawn, which bounds what the UI thread puts in.

use oso_core::syntax::{Highlight, Highlights};

use super::marks::Marker;
use super::render::{Face, break_face, reply_lines};
use super::rows::{Kind, Row};
use super::shown::{LineStart, Piece, Style};

/// The longest reply highlighted, in bytes (the author's choice): a longer one stays plain.
pub const MAX_REPLY: usize = 64 << 10;

/// The most runs a reply's highlights may put on its row: past it, the reply
/// stays as drawn.
pub const MAX_RUNS: usize = 64 << 10;

/// The text of `row` to highlight: a reply whose block closed, of at most [`MAX_REPLY`] bytes,
/// not cut short. `None` for any other row.
pub fn highlightable(row: &Row) -> Option<&str> {
    // In a folded turn, it shows nothing (ADR 0200).
    if row.hidden {
        return None;
    }
    match &row.kind {
        Kind::Reply {
            text,
            streaming: false,
            cut: false,
        } if text.len() <= MAX_REPLY => Some(text),
        _ => None,
    }
}

/// A run: a length in bytes and what those bytes are.
type Run = (usize, Option<Highlight>);

/// The runs over `row` as `render` draws it for a window `width` cells wide, with `highlights` over its text for its code and
/// for what is drawn as written: each line's mark in its own face, then the line's runs. `None`
/// when `row` is not one [`highlightable`] gives, when `highlights` do not cover its text, or
/// past [`MAX_RUNS`].
pub fn project(row: &Row, highlights: &Highlights, width: usize) -> Option<Vec<Run>> {
    project_marked(row, highlights, width, Marker::default())
}

/// [`project`], with what `marker` marks.
pub fn project_marked(
    row: &Row,
    highlights: &Highlights,
    width: usize,
    marker: Marker,
) -> Option<Vec<Run>> {
    let text = highlightable(row)?;
    if highlights.len() != text.len() {
        return None;
    }
    let runs = lay(row, text, false, width, Some(highlights), MAX_RUNS, marker);
    (runs.len() <= MAX_RUNS).then_some(runs)
}

/// The runs of a reply's row with no language's highlights, as `render` draws it for a window
/// `width` cells wide, with no text rendered: what a reply's faces are laid again with once highlighting is back on; `None` for
/// a row that is no reply, or one cut as it came.
pub fn plain(row: &Row, width: usize) -> Option<Vec<Run>> {
    plain_marked(row, width, Marker::default())
}

/// [`plain`], with what `marker` marks.
pub fn plain_marked(row: &Row, width: usize, marker: Marker) -> Option<Vec<Run>> {
    if row.hidden {
        return None;
    }
    match &row.kind {
        Kind::Reply {
            text,
            streaming,
            cut: false,
        } => Some(lay(row, text, *streaming, width, None, usize::MAX, marker)),
        _ => None,
    }
}

/// Each line of `text`, reply `row`'s, as `render` draws it: its mark, its pieces, then its
/// break, with what `marker` marks; about `most` runs, then no more.
fn lay(
    row: &Row,
    text: &str,
    streams: bool,
    width: usize,
    highlights: Option<&Highlights>,
    most: usize,
    mut marker: Marker,
) -> Vec<Run> {
    let mark_run = Some(Face::Dim.highlight());
    let mut runs: Vec<Run> = Vec::new();
    if row.gap {
        runs.push((1, None));
    }
    let mut code = None;
    let mut line = String::new();
    let at = LineStart::default();
    reply_lines(row, text, at, streams, width, |mark, pieces, _| {
        // Marks and breaks count too: many short lines are as many runs.
        if runs.len() > most {
            return;
        }
        let first = runs.len();
        if !mark.is_empty() {
            runs.push((mark.len(), mark_run));
        }
        for piece in pieces {
            put(&mut runs, &mut code, piece, highlights, most);
        }
        line.clear();
        line.push_str(mark);
        pieces.iter().for_each(|piece| line.push_str(piece.text));
        overlay(&mut runs, first, marker.line(&line, mark.len(), pieces));
        runs.push((1, break_face(pieces).map(Face::highlight)));
    });
    if let Some(code) = code {
        code.end(&mut runs);
    }
    runs
}

/// Lays `marks`, stretches of a line and their styles, in order, over `runs[first..]`, the
/// line's runs from its start, splitting the runs they cut. A line of a fence's code, whose
/// runs [`Code`] notes by their place, has none, so no place moves.
fn overlay(runs: &mut Vec<Run>, first: usize, marks: &[(std::ops::Range<usize>, Style)]) {
    if marks.is_empty() {
        return;
    }
    let line: Vec<Run> = runs.drain(first..).collect();
    let mut marks = marks.iter().peekable();
    let mut at = 0;
    for (len, highlight) in line {
        let (start, end) = (at, at + len);
        at = end;
        let mut from = start;
        while let Some((range, style)) = marks.peek() {
            if range.start >= end {
                break;
            }
            let (left, right) = (range.start.max(from), range.end.min(end));
            if left > from {
                runs.push((left - from, highlight));
            }
            if right > left {
                runs.push((right - left, Some(Face::Reply(*style).highlight())));
                from = right;
            }
            if range.end > end {
                break;
            }
            marks.next();
        }
        if end > from {
            runs.push((end - from, highlight));
        }
    }
}

/// A fence's code among the runs, as they are put.
struct Code {
    /// The byte its fence starts at.
    fence: usize,
    /// Its runs with no highlight, which takes code's face if it has none of its own.
    plain: Vec<usize>,
    /// Its language gave it highlights of its own.
    own: bool,
}

impl Code {
    /// Its language is one oso does not read: the whole of it is in code's face.
    fn end(self, runs: &mut [Run]) {
        if !self.own {
            for at in self.plain {
                runs[at].1 = Some(Face::Reply(Style::Code).highlight());
            }
        }
    }
}

/// Puts `piece`'s runs: its own face, its language's highlights if it is code, and what the
/// parse says of the rest.
fn put(
    runs: &mut Vec<Run>,
    code: &mut Option<Code>,
    piece: &Piece<'_>,
    highlights: Option<&Highlights>,
    most: usize,
) {
    let own = piece.style.map(|style| Face::Reply(style).highlight());
    let len = piece.text.len();
    if len == 0 {
        // An empty line of code.
        return;
    }
    let (Some(from), Some(highlights)) = (piece.from, highlights) else {
        return runs.push((len, own));
    };
    if piece.code.is_none() && (own.is_some() || piece.name) {
        return runs.push((len, own));
    }
    if let Some(fence) = piece.code
        && code.as_ref().is_none_or(|code| code.fence != fence)
        && let Some(before) = code.replace(Code {
            fence,
            plain: Vec::new(),
            own: false,
        })
    {
        before.end(runs);
    }
    for (range, highlight) in highlights.runs(from..from + len) {
        if runs.len() > most {
            return;
        }
        if let Some(code) = code.as_mut().filter(|_| piece.code.is_some()) {
            // A list's or a quote's own marks are no language's.
            let highlight = highlight.filter(|highlight| *highlight != Highlight::Markup);
            code.own |= highlight.is_some();
            if highlight.is_none() {
                code.plain.push(runs.len());
            }
            runs.push((range.len(), highlight));
        } else {
            runs.push((range.len(), highlight));
        }
    }
}

#[cfg(test)]
mod tests;
