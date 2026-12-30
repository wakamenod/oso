//! The spans of a row of a float's list: a candidate's text with what matched, its binding and
//! its annotation in their columns, a search's path and line in the annotation's face, and the
//! spaces between them (ADR 0076, ADR 0091, ADR 0114), or the pieces of a row that picks a file
//! or a buffer (ADR 0330).
//!
//! Must not depend on: key presses or commands; a row only reads what it shows.

use std::ops::Range;

use oso_core::complete::{Candidate, ShownRow};
use oso_core::minibuffer::{self, PickedRows, Piece, Tone, cells_of};
use oso_render::{Face, Span};

use super::{Parts, blank, preview};
use crate::app::draw::icons;
use crate::sessions::list::{MARKS, NEW_MARK, mark_face};

/// What a line break in a `M-y` row reads as, drawn in the annotation's face (ADR 0091).
pub(super) const LINE_BREAK: &str = "⤶";

/// Spaces for the gaps between a question's keys and in a candidate's row.
pub(super) const SPACES: &str = concat!(
    "                                                                ",
    "                                                                ",
    "                                                                ",
    "                                                                ",
);

/// `n` spaces, at most as many as [`SPACES`] holds.
fn spaces(n: usize) -> &'static str {
    &SPACES[..n.min(SPACES.len())]
}

/// Pushes `n` spaces onto `spans`, in pieces of [`SPACES`], so that no gap is cut short however
/// wide the row.
pub(super) fn push_spaces(spans: &mut Vec<Span<'_>>, mut n: usize) {
    while n > 0 {
        let text = spaces(n);
        spans.push(Span {
            text,
            face: Face::Float,
        });
        n -= text.len();
    }
}

/// The cells a candidate's mark takes before its text as text: the mark and a space (ADR 0136).
const MARK_CELLS: usize = 2;

/// The cells the rows of `candidates` take before their texts: a mark's, where one has a mark,
/// so that every text starts in one column. A mark drawn as an image is wider than its cell, so it
/// has an icon's room unless `marks_as_text` (ADR 0355).
pub(super) fn lead_of<'c>(
    mut candidates: impl Iterator<Item = &'c Candidate>,
    marks_as_text: bool,
) -> usize {
    match candidates.any(|candidate| candidate.mark().is_some()) {
        true if marks_as_text => MARK_CELLS,
        true => KIND_CELLS,
        false => 0,
    }
}

/// The column the annotations of rows of `columns` cells start at, `lead` cells of them before
/// the texts `named` gives: as `minibuffer::annotation_column` places them after the lead.
pub(super) fn annotation_column<'a>(
    named: impl IntoIterator<Item = (&'a str, &'a str)>,
    columns: usize,
    lead: usize,
) -> usize {
    minibuffer::annotation_column(named, columns.saturating_sub(lead)) + lead
}

/// The faces of a row's parts. On a list's selected row its name and what matched in it are bold
/// (ADR 0354), and its binding and its facts are read; on another these are faint (ADR 0076).
#[derive(Clone, Copy)]
pub(super) struct Named {
    name: Face,
    found: Face,
    binding: Face,
    fact: Face,
    selected: bool,
}

impl Named {
    /// Of a row, the selected one or another; of one that shows a `text` and no name, which is
    /// never bold.
    pub(super) fn of(selected: bool, text: bool) -> Self {
        if !selected {
            return Self::PLAIN;
        }
        let (name, found) = match text {
            true => (Self::PLAIN.name, Self::PLAIN.found),
            false => (Face::CompletionName, Face::CompletionNameMatch),
        };
        Self {
            name,
            found,
            // Never faint on the selected row's fill, where it is under its floor (ADR 0354).
            binding: Face::CompletionBinding,
            fact: Face::CompletionAnnotation,
            selected,
        }
    }

    /// The faces of the name and of what matched in it.
    pub(super) fn of_name(self) -> (Face, Face) {
        (self.name, self.found)
    }

    /// The faces of what is said of it and of what matched there.
    pub(super) fn of_note(self) -> (Face, Face) {
        (self.fact, Face::CompletionMatch)
    }

    const PLAIN: Self = Self {
        name: Face::Float,
        found: Face::CompletionMatch,
        binding: Face::CompletionCount,
        fact: Face::CompletionCount,
        selected: false,
    };
}

/// Where what is typed matched a candidate's row: its text after its first `prefix` bytes, and
/// its annotation.
#[derive(Clone, Copy, Default)]
pub(super) struct Found<'f> {
    /// A search's path and line, in the annotation's face (ADR 0114).
    pub(super) prefix: usize,
    pub(super) text: &'f [Range<usize>],
    pub(super) said: &'f [Range<usize>],
    /// An `&` is typed, so every row says what it is matched by.
    pub(super) says: bool,
}

/// The spans of a candidate's row of `columns` cells: its mark in its state's face, after `lead`
/// cells, if it has one, else blanks; its text with what matched in `named`'s faces, each [`LINE_BREAK`] in the annotation's face if `breaks` is set,
/// its binding, and its annotation at `column`, as `minibuffer::candidate_row`
/// places them after the lead. A description shows on the selected row, and on every row while
/// an `&` is typed (ADR 0076). Where `asides` gives their columns, its aside goes in the first,
/// with what matched of it as `asides` says, and its annotation in the second (ADR 0332).
pub(super) fn candidate_spans<'a>(
    candidate: &'a Candidate,
    matched: Found<'_>,
    (columns, column, lead): (usize, usize, usize),
    (named, breaks): (Named, bool),
    asides: Option<Asides<'_>>,
) -> Vec<Span<'a>> {
    let text = candidate.text();
    let binding = candidate.binding();
    let mut spans = Vec::with_capacity(2 * matched.text.len() + 9);
    // A mark only where the row has room for more than it.
    let lead = if columns > lead { lead } else { 0 };
    match candidate.mark().filter(|_| lead > 0) {
        Some(mark) => {
            // A state's mark in its state's face, as `*Spaces*` draws it.
            let face = mark_face(mark).map_or(Face::CompletionAnnotation, Face::of_highlight);
            spans.push(Span {
                text: mark_text(mark),
                face,
            });
            push_spaces(&mut spans, lead.saturating_sub(1));
        }
        None => push_spaces(&mut spans, lead),
    }
    let (row, aside_at) = row_of(candidate, (columns - lead, column, lead), asides);
    let shown = &text[..row.text];
    // The first `prefix` bytes, a search's path and line, in the annotation's face (ADR 0114).
    let mut at = matched.prefix.min(shown.len());
    while !shown.is_char_boundary(at) {
        at -= 1;
    }
    if at > 0 {
        spans.push(Span {
            text: &shown[..at],
            face: Face::CompletionAnnotation,
        });
    }
    for range in matched.text {
        let (start, end) = (range.start.min(shown.len()), range.end.min(shown.len()));
        let start = start.max(at);
        if start >= end {
            continue;
        }
        push_text(&mut spans, &shown[at..start], (named.name, breaks));
        spans.push(Span {
            text: &shown[start..end],
            face: named.found,
        });
        at = end;
    }
    push_text(&mut spans, &shown[at..], (named.name, breaks));
    let mut used = cells_of(shown);
    if row.text_cut {
        spans.push(Span {
            text: minibuffer::CUT,
            face: named.name,
        });
        used += 1;
    }
    if let Some(column) = row.binding {
        push_spaces(&mut spans, column.saturating_sub(used));
        spans.push(Span {
            text: binding,
            face: named.binding,
        });
        used = column + cells_of(binding);
    }
    if let (Some(at), Some(aside)) = (aside_at, candidate.aside()) {
        let found = asides.map_or(&[][..], |asides| asides.found);
        used = push_aside(&mut spans, (aside, at, found), named.fact, used);
    }
    let says = !candidate.is_described() || named.selected || matched.says;
    if let Some((column, bytes, cut)) = row.annotation.filter(|_| says) {
        push_spaces(&mut spans, column.saturating_sub(used));
        let said = (candidate.annotation(), 0..bytes);
        push_matched(&mut spans, said, matched.said, named.fact);
        if cut {
            spans.push(Span {
                text: minibuffer::CUT,
                face: named.fact,
            });
        }
    }
    spans
}

/// The columns a list's asides and annotations start at, and where what is typed matched a row's
/// aside (ADR 0332).
#[derive(Clone, Copy)]
pub(super) struct Asides<'f> {
    pub(super) columns: (usize, usize),
    pub(super) found: &'f [Range<usize>],
}

/// Where the parts of `candidate`'s row go in `columns` cells after the lead, its annotation at
/// `column` of the whole row, or its aside and annotation where `asides` says (ADR 0332).
fn row_of(
    candidate: &Candidate,
    (columns, column, lead): (usize, usize, usize),
    asides: Option<Asides<'_>>,
) -> (minibuffer::CandidateRow, Option<minibuffer::AsideAt>) {
    let (text, binding, note) = (
        candidate.text(),
        candidate.binding(),
        candidate.annotation(),
    );
    let Some(Asides { columns: at, found }) = asides else {
        let column = column.saturating_sub(lead);
        return (
            minibuffer::candidate_row(text, binding, note, columns, column),
            None,
        );
    };
    let at = (at.0.saturating_sub(lead), at.1.saturating_sub(lead));
    match candidate.aside() {
        Some(aside) => {
            minibuffer::aside_row((text, binding, aside, note), columns, at, !found.is_empty())
        }
        None => (
            minibuffer::candidate_row(text, binding, note, columns, at.1),
            None,
        ),
    }
}

/// Pushes the spaces from `used` to the aside's column, then what shows of `aside`, its start up
/// to `at.head` and its end from `at.tail` with a `…` between them where they differ, in `face`,
/// what matched of it as `found` says in the match's (ADR 0332). Returns the
/// cells used then.
fn push_aside<'a>(
    spans: &mut Vec<Span<'a>>,
    (aside, at, found): (&'a str, minibuffer::AsideAt, &[Range<usize>]),
    face: Face,
    used: usize,
) -> usize {
    push_spaces(spans, at.column.saturating_sub(used));
    push_matched(spans, (aside, 0..at.head), found, face);
    if at.head < at.tail {
        spans.push(Span {
            text: minibuffer::CUT,
            face,
        });
        push_matched(spans, (aside, at.tail..aside.len()), found, face);
    }
    let cut = usize::from(at.head < at.tail);
    at.column + cells_of(&aside[..at.head]) + cut + cells_of(&aside[at.tail..])
}

/// Pushes the bytes `part` of `text` in `face`, what of them `found` holds in the match's.
fn push_matched<'a>(
    spans: &mut Vec<Span<'a>>,
    (text, part): (&'a str, Range<usize>),
    found: &[Range<usize>],
    face: Face,
) {
    let mut drawn = part.start;
    for range in found {
        let from = range.start.clamp(part.start, part.end);
        let to = range.end.clamp(part.start, part.end);
        if from >= to {
            continue;
        }
        if drawn < from {
            spans.push(Span {
                text: &text[drawn..from],
                face,
            });
        }
        spans.push(Span {
            text: &text[from..to],
            face: Face::CompletionMatch,
        });
        drawn = to;
    }
    if drawn < part.end {
        spans.push(Span {
            text: &text[drawn..part.end],
            face,
        });
    }
}

/// A lock's mark after a file's name, which draws as the image a header's does (ADR 0231).
const LOCK: &str = "%";

/// The cells of the column of marks of a list whose rows are marked to act on several: `✓` and a
/// space (ADR 0333).
const CHECK_CELLS: usize = 2;

/// A marked row's mark in that column.
const CHECK: &str = "✓";

/// The cells before the names of a list whose rows have an icon: the icon, which spills into the
/// cell after it, and a space (ADR 0330, ADR 0355).
const KIND_CELLS: usize = 3;

/// The cells the rows of `candidates` take before their names in `columns` cells: an icon's
/// where the list has icons and not `marks_as_text`; else a
/// state's mark's where one has one, as the float `claude` opens has (ADR 0333), drawn as text
/// with `marks_as_text`.
fn kind_lead<'c>(
    candidates: impl Iterator<Item = &'c Candidate>,
    columns: usize,
    marks_as_text: bool,
) -> usize {
    let (mut kinds, mut states) = (false, false);
    for candidate in candidates {
        kinds |= candidate.kind().is_some();
        states |= candidate.mark().is_some();
    }
    // A state's mark spills into the cell after it as a kind's does, then a space.
    let marked = (kinds && !marks_as_text) || states;
    if marked && columns > KIND_CELLS {
        KIND_CELLS
    } else {
        0
    }
}

/// The cells of the column of marks before the rows of a list whose rows are marked to act on
/// several, while one of those shown is and the rows have room for more (ADR 0333).
fn check_lead<'c>(mut candidates: impl Iterator<Item = &'c Candidate>, columns: usize) -> usize {
    let checked = candidates.any(Candidate::is_checked);
    if checked && columns > CHECK_CELLS + KIND_CELLS {
        CHECK_CELLS
    } else {
        0
    }
}

/// The spans of the column of marks of `check` cells before a row, its mark if `checked`.
fn check_spans(check: usize, checked: bool) -> Vec<Span<'static>> {
    let mut spans = Vec::with_capacity(2);
    if check == 0 {
        return spans;
    }
    if checked {
        spans.push(Span {
            text: CHECK,
            face: Face::CompletionMatch,
        });
    }
    push_spaces(&mut spans, check - usize::from(checked));
    spans
}

/// The mark before a picked row's name: the icon of what it stands for, always drawn as an image, as
/// with marks as text a list has none (ADR 0355), else its state's, in the state's face, drawn as an image where it is a session's and not `marks_as_text`.
fn row_mark(candidate: &Candidate, marks_as_text: bool) -> Option<RowMark> {
    if let Some(kind) = candidate.kind() {
        let (icon, face) = icons::of_picked(kind, candidate.text());
        return Some((icon.text(), face, true));
    }
    let mark = candidate.mark()?;
    let face = mark_face(mark).map(Face::of_highlight);
    let image = face.is_some() && !marks_as_text;
    Some((
        mark_text(mark),
        face.unwrap_or(Face::CompletionAnnotation),
        image,
    ))
}

/// A mark's text, its face, and whether it is drawn as an image.
type RowMark = (&'static str, Face, bool);

/// The spans of the row of `pieces` after `lead` cells, where its `mark` is if it has one, with
/// the spaces between them, in `named`'s faces, and which of them are drawn as images: the mark where it is one, and
/// a lock's (ADR 0330).
fn piece_spans<'a>(
    pieces: &[Piece<'a>],
    (lead, mark): (usize, Option<RowMark>),
    named: Named,
) -> (Vec<Span<'a>>, Vec<usize>) {
    let mut spans = Vec::with_capacity(2 * pieces.len() + 2);
    let (mut used, mut images) = (0, Vec::new());
    let mark = mark.filter(|_| lead > 0);
    if let Some((text, face, image)) = mark {
        if image {
            images.push(spans.len());
        }
        spans.push(Span { text, face });
    }
    push_spaces(
        &mut spans,
        lead - mark.map_or(0, |(text, ..)| cells_of(text)),
    );
    // The name's pieces are the first, with no gap between them.
    let mut in_name = true;
    for piece in pieces {
        in_name &= piece.column == used && !matches!(piece.tone, Tone::State | Tone::Fact);
        push_spaces(&mut spans, piece.column.saturating_sub(used));
        if piece.tone == Tone::State && piece.text == LOCK {
            images.push(spans.len());
        }
        spans.push(Span {
            text: piece.text,
            face: match piece.tone {
                Tone::Name => named.name,
                Tone::State => Face::Float,
                Tone::Fact => named.fact,
                Tone::Match if in_name => named.found,
                Tone::Match => Face::CompletionMatch,
            },
        });
        used = piece.column + cells_of(piece.text);
    }
    (spans, images)
}

/// A float's candidate rows shown, as spans; the marks among them drawn as images, each its row
/// and span; and the count's spans.
type ListSpans<'s> = (Vec<Vec<Span<'s>>>, Vec<(usize, usize)>, [Span<'s>; 2]);

impl Parts<'_> {
    /// The spans of the candidate rows shown, their annotations in one column, the marks
    /// among them drawn as images, none if `marks_as_text` (ADR 0231), and the count's.
    pub(super) fn list_spans(&self, marks_as_text: bool) -> ListSpans<'_> {
        let Some((candidates, count)) = &self.list else {
            return (Vec::new(), Vec::new(), [blank(), blank()]);
        };
        // What is typed has the selected row's fill while it is selected, where nothing is faint.
        let face = Named::of(candidates.on_input(), false).fact;
        let count = [Span { text: count, face }, blank()];
        let shown = self.layout.regions.candidates;
        let listed = || candidates.shown(shown.rows).map(|(_, candidate)| candidate);
        let named = listed().map(|candidate| (candidate.text(), candidate.binding()));
        let lead = lead_of(listed(), marks_as_text);
        let column = annotation_column(named, shown.columns, lead);
        // A column of asides, where a row shown has one (ADR 0332).
        let asides = (candidates.shown(shown.rows))
            .any(|(_, candidate)| candidate.aside().is_some())
            .then(|| {
                let asides = candidates.shown(shown.rows).filter_map(|(_, c)| c.aside());
                minibuffer::aside_columns(column, asides)
            });
        let mut aside_found = Vec::new();
        let check = check_lead(listed(), shown.columns);
        let before = kind_lead(listed(), shown.columns - check, marks_as_text);
        let picks = PickedRows::of(candidates, shown.rows, shown.columns - check - before);
        let (mut highlights, mut noted) = (Vec::new(), Vec::new());
        let mut marks = Vec::new();
        // The candidates' own count, for the search's rows, which a group's title does not take.
        let mut nth = 0;
        let rows = (candidates.shown_rows(shown.rows).into_iter())
            .enumerate()
            .map(|(row, shown_row)| {
                let (place, candidate) = match shown_row {
                    ShownRow::Title(title) => return title_spans(title),
                    ShownRow::Candidate(place, one) if !self.is_whole(place) => (place, one),
                    ShownRow::Candidate(_, one) => return self.whole_line(one, 0),
                    ShownRow::More(line, one) => return self.whole_line(one, line),
                };
                let found = self.search_rows.as_ref().and_then(|rows| rows.get(nth));
                nth += 1;
                let at = (shown.columns, column, lead);
                let named = Named::of(candidates.selected() == Some(place), self.texts);
                let named = (named, self.breaks);
                let candidate = preview::row_shown(self.withheld_row.as_ref(), (place, candidate));
                let pieces =
                    (picks.as_ref()).and_then(|picks| picks.pieces(candidate, candidates.query()));
                if let Some(pieces) = pieces {
                    // The column of marks first, where a row is marked (ADR 0333).
                    let mut spans = check_spans(check, candidate.is_checked());
                    let after = spans.len();
                    let mark = row_mark(candidate, marks_as_text);
                    let (pieces, images) = piece_spans(&pieces, (before, mark), named.0);
                    spans.extend(pieces);
                    if !marks_as_text {
                        marks.extend(images.into_iter().map(|span| (row, after + span)));
                    }
                    return spans;
                }
                if !marks_as_text && state_mark(candidate, shown.columns, lead) {
                    marks.push((row, 0));
                }
                // A search's row: its path and line, then its text, matched by the search.
                if let Some((prefix, found)) = found {
                    let found = Found {
                        prefix: *prefix,
                        text: found,
                        ..Found::default()
                    };
                    return candidate_spans(candidate, found, at, named, None);
                }
                let query = candidates.query();
                query.highlights(candidate, &mut highlights);
                query.annotation_highlights(candidate, &mut noted);
                query.aside_highlights(candidate, &mut aside_found);
                let asides = asides.map(|columns| Asides {
                    columns,
                    found: &aside_found,
                });
                let found = Found {
                    prefix: 0,
                    text: &highlights,
                    said: &noted,
                    says: query.reads_annotation(),
                };
                candidate_spans(candidate, found, at, named, asides)
            })
            .collect();
        (rows, marks, count)
    }
}

/// A group's title, on a row of its own above its candidates (ADR 0313): oso's words, as the
/// list's label is.
fn title_spans(title: &str) -> Vec<Span<'_>> {
    vec![Span {
        text: title,
        face: Face::CompletionPrompt,
    }]
}

/// Whether the row of `candidate` that [`candidate_spans`] gives in `columns` cells, `lead` of
/// them before its text, begins with a state's mark as a span of its own: a session's, which
/// draws as an image as `*Spaces*` draws it (ADR 0231).
fn state_mark(candidate: &Candidate, columns: usize, lead: usize) -> bool {
    lead > 0 && columns > lead && candidate.mark().and_then(mark_face).is_some()
}

/// `mark` as text to draw: a slice of the marks `*Spaces*` draws where it is one of them, as
/// sessions' marks are, else `•`, as a span borrows its text and a char is not a `str`.
fn mark_text(mark: char) -> &'static str {
    // The new session's row of the float `claude` opens (ADR 0333).
    if mark == NEW_MARK {
        return "+";
    }
    MARKS
        .char_indices()
        .find(|&(_, c)| c == mark)
        .map_or("•", |(at, c)| &MARKS[at..at + c.len_utf8()])
}

/// Pushes `text` in `face`, with each [`LINE_BREAK`] in it in the annotation's face
/// if `breaks` is set.
fn push_text<'a>(spans: &mut Vec<Span<'a>>, text: &'a str, (face, breaks): (Face, bool)) {
    let mut rest = text;
    while breaks && let Some(at) = rest.find(LINE_BREAK) {
        let end = at + LINE_BREAK.len();
        spans.push(Span {
            text: &rest[..at],
            face,
        });
        spans.push(Span {
            text: &rest[at..end],
            face: Face::CompletionAnnotation,
        });
        rest = &rest[end..];
    }
    spans.push(Span { text: rest, face });
}

#[cfg(test)]
mod tests {
    use oso_core::complete::{Candidate, PickedKind};
    use oso_core::minibuffer::{Piece, Tone, cells_of};
    use oso_render::Face;

    use super::{
        Asides, Found, KIND_CELLS, Named, annotation_column, candidate_spans, kind_lead, lead_of,
        piece_spans, row_mark,
    };

    /// The row's text, as its spans draw it.
    fn drawn(candidate: &Candidate, columns: usize, column: usize, lead: usize) -> String {
        let spans = candidate_spans(
            candidate,
            Found::default(),
            (columns, column, lead),
            (Named::PLAIN, false),
            None,
        );
        spans.iter().map(|span| span.text).collect()
    }

    #[test]
    fn a_mark_goes_before_the_text_in_its_own_face_and_rows_without_one_line_up() {
        let marked = Candidate::new("Fix the pane", "", "working · pane").with_mark('▶');
        let plain = Candidate::new("oso-2", "", "idle");
        let rows = [&marked, &plain];
        let lead = lead_of(rows.into_iter(), true);
        assert_eq!(lead, 2);
        let named = rows.iter().map(|row| (row.text(), row.binding()));
        // `Fix the pane` is 12 cells, 2 more before the annotation, after the mark's 2.
        let column = annotation_column(named, 60, lead);
        assert_eq!(column, 16);
        let spans = candidate_spans(
            &marked,
            Found::default(),
            (60, column, lead),
            (Named::PLAIN, false),
            None,
        );
        assert_eq!((spans[0].text, spans[0].face), ("▶", Face::SessionWorking));
        let row = drawn(&marked, 60, column, lead);
        assert!(row.starts_with("▶ Fix the pane  working"), "{row:?}");
        let row = drawn(&plain, 60, column, lead);
        assert!(row.starts_with("  oso-2         idle"), "{row:?}");
        assert_eq!(cells_of(&row[..row.find("idle").unwrap()]), column);
    }

    /// An image is wider than its cell: with one blank after it, it touches the name.
    #[test]
    fn a_mark_drawn_as_an_image_has_two_blanks_after_it() {
        let marked = Candidate::new("Fix the pane", "", "working · pane").with_mark('▶');
        let plain = Candidate::new("oso-2", "", "idle");
        let rows = [&marked, &plain];
        let lead = lead_of(rows.into_iter(), false);
        let named = rows.iter().map(|row| (row.text(), row.binding()));
        let column = annotation_column(named, 60, lead);
        let row = drawn(&marked, 60, column, lead);
        assert!(row.starts_with("▶  Fix the pane  working"), "{row:?}");
        let row = drawn(&plain, 60, column, lead);
        assert!(row.starts_with("   oso-2         idle"), "{row:?}");
    }

    #[test]
    fn a_repository_goes_in_its_column_dim_with_what_matched_lit() {
        let chart = Candidate::new("rain-chart", "", "done")
            .with_mark('○')
            .with_aside("weather-site");
        let orchestrator = Candidate::new("fix", "", "idle").with_mark('○');
        // After the mark's 2 cells: the repositories at 14, the states 2 after the widest.
        let columns = (14, 28);
        let asides = Some(Asides {
            columns,
            found: std::slice::from_ref(&(8..12)),
        });
        let spans = candidate_spans(
            &chart,
            Found::default(),
            (60, 14, 2),
            (Named::PLAIN, false),
            asides,
        );
        let row: String = spans.iter().map(|span| span.text).collect();
        assert!(
            row.starts_with("○ rain-chart  weather-site  done"),
            "{row:?}"
        );
        let faces: Vec<_> = (spans.iter())
            .filter(|span| "weather-site".contains(span.text) && !span.text.trim().is_empty())
            .map(|span| (span.text, span.face))
            .collect();
        assert_eq!(
            faces,
            [
                ("weather-", Face::CompletionCount),
                ("site", Face::CompletionMatch)
            ]
        );
        // A row with none keeps the column blank, its state in the states' column.
        let none = Asides {
            columns,
            found: &[],
        };
        let spans = candidate_spans(
            &orchestrator,
            Found::default(),
            (60, 14, 2),
            (Named::PLAIN, false),
            Some(none),
        );
        let row: String = spans.iter().map(|span| span.text).collect();
        assert_eq!(cells_of(&row[..row.find("idle").unwrap()]), 28, "{row:?}");
    }

    #[test]
    fn each_states_mark_is_drawn_in_its_states_face_as_spaces_draws_it() {
        use crate::sessions::list::{mark, mark_face};
        use crate::sessions::state::{Reason, State};
        let states = [
            State::NeedsInput(Reason::Permission),
            State::Failed,
            State::Working,
            State::ReadyForReview,
            State::Done,
            State::Idle,
            State::Stopped,
        ];
        for state in states {
            let marked = Candidate::new("s", "", "").with_mark(mark(state));
            let spans = candidate_spans(
                &marked,
                Found::default(),
                (20, 4, 2),
                (Named::PLAIN, false),
                None,
            );
            let face = mark_face(mark(state)).unwrap();
            assert_eq!(spans[0].face, Face::of_highlight(face), "{state}");
        }
        // Another character, in the annotation's face.
        let other = Candidate::new("s", "", "").with_mark('x');
        let spans = candidate_spans(
            &other,
            Found::default(),
            (20, 4, 2),
            (Named::PLAIN, false),
            None,
        );
        assert_eq!(
            (spans[0].text, spans[0].face),
            ("•", Face::CompletionAnnotation)
        );
    }

    #[test]
    fn only_a_locks_mark_after_a_name_is_an_image() {
        let piece = |column, text, tone| Piece { column, text, tone };
        let locked = [
            piece(0, "%", Tone::Name),
            piece(2, "%", Tone::State),
            piece(5, "%", Tone::Fact),
        ];
        let (spans, images) = piece_spans(&locked, (0, None), Named::PLAIN);
        let drawn: String = spans.iter().map(|span| span.text).collect();
        assert_eq!(drawn, "% %  %");
        let [lock] = images[..] else {
            panic!("{images:?}");
        };
        let before: usize = spans[..lock].iter().map(|span| span.text.len()).sum();
        assert_eq!((before, spans[lock].face), (2, Face::Float));
        let modified = [piece(0, "a", Tone::Name), piece(2, "●", Tone::State)];
        assert!(piece_spans(&modified, (0, None), Named::PLAIN).1.is_empty());
    }

    #[test]
    fn an_icon_is_an_image_in_its_colour_before_names_that_start_in_one_column() {
        let name = [Piece {
            column: 0,
            text: "src/",
            tone: Tone::Name,
        }];
        use PickedKind::{Directory, File, List, Page, Session, Terminal};
        for kind in [File, Directory, Page, Terminal, Session, List] {
            let mark = row_mark(&Candidate::new("a.rs", "", "").of_kind(kind), false);
            let (text, face, image) = mark.unwrap();
            assert!(image && cells_of(text) == 1, "{kind:?}");
            assert!(oso_render::Sprite::of(text.chars().next().unwrap()).is_some());
            let (spans, images) = piece_spans(&name, (KIND_CELLS, mark), Named::PLAIN);
            let drawn: String = spans.iter().map(|span| span.text).collect();
            assert_eq!(drawn, format!("{text}  src/"));
            assert_eq!((images, spans[0].face), (vec![0], face));
            // A renderer's mark spills only where the cell after it is a plain space.
            assert!(spans[1].text.starts_with(' '));
        }
    }

    #[test]
    fn a_list_has_room_for_marks_whichever_rows_show_and_none_with_marks_as_text() {
        let file = Candidate::new("a.rs", "", "").of_kind(PickedKind::File);
        let lead = |columns, text| kind_lead([&file].into_iter(), columns, text);
        assert_eq!(
            lead(60, false),
            KIND_CELLS,
            "a list of files alone has icons"
        );
        assert_eq!(lead(60, true), 0);
        assert_eq!(lead(KIND_CELLS, false), 0);
        let other = Candidate::new("save-buffer", "C-x C-s", "Save");
        assert_eq!(kind_lead([&other].into_iter(), 60, false), 0);
    }

    #[test]
    fn a_list_with_no_mark_takes_no_lead_and_a_row_too_narrow_for_one_shows_none() {
        let plain = Candidate::new("save-buffer", "C-x C-s", "Save");
        for as_text in [true, false] {
            assert_eq!(lead_of([&plain].into_iter(), as_text), 0);
        }
        assert!(drawn(&plain, 60, 23, 0).starts_with("save-buffer"));
        let marked = Candidate::new("a", "", "").with_mark('⚠');
        assert_eq!(drawn(&marked, 2, 0, 2), "a");
    }

    /// The selected row's name is bold with what matched in it, and nothing else of the row is
    /// (ADR 0354).
    #[test]
    fn only_a_selected_rows_name_takes_the_faces_of_one() {
        let bold = [Face::CompletionName, Face::CompletionNameMatch];
        let shown = |spans: &[oso_render::Span<'_>]| -> Vec<String> {
            (spans.iter())
                .filter(|span| bold.contains(&span.face) && !span.text.is_empty())
                .map(|span| span.text.to_owned())
                .collect()
        };
        let save = Candidate::new("save-buffer", "C-x C-s", "Save");
        let matched = std::slice::from_ref(&(0..4));
        let row = |selected| {
            let named = (Named::of(selected, false), false);
            let found = Found {
                text: matched,
                ..Found::default()
            };
            shown(&candidate_spans(&save, found, (60, 24, 0), named, None))
        };
        assert_eq!(row(true), ["save", "-buffer"]);
        assert!(row(false).is_empty(), "another row");
        // A file's row: its state and its folder are not in its name, matched or not.
        let piece = |column, text, tone| Piece { column, text, tone };
        let file = [
            piece(0, "ti", Tone::Match),
            piece(2, "des.rs", Tone::Name),
            piece(9, "%", Tone::State),
            piece(12, "ti", Tone::Match),
            piece(14, "dal/", Tone::Fact),
        ];
        let (spans, _) = piece_spans(&file, (0, None), Named::of(true, false));
        assert_eq!(shown(&spans), ["ti", "des.rs"]);
        let (spans, _) = piece_spans(
            &[file[0], file[1], file[3]],
            (0, None),
            Named::of(true, false),
        );
        assert_eq!(shown(&spans), ["ti", "des.rs"], "a gap ends the name");
    }

    /// A command's description shows on the selected row, and on the others only while an `&`
    /// reads it, what matched lit; a fact shows on every row. Neither it nor a binding is faint
    /// on the selected row (ADR 0076).
    #[test]
    fn a_description_is_on_the_selected_row_and_a_fact_on_every_row() {
        let faces = |candidate: &Candidate, named, found| -> Vec<(String, Face)> {
            (candidate_spans(candidate, found, (60, 24, 0), (named, false), None).iter())
                .filter(|span| !span.text.trim().is_empty())
                .map(|span| (span.text.to_owned(), span.face))
                .collect()
        };
        let part = |text: &str, face| (text.to_owned(), face);
        let (quiet, faint) = (Face::CompletionAnnotation, Face::CompletionCount);
        let save = Candidate::new("save-buffer", "C-x C-s", "Save it").described();
        let stash = Candidate::new("save-buffer", "C-x C-s", "Save it");
        let name = part("save-buffer", Face::Float);
        let key = part("C-x C-s", faint);
        let row = |candidate, found| faces(candidate, Named::PLAIN, found);
        assert_eq!(row(&save, Found::default()), [name.clone(), key.clone()]);
        assert_eq!(
            row(&stash, Found::default()),
            [name.clone(), key.clone(), part("Save it", faint)]
        );
        let asked = Found {
            said: std::slice::from_ref(&(5..7)),
            says: true,
            ..Found::default()
        };
        let lit = part("it", Face::CompletionMatch);
        assert_eq!(row(&save, asked), [name, key, part("Save ", faint), lit]);
        // Read on the selected row, bold or not.
        for (text, name) in [(false, Face::CompletionName), (true, Face::Float)] {
            assert_eq!(
                faces(&save, Named::of(true, text), Found::default()),
                [
                    part("save-buffer", name),
                    part("C-x C-s", Face::CompletionBinding),
                    part("Save it", quiet)
                ]
            );
        }
    }
}
