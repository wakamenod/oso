//! `TAB` on an Org heading (ADR 0228, step 10): the outline folds of its subtree after Org 9.8's
//! `org-cycle` moves it from one state to the next, FOLDED, CHILDREN and SUBTREE, from what
//! hides the text now.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - The next state is read from the text that shows, as Org reads it: a subtree whose text
//!   all hides, or shows only white space past its heading, shows its children next; one just
//!   shown its children by the last `TAB` shows all of it; any other folds. A subtree with no
//!   heading under it skips CHILDREN.
//! - Where the text that shows starts again past the heading is found as Org finds it, line by
//!   line, a line that starts where hidden text ends taken whole: from the content view, a
//!   heading whose children's lines show folds, as they are text that shows, and one with no
//!   heading under it shows its body.
//! - CHILDREN shows, as `org-fold-show-set-visibility` with `tree` does, the lines of the
//!   headings around it and of their children, wherever outline folds hid them.

use std::ops::Range;

use super::{Doc, Spans};
use crate::org::outline::Outline;
use crate::rope::Rope;

/// A state of `TAB` on an Org heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cycle {
    /// Its subtree folded behind its heading.
    Folded,
    /// Its body shown, and the lines of its children, their subtrees folded.
    Children,
    /// All of its subtree shown, but for the drawers and blocks folded in it.
    Subtree,
}

/// What hides an Org buffer's text now: its outline folds, and the folds of its drawers and
/// blocks, each in any order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    /// The outline's folds.
    pub outline: Vec<Range<usize>>,
    /// The folds of the drawers and blocks.
    pub other: Vec<Range<usize>>,
}

impl Hidden {
    /// `folds` told apart: those with the range of a drawer's or a block's fold in `outline`
    /// ([`super::Container::fold`]) are theirs, the rest are the outline's, as an outline fold
    /// starts at a heading's line end, where no drawer or block starts.
    pub fn of(outline: &Outline, folds: impl IntoIterator<Item = Range<usize>>) -> Self {
        let mut containers: Vec<Range<usize>> = outline
            .drawers
            .iter()
            .chain(&outline.blocks)
            .map(super::Container::fold)
            .collect();
        containers.sort_by_key(|fold| (fold.start, fold.end));
        let mut hidden = Self::default();
        for fold in folds {
            let theirs = containers
                .binary_search_by_key(&(fold.start, fold.end), |c| (c.start, c.end))
                .is_ok();
            if theirs {
                hidden.other.push(fold);
            } else {
                hidden.outline.push(fold);
            }
        }
        hidden
    }
}

/// What `TAB` on a heading did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycled {
    /// The state it went to; `None` for a heading with nothing under it, Org's EMPTY ENTRY.
    pub cycle: Option<Cycle>,
    /// The bytes whose outline folds changed, every outline fold that meets them inside: the
    /// caller folds them again, keeping the drawers' and blocks' folds.
    pub range: Range<usize>,
    /// The outline folds inside `range` now, in order.
    pub folds: Vec<Range<usize>>,
    /// Whether it went to SUBTREE at once, as the subtree has no heading under it: Org's
    /// `SUBTREE (NO CHILDREN)`.
    pub children_skipped: bool,
}

/// `TAB` on heading `heading` of `outline`, a document of `rope`, with `hidden` hiding its
/// text, as Org's `org-cycle` does it. `after_children` says that the last command was a `TAB`
/// that showed a subtree's children, which makes this one show all of it. `open_archived`
/// opens a subtree tagged `ARCHIVE` too, as `org-cycle-force-archived` does; else it and those
/// under it stay folded. `None` for a heading `outline` does not have.
pub fn cycle(
    rope: &Rope,
    outline: &Outline,
    heading: usize,
    hidden: &Hidden,
    after_children: bool,
    open_archived: bool,
) -> Option<Cycled> {
    let line = outline.headings.get(heading)?.line.clone();
    let before = Spans::new(hidden.outline.clone());
    let mut doc = Doc::new(rope, outline);
    doc.folded = before.clone();
    doc.other = Spans::new(hidden.other.clone());
    let len = doc.len;
    let to_heading = doc.subtree_end(heading);
    let eos = doc.subtree_fold_end(heading);
    let eoh = line.end;
    let has_children = outline
        .headings
        .get(heading + 1)
        .is_some_and(|next| next.level > doc.level(heading));
    let shown = shown_after(&doc, line.start);
    let hook_end = if to_heading >= len {
        len
    } else {
        doc.next_line(to_heading)
    };
    let next_heading = (heading + 1..outline.headings.len())
        .find(|&next| outline.headings[next].line.start >= to_heading);
    let archived = |doc: &mut Doc<'_>| {
        if !open_archived {
            doc.hide_archived(line.start..doc.subtree_text_end(heading));
        }
    };
    let mut children_skipped = false;
    let state = if eos == eoh {
        // Nothing under it; the next heading's line shows if it hid.
        if let Some(next) = next_heading.filter(|_| doc.hidden(to_heading)) {
            let line = heading_line(&doc, next);
            doc.show(line);
        }
        None
    } else {
        let collapsed = shown >= eos || doc.blank(shown..eos);
        if collapsed && has_children {
            show_children(&mut doc, heading);
            if let Some(next) = next_heading.filter(|_| to_heading < len && doc.hidden(to_heading))
            {
                let line = heading_line(&doc, next);
                doc.show(line);
            }
            archived(&mut doc);
            doc.show_empty_lines(line.start..hook_end);
            Some(Cycle::Children)
        } else if collapsed || after_children {
            children_skipped = collapsed;
            doc.show(eoh..eos);
            archived(&mut doc);
            Some(Cycle::Subtree)
        } else {
            doc.hide(eoh..eos);
            doc.show_empty_lines(line.start..hook_end);
            Some(Cycle::Folded)
        }
    };
    doc.show_end();
    let (range, folds) = changed(&before, &doc, eoh);
    Some(Cycled {
        cycle: state,
        range,
        folds,
        children_skipped,
    })
}

/// Where the text that shows starts again past the line of the heading at `start`, found as
/// Org's `org-cycle` finds it: line by line, a line that starts where hidden text ends taken
/// whole.
pub(super) fn shown_after(doc: &Doc<'_>, start: usize) -> usize {
    let mut shown = doc.next_line(start);
    while shown < doc.len && doc.hidden(shown - 1) {
        shown = doc.next_change(shown);
        if shown >= doc.len || doc.rope.byte_at(shown) == Some(b'\n') {
            shown = doc.next_line(shown);
        }
    }
    shown
}

/// CHILDREN for heading `index`: its entry and the lines of its children show, and those of
/// the headings around it and of their children, as Org's `tree` context shows them.
fn show_children(doc: &mut Doc<'_>, index: usize) {
    let mut lines = vec![entry(doc, index)];
    children_lines(doc, index, &mut lines);
    let mut at = index;
    while let Some(up) = parent(doc, at) {
        lines.push(heading_line(doc, up));
        children_lines(doc, up, &mut lines);
        at = up;
    }
    doc.show_all(lines);
}

/// The bytes whose outline folds changed from `before` to `doc`'s, every outline fold that meets
/// them, before or after, inside; and the folds inside them now. An empty range at `at` if
/// nothing changed.
pub(super) fn changed(
    before: &Spans,
    doc: &Doc<'_>,
    at: usize,
) -> (Range<usize>, Vec<Range<usize>>) {
    let mut range = doc.touched.clone().unwrap_or(at..at);
    loop {
        let wider = before
            .meeting(range.clone())
            .iter()
            .chain(doc.folded.meeting(range.clone()))
            .fold(range.clone(), |range, span| {
                range.start.min(span.start)..range.end.max(span.end)
            });
        if wider == range {
            break;
        }
        range = wider;
    }
    let folds = doc.folded.meeting(range.clone()).to_vec();
    (range, folds)
}

/// Heading `index`'s line and its entry, with the line break before it, as `org-fold-show-entry`
/// shows them.
pub(super) fn entry(doc: &Doc<'_>, index: usize) -> Range<usize> {
    doc.line(index).start.saturating_sub(1)..entry_end(doc, index)
}

/// The line of heading `index` with the line break before it, as `org-fold-heading` shows it.
pub(super) fn heading_line(doc: &Doc<'_>, index: usize) -> Range<usize> {
    let line = doc.line(index);
    line.start.saturating_sub(1)..line.end
}

/// Where the entry of heading `index` ends: at the next heading, or the end.
fn entry_end(doc: &Doc<'_>, index: usize) -> usize {
    doc.outline
        .headings
        .get(index + 1)
        .map_or(doc.len, |next| next.line.start)
}

/// The heading above heading `index`: the last before it of a higher level.
pub(super) fn parent(doc: &Doc<'_>, index: usize) -> Option<usize> {
    let level = doc.level(index);
    (0..index).rev().find(|&up| doc.level(up) < level)
}

/// The lines `org-fold-show-children` shows for heading `index`: its own, and those of its
/// subtree's headings of the level of its first child or of the level under it, whichever is
/// higher, the bound rising as a child of a higher level comes.
pub(super) fn children_lines(doc: &Doc<'_>, index: usize, lines: &mut Vec<Range<usize>>) {
    let level = doc.level(index);
    let end = doc.subtree_end(index);
    lines.push(heading_line(doc, index));
    let mut bound: Option<usize> = None;
    let mut highest = usize::MAX;
    for next in index + 1..doc.outline.headings.len() {
        let heading = &doc.outline.headings[next];
        if heading.line.start >= end {
            break;
        }
        if bound.is_some_and(|bound| heading.level > bound) {
            continue;
        }
        if heading.level < highest {
            highest = heading.level;
            bound = Some(highest.max(level + 1));
        }
        lines.push(heading_line(doc, next));
    }
}
