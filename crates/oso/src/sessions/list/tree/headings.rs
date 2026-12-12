//! The heading rows of `*Spaces*`' tree (ADR 0140): a heading's name with its right edge, and a
//! section's, with its rule, its band, and a quiet tag after its name.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use oso_core::syntax::Highlight;

use super::super::{Line, PLACE_FROM, Rendered, cells, cut, cut_middle, pad, unmarked};
use super::RULE;

/// A heading row: `head` and `name`, and at the right edge `right` in its face.
pub(super) fn heading(
    out: &mut Rendered,
    (head, name): (&str, &str),
    right: Option<(String, Highlight)>,
    width: usize,
    line: Line,
) {
    named_heading(out, (head, name, None), right, width, line);
}

/// A heading row as [`heading`] draws it, its name in `name_face` if given: the space in
/// front's.
pub(super) fn named_heading(
    out: &mut Rendered,
    (head, name, name_face): (&str, &str, Option<Highlight>),
    right: Option<(String, Highlight)>,
    width: usize,
    line: Line,
) {
    let (right, right_face) = right.unwrap_or((String::new(), Highlight::SessionQuiet));
    let room = width.saturating_sub(cells(head) + cells(&right) + 1);
    let text = format!("{head}{}", cut_middle(unmarked(name), room));
    let name_end = text.len();
    let text = pad(&text, width.saturating_sub(cells(&right))) + &right;
    let right_at = text.len() - right.len();
    let mut spans = vec![(right_at..text.len(), right_face)];
    if let Some(face) = name_face {
        spans.insert(0, (head.len()..name_end, face));
    }
    let own = [0..head.len(), right_at..text.len()];
    out.push_marked(&cut(&text, width), line, &spans, &own);
}

/// A section's row (ADR 0140): `head` and `name`, in `name_face` if given, a rule to the
/// right edge's `right`, in its face, and the section's band behind it. If `lit`, a blink's
/// lit beat, `right` is drawn inverse and the cells it takes returned, to be filled, when it is
/// drawn whole; else it is drawn in its face.
pub(super) fn section(
    out: &mut Rendered,
    (head, name, name_face, tag): (&str, &str, Option<Highlight>, Option<&str>),
    right: Option<(String, Highlight)>,
    (width, lit): (usize, bool),
    line: Line,
) -> Option<std::ops::Range<usize>> {
    let (right, right_face) = right.unwrap_or((String::new(), Highlight::SessionQuiet));
    let right = if right.is_empty() {
        right
    } else {
        format!(" {right}")
    };
    // At least one cell of rule after the name, and its blank.
    let room = width.saturating_sub(cells(head) + cells(&right) + 2);
    let shown = cut_middle(unmarked(name), room);
    let mut text = format!("{head}{shown}");
    let name_end = text.len();
    // A tag after the name, quiet, cut on its own and left out with too little room for it.
    let left = room.saturating_sub(cells(&shown) + 2);
    if let Some(tag) = tag.filter(|_| left >= PLACE_FROM) {
        text.push_str("  ");
        text.push_str(&cut_middle(tag, left));
    }
    let tag_end = text.len();
    text.push(' ');
    let rule_at = text.len();
    let rule = width.saturating_sub(cells(&text) + cells(&right));
    text.extend(std::iter::repeat_n(RULE, rule));
    let rule_end = text.len();
    text.push_str(&right);
    let drawn = cut(&text, width);
    // Inverse only where its fill is, past its blank, so that it never draws unseen.
    let lit = lit && drawn.len() == text.len() && right.len() > 1;
    let mut spans = vec![
        (name_end..tag_end, Highlight::SessionQuiet),
        (rule_at..rule_end, Highlight::SessionQuiet),
    ];
    if lit {
        spans.push((rule_end..rule_end + 1, right_face));
        spans.push((rule_end + 1..text.len(), Highlight::SessionAlertLit));
    } else {
        spans.push((rule_end..text.len(), right_face));
    }
    if let Some(face) = name_face {
        spans.insert(0, (head.len()..name_end, face));
    }
    out.bands.sections.push(out.lines.len());
    let own = [0..head.len(), rule_end..text.len()];
    out.push_marked(&drawn, line, &spans, &own);
    lit.then(|| {
        let end = cells(&drawn);
        end + 1 - cells(&right)..end
    })
}
