//! What Org shows around a place it takes point to or edits at (ADR 0228, step 10e): the
//! folds after Org 9.8's `org-fold-show-set-visibility`, for the details `local`,
//! `ancestors` and `lineage` that its defaults use.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - On a heading's line, but for `local`, the line shows. Elsewhere the entry around the
//!   place shows, the text above the first heading for a place there, and a drawer or a block
//!   folded over the place opens whole; `local` and `lineage` then show the line of the next
//!   heading past the place, or of the last heading.
//! - `lineage` shows the lines of the heading's siblings, and `ancestors` and `lineage` the
//!   lines of the headings above it.
//! - Only outline folds change, splitting where a line shows, but for the drawer or block over
//!   the place.
//! - It reads the headings around the place and the folds that meet what shows:
//!   O(h + f log f) for h headings and f folds.

use std::ops::Range;

use super::cycle::{changed, entry, heading_line, parent};
use super::{Doc, Hidden, Spans};
use crate::org::outline::Outline;
use crate::rope::Rope;

/// How much around a place Org shows, its `org-fold-show-context-detail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// The entry and the next heading's line: what an edit at a fold shows.
    Local,
    /// The heading's line, or its entry off it, and the lines of the headings above it: what
    /// a jump shows.
    Ancestors,
    /// As [`Detail::Ancestors`], with the next heading's line and the heading's siblings: what
    /// a search shows.
    Lineage,
}

/// What showing the context changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The bytes whose outline folds changed, every outline fold that meets them inside, and
    /// the drawers' and blocks' folds that open: the caller folds them again.
    pub range: Range<usize>,
    /// The outline folds inside `range` now, in order.
    pub folds: Vec<Range<usize>>,
    /// The drawers' and blocks' folds that open, from `hidden.other`.
    pub opened: Vec<Range<usize>>,
}

/// The folds after Org shows `detail` around `at` in `outline`, a document of `rope`, with
/// `hidden` hiding its text, as `org-fold-show-set-visibility` does.
pub fn show_context(
    rope: &Rope,
    outline: &Outline,
    hidden: &Hidden,
    at: usize,
    detail: Detail,
) -> Shown {
    let before = Spans::new(hidden.outline.clone());
    let mut doc = Doc::new(rope, outline);
    doc.folded = before.clone();
    doc.other = Spans::new(hidden.other.clone());
    let at = at.min(doc.len);
    let headings = &outline.headings;
    // The heading at or before `at`, whose entry holds it.
    let current = headings
        .partition_point(|heading| heading.line.start <= at)
        .checked_sub(1);
    let on_heading = current.filter(|&index| at <= headings[index].line.end);
    let mut opened = Vec::new();
    match on_heading.filter(|_| detail != Detail::Local) {
        Some(index) => doc.show(heading_line(&doc, index)),
        None => {
            let shown = current.map_or(0..doc.first_heading(), |index| entry(&doc, index));
            doc.show(shown);
            if at < doc.len && doc.hidden(at) {
                if let Some(span) = doc.folded.holding(at) {
                    doc.show(span);
                }
                opened.extend(
                    hidden
                        .other
                        .iter()
                        .filter(|fold| fold.start <= at && at < fold.end)
                        .cloned(),
                );
                for fold in &opened {
                    doc.other.show(fold.clone());
                }
            }
            if current.is_some() && detail != Detail::Ancestors {
                let next = headings
                    .iter()
                    .position(|heading| heading.line.start > at)
                    .unwrap_or(headings.len() - 1);
                doc.show(heading_line(&doc, next));
            }
        }
    }
    if let Some(index) = current {
        if detail == Detail::Lineage {
            let lines = siblings(&doc, index);
            doc.show_all(lines);
        }
        if detail != Detail::Local {
            let mut lines = Vec::new();
            let mut up = index;
            while let Some(above) = parent(&doc, up) {
                lines.push(heading_line(&doc, above));
                up = above;
            }
            doc.show_all(lines);
        }
    }
    let (mut range, folds) = changed(&before, &doc, at);
    for fold in &opened {
        range.start = range.start.min(fold.start);
        range.end = range.end.max(fold.end);
    }
    Shown {
        range,
        folds,
        opened,
    }
}

/// The lines of heading `index`'s siblings, as `org-fold-show-siblings` shows them: the
/// headings of its level on each side, up to one of a higher level.
fn siblings(doc: &Doc<'_>, index: usize) -> Vec<Range<usize>> {
    let level = doc.level(index);
    let count = doc.outline.headings.len();
    let after = (index + 1..count).take_while(|&next| doc.level(next) >= level);
    let before = (0..index).rev().take_while(|&up| doc.level(up) >= level);
    after
        .chain(before)
        .filter(|&sibling| doc.level(sibling) == level)
        .map(|sibling| heading_line(doc, sibling))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
