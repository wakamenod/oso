//! Tests of the conceal map (ADR 0244) against a list of ranges: what a stretch's new conceals
//! leave, and how edits move or drop them.
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use proptest::prelude::*;

use super::ConcealMap;
use crate::display_map::{TabMap, TabWidth};
use crate::rope::Rope;

/// The conceals, in order.
fn conceals(map: &ConcealMap) -> Vec<Range<usize>> {
    map.from(0).collect()
}

/// What `set` leaves, from the model's `conceals`, over `text`'s ASCII, one byte a cluster.
fn model_set(
    conceals: &[Range<usize>],
    text: &str,
    range: &Range<usize>,
    hidden: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut kept: Vec<Range<usize>> = conceals
        .iter()
        .filter(|conceal| !(conceal.start < range.end && conceal.end > range.start))
        .cloned()
        .collect();
    for conceal in hidden {
        let start = conceal.start.clamp(range.start, range.end);
        let end = conceal.end.clamp(range.start, range.end);
        if start < end && !text[start..end].contains('\n') {
            kept.push(start..end);
        }
    }
    kept.sort_by_key(|conceal| conceal.start);
    super::join(kept)
}

/// What an edit leaves of the model's `conceals`.
fn model_edit(
    conceals: &[Range<usize>],
    replaced: &Range<usize>,
    inserted: usize,
) -> Vec<Range<usize>> {
    let (a, b) = (replaced.start, replaced.end);
    let moved = conceals
        .iter()
        .filter(|conceal| conceal.end <= a || conceal.start >= b)
        .map(|conceal| {
            if conceal.start >= b {
                conceal.start + inserted - (b - a)..conceal.end + inserted - (b - a)
            } else {
                conceal.clone()
            }
        })
        .collect();
    super::join(moved)
}

#[test]
fn a_stretchs_conceals_replace_its_old_ones_and_hold_no_line_break() {
    let text = "a *b* c\n[[x][y]]\n";
    let rope = Rope::from(text);
    let tab = TabMap::new(&rope, TabWidth::default());
    let mut map = ConcealMap::new(text.len());
    assert!(map.set(0..8, &[2..3, 4..5, 6..9], &tab));
    // The third crossed the line break: left out.
    assert_eq!(conceals(&map), vec![2..3, 4..5]);
    assert!(map.set(8..17, &[8..12, 13..15], &tab));
    assert_eq!(conceals(&map), vec![2..3, 4..5, 8..12, 13..15]);
    // The same again changes nothing.
    assert!(!map.set(8..17, &[8..12, 13..15], &tab));
    // A line shown as typed.
    assert!(map.set(0..8, &[], &tab));
    assert_eq!(conceals(&map), vec![8..12, 13..15]);
}

#[test]
fn an_edit_drops_the_conceals_whose_text_it_changes_and_moves_those_after() {
    let text = "*a* *b* *c*";
    let mut map = ConcealMap::new(text.len());
    let tab = TabMap::new(&Rope::from(text), TabWidth::default());
    map.set(0..text.len(), &[0..1, 2..3, 4..5, 6..7, 8..9, 10..11], &tab);
    // Typed after `*b*`'s closing marker: it shows, and the conceals stay.
    map.edit(7..7, 1, text.len() + 1);
    assert_eq!(conceals(&map), vec![0..1, 2..3, 4..5, 6..7, 9..10, 11..12]);
    // `b` and its closing marker deleted.
    map.edit(5..7, 0, text.len() - 1);
    assert_eq!(conceals(&map), vec![0..1, 2..3, 4..5, 7..8, 9..10]);
    map.edit(0..10, 0, 0);
    assert_eq!(conceals(&map), Vec::<Range<usize>>::new());
    assert_eq!(map.len(), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn sets_and_edits_leave_what_the_model_does(
        text in "[ab\t\n]{0,30}",
        ops in prop::collection::vec(
            (
                any::<bool>(),
                any::<usize>(),
                any::<usize>(),
                prop::collection::vec((any::<usize>(), 0..5usize), 0..4),
                "[ab\n]{0,3}",
            ),
            0..12,
        ),
    ) {
        let mut text = text;
        let mut map = ConcealMap::new(text.len());
        let mut model: Vec<Range<usize>> = Vec::new();
        for (edit, a, b, hidden, inserted) in ops {
            let len = text.len() + 1;
            let (a, b) = (a % len, b % len);
            let range = a.min(b)..a.max(b);
            if edit {
                text.replace_range(range.clone(), &inserted);
                map.edit(range.clone(), inserted.len(), text.len());
                model = model_edit(&model, &range, inserted.len());
            } else {
                let tab = TabMap::new(&Rope::from(text.as_str()), TabWidth::default());
                let hidden: Vec<Range<usize>> = hidden
                    .into_iter()
                    .map(|(start, len)| {
                        let start = range.start + start % (range.len() + 1);
                        start..start + len
                    })
                    .collect();
                let before = model.clone();
                model = model_set(&model, &text, &range, &hidden);
                let changed = map.set(range, &hidden, &tab);
                prop_assert_eq!(changed, before != model);
            }
            prop_assert_eq!(map.len(), text.len());
            prop_assert_eq!(conceals(&map), model.clone());
            prop_assert_eq!(map.count(), model.len());
        }
    }
}
