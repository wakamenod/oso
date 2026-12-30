//! A selected row that shows whole, on several lines (ADR 0361): the lines of its text, and its annotation below.
//!
//! Must not depend on: the window system, the renderer or the GPU; it makes spans of text.
//!
//! Where they go is `minibuffer::whole_row`'s.

use std::ops::Range;

use oso_core::complete::Candidate;
use oso_core::minibuffer::{self, WholeRow};
use oso_render::{Face, Span};

use super::Parts;
use super::row::{Named, push_spaces};

impl Parts<'_> {
    /// Whether the candidate at `place` is the selected one and shows whole.
    pub(super) fn is_whole(&self, place: usize) -> bool {
        (self.list.as_ref()).is_some_and(|(candidates, _)| {
            candidates.unfolded().is_some() && candidates.selected() == Some(place)
        })
    }

    /// The line `at` of `candidate`, the selected one, which shows whole.
    pub(super) fn whole_line<'a>(&self, candidate: &'a Candidate, at: usize) -> Vec<Span<'a>> {
        let Some((candidates, _)) = &self.list else {
            return Vec::new();
        };
        let rows = 1 + candidates.unfolded().unwrap_or(0);
        let columns = self.layout.regions.candidates.columns;
        let (text, note) = (candidate.text(), candidate.annotation());
        let row = minibuffer::whole_row(text, note, columns, rows);
        let (mut found, mut said) = (Vec::new(), Vec::new());
        candidates.query().highlights(candidate, &mut found);
        (candidates.query()).annotation_highlights(candidate, &mut said);
        let named = Named::of(true, self.texts);
        line_spans(candidate, (&row, at), (&found, &said), named)
    }
}

/// The spans of the line `at` of `candidate`, whose parts go where `row` says, with the bytes `found` of its text and
/// `said` of its annotation lit as matched, in the selected row's faces.
fn line_spans<'a>(
    candidate: &'a Candidate,
    (row, at): (&WholeRow, usize),
    (found, said): (&[Range<usize>], &[Range<usize>]),
    named: Named,
) -> Vec<Span<'a>> {
    let mut spans = Vec::new();
    let mut used = 0;
    if let Some(line) = row.lines.get(at) {
        if at > 0 {
            push_spaces(&mut spans, row.indent);
        }
        let text = candidate.text();
        push(&mut spans, (text, line.clone()), found, named.of_name());
        used = minibuffer::cells_of(&text[line.clone()]);
        if row.cut && at + 1 == row.lines.len() {
            spans.push(cut(named.of_name().0));
            used += 1;
        }
    }
    let note = row.note.as_ref();
    let line = note.and_then(|note| Some((note, note.lines.get(at.checked_sub(note.line)?)?)));
    if let Some((note, line)) = line {
        push_spaces(&mut spans, note.column.saturating_sub(used));
        let text = candidate.annotation();
        push(&mut spans, (text, line.clone()), said, named.of_note());
        if note.cut && at + 1 == note.line + note.lines.len() {
            spans.push(cut(named.of_note().0));
        }
    }
    spans
}

fn cut(face: Face) -> Span<'static> {
    let text = minibuffer::CUT;
    Span { text, face }
}

/// Pushes the bytes `part` of `text` in the first face, and what of them `found` holds in the second.
fn push<'a>(
    spans: &mut Vec<Span<'a>>,
    (text, part): (&'a str, Range<usize>),
    found: &[Range<usize>],
    (plain, lit): (Face, Face),
) {
    let mut at = part.start;
    let within = |place: usize| place.clamp(part.start, part.end);
    for range in found {
        let (from, to) = (within(range.start).max(at), within(range.end));
        if from >= to {
            continue;
        }
        for (piece, face) in [(at..from, plain), (from..to, lit)] {
            let text = &text[piece];
            spans.push(Span { text, face });
        }
        at = to;
    }
    let text = &text[at..part.end];
    spans.push(Span { text, face: plain });
    spans.retain(|span| !span.text.is_empty());
}

#[cfg(all(test, unix))]
pub(super) mod drawn;
