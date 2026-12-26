//! A prompt's candidates in the text grid: each row as the app's float lays it out, with `*` below
//! what matched, and the preview beside it (ADR 0076, ADR 0330), and a session's repository in a
//! column of its own (ADR 0332).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::ops::Range;

use oso_core::complete::Candidate;
use oso_core::editor::{Editor, Preview};
use oso_core::minibuffer::{self, PickedRows, Piece, PromptLayout, Tone};

use super::preview::preview_row;
use super::spans_row;

/// The candidate at `place` as it shows, where that is not as it is listed: with no preview
/// beside the list, as `C-x b`'s, the selected row says it may hold secrets, as the app's float
/// does (ADR 0232).
fn withheld(
    editor: &Editor,
    layout: &PromptLayout,
    (place, candidate): (usize, &Candidate),
) -> Option<Candidate> {
    let selected = editor
        .prompt()
        .and_then(|prompt| prompt.candidates())
        .and_then(|candidates| candidates.selected());
    let withheld = layout.regions.preview.columns == 0
        && selected == Some(place)
        && editor.preview() == Some(Preview::Withheld);
    withheld.then(|| candidate.saying("may hold secrets"))
}

/// The columns a list's asides and annotations start at, and where what is typed matched a row's
/// aside (ADR 0332).
type Asides<'f> = ((usize, usize), &'f [Range<usize>]);

/// The spans of a candidate's row, its annotation at `column`, and the cells that matched in
/// them, as `candidate_row` places them (ADR 0076); where `asides` gives their columns, with its
/// aside in the first and its annotation in the second, as `aside_row` places them (ADR 0332).
/// Its description only if `says`, as the app's float draws it (ADR 0076).
fn candidate_spans(
    candidate: &Candidate,
    (columns, column): (usize, usize),
    highlights: &[Range<usize>],
    asides: Option<Asides<'_>>,
    says: bool,
) -> (Vec<String>, Vec<Range<usize>>) {
    let (text, binding, note) = (
        candidate.text(),
        candidate.binding(),
        candidate.annotation(),
    );
    let (row, aside_at) = match (asides, candidate.aside()) {
        (Some((at, found)), Some(aside)) => {
            minibuffer::aside_row((text, binding, aside, note), columns, at, !found.is_empty())
        }
        (Some(((_, note_at), _)), None) => (
            minibuffer::candidate_row(text, binding, note, columns, note_at),
            None,
        ),
        (None, _) => (
            minibuffer::candidate_row(text, binding, note, columns, column),
            None,
        ),
    };
    let shown = &text[..row.text];
    let mut spans = vec![shown.to_owned()];
    let mut used = minibuffer::cells_of(shown);
    if row.text_cut {
        spans.push(minibuffer::CUT.to_owned());
        used += 1;
    }
    if let Some(column) = row.binding {
        spans.push(" ".repeat(column - used) + binding);
        used = column + minibuffer::cells_of(binding);
    }
    let mut matched_aside = Vec::new();
    if let (Some(at), Some(aside)) = (aside_at, candidate.aside()) {
        let (head, tail) = (&aside[..at.head], &aside[at.tail..]);
        let cut = if at.head < at.tail {
            minibuffer::CUT
        } else {
            ""
        };
        spans.push(" ".repeat(at.column - used) + head + cut + tail);
        // What matched, in the part before any cut.
        let found = asides.map_or(&[][..], |(_, found)| found);
        for range in found {
            let (start, end) = (range.start.min(head.len()), range.end.min(head.len()));
            if start < end {
                let from = at.column + minibuffer::cells_of(&head[..start]);
                matched_aside.push(from..at.column + minibuffer::cells_of(&head[..end]));
            }
        }
        used = at.column + minibuffer::cells_of(head) + minibuffer::cells_of(cut);
        used += minibuffer::cells_of(tail);
    }
    let says = says || !candidate.is_described();
    if let Some((column, bytes, cut)) = row.annotation.filter(|_| says) {
        let cut = if cut { minibuffer::CUT } else { "" };
        spans.push(" ".repeat(column - used) + &note[..bytes] + cut);
    }
    let matched = (highlights.iter())
        .map(|range| {
            let (start, end) = (range.start.min(shown.len()), range.end.min(shown.len()));
            let to = minibuffer::cells_of(&shown[..end]).min(columns);
            minibuffer::cells_of(&shown[..start])..to
        })
        .chain(matched_aside)
        .collect();
    (spans, matched)
}

/// The spans of a row that picks a file or a buffer, and the cells that matched in them, as its
/// `pieces` place them (ADR 0330).
fn piece_spans(pieces: &[Piece<'_>]) -> (Vec<String>, Vec<Range<usize>>) {
    let (mut spans, mut matched, mut used) = (Vec::new(), Vec::new(), 0);
    for piece in pieces {
        spans.push(" ".repeat(piece.column - used) + piece.text);
        used = piece.column + minibuffer::cells_of(piece.text);
        if piece.tone == Tone::Match {
            matched.push(piece.column..used);
        }
    }
    (spans, matched)
}

/// A list's rows below the answer's padding, as the renderer draws them.
pub(super) fn draw_candidates(editor: &Editor, edge: char, lines: &mut Vec<String>) {
    let (Some(prompt), Some(layout)) = (editor.prompt(), editor.prompt_layout()) else {
        return;
    };
    let (Some(candidates), rows) = (prompt.candidates(), layout.regions.candidates) else {
        return;
    };
    if rows.rows == 0 {
        return;
    }
    let outer = layout.regions.outer;
    let pad = " ".repeat((rows.column - outer.column).saturating_sub(1));
    // A row of padding between the answer and the list, where the float has one.
    let inner = layout.regions.inner;
    if rows.row > inner.row + inner.rows {
        lines.push(format!("{edge}{}{edge}", " ".repeat(outer.columns)));
    }
    let named = candidates
        .shown(rows.rows)
        .map(|(_, candidate)| (candidate.text(), candidate.binding()));
    let column = minibuffer::annotation_column(named, rows.columns);
    let shown = || candidates.shown(rows.rows).map(|(_, candidate)| candidate);
    let asides = (shown().any(|candidate| candidate.aside().is_some()))
        .then(|| minibuffer::aside_columns(column, shown().filter_map(Candidate::aside)));
    let picks = PickedRows::of(candidates, rows.rows, rows.columns);
    let mut highlights = Vec::new();
    let mut aside_found = Vec::new();
    for index in 0..rows.rows {
        let place = candidates.top() + index;
        let (beside, beside_marks) = preview_row(editor, layout, index);
        // A search's matches in the preview, marked below its row (ADR 0114).
        let preview_marks = beside_marks
            .iter()
            .any(|mark| *mark != ' ')
            .then(|| format!(" {}", beside_marks.iter().collect::<String>()));
        let Some(candidate) = candidates.get(place) else {
            let blank = " ".repeat(rows.columns);
            lines.push(format!("{edge}{pad} {blank}{beside} {pad}{edge}"));
            if let Some(preview_marks) = &preview_marks {
                lines.push(format!(":{pad} {blank}{preview_marks} {pad}:"));
            }
            continue;
        };
        let withheld = withheld(editor, layout, (place, candidate));
        let candidate = withheld.as_ref().unwrap_or(candidate);
        candidates.query().highlights(candidate, &mut highlights);
        let pieces = (picks.as_ref()).and_then(|picks| picks.pieces(candidate, candidates.query()));
        let (spans, matched) = match pieces {
            Some(pieces) => piece_spans(&pieces),
            None => {
                candidates
                    .query()
                    .aside_highlights(candidate, &mut aside_found);
                let asides = asides.map(|at| (at, &aside_found[..]));
                let says =
                    candidates.selected() == Some(place) || candidates.query().reads_annotation();
                candidate_spans(candidate, (rows.columns, column), &highlights, asides, says)
            }
        };
        let spans: Vec<&str> = spans.iter().map(String::as_str).collect();
        let (line, _) = spans_row(&spans, rows.columns);
        let side = if candidates.selected() == Some(place) {
            '>'
        } else {
            ' '
        };
        lines.push(format!("{edge}{pad}{side}{line}{beside} {pad}{edge}"));
        let mut marks = vec![' '; rows.columns];
        for cells in matched {
            marks[cells].fill('*');
        }
        if marks.contains(&'*') || preview_marks.is_some() {
            lines.push(format!(
                ":{pad} {}{} {pad}:",
                marks.into_iter().collect::<String>(),
                preview_marks.as_deref().unwrap_or("")
            ));
        }
    }
}
