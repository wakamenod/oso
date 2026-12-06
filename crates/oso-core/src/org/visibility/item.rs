//! `TAB` on a plain list item (ADR 0228, step 10f): the outline folds of the item after Org
//! 9.8's `org-cycle` moves it from one state to the next, as it moves a heading's subtree,
//! with `org-cycle-include-plain-lists` at its default.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - FOLDED hides from the end of the item's line to its end before the blank lines it ends
//!   with; CHILDREN shows all of the item, then folds each child item so; SUBTREE shows it.
//!   An item with nothing under its line is an EMPTY ENTRY. The next state is read from what
//!   shows, as for a heading ([`super::cycle`]).
//! - Its folds are the outline's, as Org's are: `S-TAB` and `TAB` on a heading change them.
//! - Under a heading, Org's cycle hook runs after it, as after a heading's `TAB`: the archived
//!   subtrees in the rest of the heading's subtree fold again, the blank lines before the
//!   headings there show, and the white space at the text's end. Above the first heading it
//!   does not.

use super::cycle::{changed, heading_line, shown_after};
use super::{Cycle, Cycled, Doc, Hidden, Spans};
use crate::org::list::list_at;
use crate::org::outline::Outline;
use crate::rope::Rope;

/// `TAB` at `at` on an item's first line in `outline`, a document of `rope`, with `hidden`
/// hiding its text, as Org's `org-cycle` cycles the item. `after_children` says that the last
/// command was a `TAB` that showed children, which makes this one show all of it. `None` if no
/// item starts on the line of `at`.
pub fn cycle_item(
    rope: &Rope,
    outline: &Outline,
    at: usize,
    hidden: &Hidden,
    after_children: bool,
) -> Option<Cycled> {
    let list = list_at(rope, outline, at)?;
    let index = list.at;
    let item = &list.items[index];
    let before = Spans::new(hidden.outline.clone());
    let mut doc = Doc::new(rope, outline);
    doc.folded = before.clone();
    doc.other = Spans::new(hidden.other.clone());
    let at = at.min(doc.len);
    let eoh = item.line.end;
    let eos = list.end_before_blank(rope, index);
    let has_children = list.child(index).is_some();
    let shown = shown_after(&doc, item.line.start);
    // The heading the item is under, whose cycle hook runs after it.
    let heading = outline
        .headings
        .partition_point(|heading| heading.line.start <= at)
        .checked_sub(1);
    // The next heading past the item's end shows its line if it hid.
    let show_next = |doc: &mut Doc<'_>| {
        let next = outline.headings.iter().position(|h| h.line.start > eos);
        if let Some(next) = next.filter(|&next| doc.hidden(outline.headings[next].line.start)) {
            let line = heading_line(doc, next);
            doc.show(line);
        }
    };
    let mut children_skipped = false;
    let state = if eos == eoh {
        show_next(&mut doc);
        None
    } else {
        let collapsed = shown >= eos || doc.blank(shown..eos);
        if collapsed && has_children {
            doc.show(item.line.start..item.end);
            let folds = list
                .children(index)
                .into_iter()
                .map(|child| list.items[child].line.end..list.end_before_blank(rope, child))
                .collect();
            doc.hide_spans(folds);
            show_next(&mut doc);
            Some(Cycle::Children)
        } else if collapsed || after_children {
            children_skipped = collapsed;
            doc.show(eoh..eos);
            Some(Cycle::Subtree)
        } else {
            doc.hide(eoh..eos);
            Some(Cycle::Folded)
        }
    };
    if let (Some(state), Some(heading)) = (state, heading) {
        // Org's cycle hook, from point to the heading's subtree's end.
        if state != Cycle::Folded {
            doc.hide_archived(at..doc.subtree_text_end(heading));
        }
        if state != Cycle::Subtree {
            let end = doc.subtree_end(heading);
            let end = if end >= doc.len {
                doc.len
            } else {
                doc.next_line(end)
            };
            doc.show_empty_lines(at..end);
        }
        doc.show_end();
    }
    let (range, folds) = changed(&before, &doc, eoh);
    Some(Cycled {
        cycle: state,
        range,
        folds,
        children_skipped,
    })
}

#[cfg(test)]
mod tests;
