//! The faces of a hunk's lines in a status (ADR 0127, steps 1c and 1d): each line's sign in its
//! diff face, its text in its side's syntax runs where the hunk has them, else in its diff
//! face, and the words refinement marked over both. A file's counts and a commit's subject too.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, git or the file system; these are pure
//! functions of a hunk and the runs given.
//!
//! - A context line takes its new side's runs, a removed line its old side's, an added line its
//!   new side's; a `\ No newline` line takes none.
//! - Until a side is highlighted whole, its text in no syntax face keeps its line's diff face,
//!   so that a partial report never shows text plain that later turns coloured; once it is,
//!   such text takes the text's colour, as a review's sides do (ADR 0122, step 9).
//! - A line that is not UTF-8 takes no runs: its side's offsets are its decoded text's, which
//!   are not its bytes'.
//! - The runs for a paint ([`hunk_runs`]) are those the layout writes, byte for byte, so a
//!   paint replaces a hunk's lines' span and nothing else.

use std::ops::Range;

use oso_core::review::Side;
use oso_core::syntax::{Highlight, OrgLooks};

use super::write::Out;
use super::{File, Numbers};
use crate::dired::rows::{decoded_len, push_name};
use crate::review::view::Projected;
use crate::vcs::patch::Hunk;

/// Writes a commit's `subject`, its last `(#123)` quiet (ADR 0354).
pub(super) fn write_subject(out: &mut Out, subject: &[u8]) {
    let mut words = Vec::new();
    push_name(&mut words, subject);
    let (words, number) = words.split_at(number_at(&words));
    out.part(words, None);
    out.part(number, Some(Highlight::GitDetail));
}

/// Where the pull request's number that `subject` ends with starts, as ` (#123)`, else its end.
pub(in crate::vcs) fn number_at(subject: &[u8]) -> usize {
    let number = |rest: &[u8]| {
        (rest.strip_prefix(b" (#"))
            .and_then(|rest| rest.strip_suffix(b")"))
            .is_some_and(|digits| !digits.is_empty() && digits.iter().all(u8::is_ascii_digit))
    };
    (subject.iter().rposition(|&byte| byte == b' '))
        .filter(|&at| at > 0 && number(&subject[at..]))
        .unwrap_or(subject.len())
}

/// Writes lines added and removed, as `  +3 -1`, each in its diff face. Never at a line's start,
/// where those faces would take a hunk's line's band.
pub(super) fn write_counts(out: &mut Out, (added, removed): (u64, u64)) {
    out.part(b"  ", None);
    out.part(format!("+{added}").as_bytes(), Some(Highlight::DiffAdded));
    out.part(b" ", None);
    out.part(
        format!("-{removed}").as_bytes(),
        Some(Highlight::DiffRemoved),
    );
}

/// The same, each side ending where the widest of `numbers`' does, and no blank before them: the
/// caller has put the line at their column.
pub(super) fn write_counts_in(out: &mut Out, (added, removed): (u64, u64), numbers: Numbers) {
    let (plus, minus) = (format!("+{added}"), format!("-{removed}"));
    out.blanks(numbers.added.saturating_sub(plus.len()));
    out.part(plus.as_bytes(), Some(Highlight::DiffAdded));
    out.blanks(1 + numbers.removed.saturating_sub(minus.len()));
    out.part(minus.as_bytes(), Some(Highlight::DiffRemoved));
}

/// The lines `files` add and remove together, where two or more have counts: one's are on its
/// own line.
pub(super) fn sum_of(files: &[File]) -> Option<(u64, u64)> {
    let mut counts = files.iter().filter_map(|file| file.counts.flatten());
    let (first, second) = (counts.next()?, counts.next()?);
    let add = |a: (u64, u64), b: (u64, u64)| (a.0.saturating_add(b.0), a.1.saturating_add(b.1));
    Some(counts.fold(add(first, second), add))
}

/// A hunk's two sides' runs, old then new, by their lines' numbers from 1.
pub(crate) type Sides<'a> = [Option<&'a Projected>; 2];

/// A line's runs from its side, and whether that side is whole.
pub(crate) type LineRuns<'a> = Option<(&'a [(u32, Option<Highlight>)], bool)>;

/// A line's pieces: each a byte range of it and its face.
pub(crate) type Pieces = Vec<(Range<usize>, Option<Highlight>)>;

/// Which side each of `lines`, a hunk's, shows, and its line's number there from 1: a context
/// line its new side's. None for a `\ No newline` line or one with no sign.
pub(crate) fn numbered(lines: &[Vec<u8>]) -> impl Iterator<Item = Option<(Side, u32)>> + '_ {
    let (mut old, mut new) = (0u32, 0u32);
    lines.iter().map(move |line| match line.first() {
        Some(b' ') => {
            old = old.saturating_add(1);
            new = new.saturating_add(1);
            Some((Side::New, new))
        }
        Some(b'-') => {
            old = old.saturating_add(1);
            Some((Side::Old, old))
        }
        Some(b'+') => {
            new = new.saturating_add(1);
            Some((Side::New, new))
        }
        _ => None,
    })
}

/// The diff face of a line by its sign, and the face its refined words take.
fn faces(line: &[u8]) -> (Option<Highlight>, Highlight) {
    match line.first() {
        Some(b'+') => (Some(Highlight::DiffAdded), Highlight::DiffRefineAdded),
        Some(b'-') => (Some(Highlight::DiffRemoved), Highlight::DiffRefineRemoved),
        Some(b'\\') => (Some(Highlight::GitDetail), Highlight::GitDetail),
        _ => (None, Highlight::GitDetail),
    }
}

/// The pieces of `line`, a hunk's line without its line break, each a byte range and its face,
/// in order and covering it, into `out`, emptied first: `refined` are the spans refinement
/// marked, from after its sign, and `syntax` its side's runs and whether that side is whole.
pub(crate) fn pieces(
    line: &[u8],
    refined: &[Range<usize>],
    syntax: LineRuns<'_>,
    out: &mut Pieces,
) {
    out.clear();
    let (face, refine) = faces(line);
    let syntax = syntax.filter(|_| std::str::from_utf8(line).is_ok());
    // The base: the sign in the line's face, then the side's runs, then the rest.
    let mut base: Pieces = Vec::new();
    match syntax {
        Some((runs, done)) if !line.is_empty() => {
            let plain = if done { None } else { face };
            base.push((0..1, face));
            let mut at = 1usize;
            for (len, highlight) in runs {
                let end = at.saturating_add(*len as usize).min(line.len());
                if end > at {
                    base.push((at..end, highlight.or(plain)));
                }
                at = end;
            }
            if at < line.len() {
                base.push((at..line.len(), plain));
            }
        }
        _ => base.push((0..line.len(), face)),
    }
    // The refined words over it, each in order, as the layout always marked them.
    let mut spans = refined.iter().map(|span| {
        let from = (span.start + 1).min(line.len());
        (from, (span.end + 1).min(line.len()).max(from))
    });
    let mut next = spans.next();
    for (range, highlight) in base {
        let mut at = range.start;
        while at < range.end {
            while let Some((_, to)) = next
                && to <= at
            {
                next = spans.next();
            }
            match next {
                Some((from, to)) if from <= at => {
                    let end = to.min(range.end);
                    push(out, at..end, Some(refined_in(refine, highlight)));
                    at = end;
                }
                Some((from, _)) if from < range.end => {
                    push(out, at..from, highlight);
                    at = from;
                }
                _ => {
                    push(out, at..range.end, highlight);
                    at = range.end;
                }
            }
        }
    }
}

/// The face `refine` of a refined word, with the looks of the `highlight` under it, if it has any:
/// a Markdown file's bold stays bold (ADR 0354).
fn refined_in(refine: Highlight, highlight: Option<Highlight>) -> Highlight {
    let looks = highlight.map(Highlight::markup_looks).unwrap_or_default();
    match refine {
        _ if looks == OrgLooks::default() => refine,
        Highlight::DiffRefineAdded => Highlight::DiffRefineAddedIn(looks),
        Highlight::DiffRefineRemoved => Highlight::DiffRefineRemovedIn(looks),
        other => other,
    }
}

fn push(out: &mut Pieces, range: Range<usize>, face: Option<Highlight>) {
    if range.is_empty() {
        return;
    }
    match out.last_mut() {
        Some((last, kept)) if *kept == face && last.end == range.start => last.end = range.end,
        _ => out.push((range, face)),
    }
}

/// Writes `hunk`'s lines to `out` in their faces, with `sides`' runs, each with its line
/// break, calling `each` with each line's index after it.
pub(super) fn write_lines(
    out: &mut Out,
    hunk: &Hunk,
    sides: Sides<'_>,
    mut each: impl FnMut(usize),
) {
    let mut parts = Vec::new();
    for ((index, line), number) in hunk.lines.iter().enumerate().zip(numbered(&hunk.lines)) {
        let line = trim_break(line);
        let refined = hunk.refined.get(&index).map_or(&[][..], Vec::as_slice);
        pieces(line, refined, line_syntax(sides, number), &mut parts);
        for (range, face) in &parts {
            out.part(&line[range.clone()], *face);
        }
        out.end_line();
        each(index);
    }
}

/// The runs of `hunk`'s lines as the layout writes them, each line break one byte in no face,
/// with `sides`' runs: what a paint lays over the hunk's lines' span.
pub(crate) fn hunk_runs(hunk: &Hunk, sides: Sides<'_>) -> Vec<(usize, Option<Highlight>)> {
    let mut runs: Vec<(usize, Option<Highlight>)> = Vec::new();
    let mut add = |len: usize, face: Option<Highlight>| {
        if len == 0 {
            return;
        }
        match runs.last_mut() {
            Some((last, kept)) if *kept == face => *last += len,
            _ => runs.push((len, face)),
        }
    };
    let mut parts = Vec::new();
    for ((index, line), number) in hunk.lines.iter().enumerate().zip(numbered(&hunk.lines)) {
        let line = trim_break(line);
        let refined = hunk.refined.get(&index).map_or(&[][..], Vec::as_slice);
        pieces(line, refined, line_syntax(sides, number), &mut parts);
        for (range, face) in &parts {
            add(decoded_len(&line[range.clone()]), *face);
        }
        add(1, None);
    }
    runs
}

/// The runs of the line `number` names, from `sides`, and whether its side is whole.
pub(crate) fn line_syntax(sides: Sides<'_>, number: Option<(Side, u32)>) -> LineRuns<'_> {
    let (side, number) = number?;
    let projected = match side {
        Side::Old => sides[0],
        Side::New => sides[1],
    }?;
    Some((projected.line(number)?, projected.done))
}

/// A line without its line break, `\n` or `\r\n`.
pub(crate) fn trim_break(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

#[cfg(test)]
mod tests;
