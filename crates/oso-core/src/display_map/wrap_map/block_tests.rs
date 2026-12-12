//! Tests of the rows of blocks (ADR 0250): a block's row comes after its line's last row, a
//! fold that hides its line break hides it, and rows kept through sets, folds and edits are the
//! rows a wrap from scratch gives, as a reference built line by line says, and so are their
//! pixels, a block's row as tall as the block (ADR 0246).
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::height_tests::check;
use super::heights::Weights;
use super::*;
use crate::display_map::{Block, DisplayMap, EditKind, TabWidth};
use crate::rope::{Rope, RopeEdit};
use std::ops::Range;

/// What is at each `y`: a row of text by its start, line, column and whether it goes on, or a
/// block's row by the block's height.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    Text(usize, usize, usize, bool),
    Block(u16),
}

fn shown(wrap: &WrapSnapshot, display: &DisplaySnapshot) -> Vec<Shown> {
    (0..wrap.y_count())
        .map(|y| match wrap.at_y(y) {
            AtY::Text(index) => {
                let row = wrap.row(display, index);
                Shown::Text(row.start, row.line, row.column, row.continues)
            }
            AtY::Block { row } => {
                let row = wrap.row(display, row);
                Shown::Block(
                    display
                        .block_below(row.line, row.end)
                        .map_or(0, |b| b.height),
                )
            }
        })
        .collect()
}

/// The rows `plain`, of the same text and folds with no blocks, give, with the row of each block
/// of `blocks`, by anchor and height, after the last row of the line it ends, unless a fold
/// hides it.
fn reference(
    plain: &WrapSnapshot,
    display: &DisplaySnapshot,
    blocks: &[(usize, u16)],
) -> Vec<Shown> {
    let mut out = Vec::new();
    let last_line = display.row_count() - 1;
    for index in 0..plain.row_count() {
        let row = plain.row(display, index);
        out.push(Shown::Text(row.start, row.line, row.column, row.continues));
        if row.continues {
            continue;
        }
        // No `\r` in these texts: a line's anchor is the byte before the next line's start.
        let anchor = if row.line == last_line {
            display.len()
        } else {
            row.end - 1
        };
        if let Some(&(_, height)) = blocks.iter().find(|(at, _)| *at == anchor) {
            out.push(Shown::Block(height));
        }
    }
    out
}

/// The wrap of `display` at `columns`, or with nothing wrapped.
fn wrap_of(display: &DisplaySnapshot, columns: Option<usize>) -> WrapSnapshot {
    match columns {
        Some(columns) => WrapSnapshot::new(display, columns),
        None => WrapSnapshot::unwrapped(display),
    }
}

/// What the editor splices for a change of folds or blocks asked over `range`.
fn changed(before: &DisplaySnapshot, after: &DisplaySnapshot, range: Range<usize>) -> RopeEdit {
    let len = after.len();
    let met = range.start.min(len)..range.end.max(range.start + 1).min(len);
    let mut changed = range.start.min(len)..range.end.min(len);
    for fold in before.folds_in(met.clone()).chain(after.folds_in(met)) {
        changed.start = changed.start.min(fold.range.start);
        changed.end = changed.end.max(fold.range.end);
    }
    RopeEdit {
        old: changed.clone(),
        new: changed,
    }
}

/// The anchors of a text's buffer lines: each line break's offset, and its length for the last.
fn anchors(text: &str) -> Vec<usize> {
    text.match_indices('\n')
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect()
}

fn block(line: usize, height: u32) -> Block {
    Block {
        line,
        height,
        key: line as u64,
    }
}

#[test]
fn a_blocks_row_comes_after_its_lines_last_row() {
    let rope = Rope::from("aaaa bbbb cccc\nx\ny");
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    assert!(map.set_blocks(0..3, &[block(0, 2), block(2, 1)]).is_some());
    let display = map.snapshot();
    let wrap = WrapSnapshot::new(&display, 11);
    assert_eq!(
        shown(&wrap, &display),
        [
            Shown::Text(0, 0, 0, true),
            Shown::Text(10, 0, 10, false),
            Shown::Block(2),
            Shown::Text(15, 1, 0, false),
            Shown::Text(17, 2, 0, false),
            Shown::Block(1),
        ]
    );
    assert_eq!((wrap.row_count(), wrap.y_count()), (4, 6));
    assert_eq!(wrap.y_of(2), 3, "the row after the block");
    assert_eq!(wrap.at_y(2), AtY::Block { row: 1 });
}

#[test]
fn a_fold_over_a_blocks_line_break_hides_it_and_one_after_shows_it() {
    let text = "head\nbody\nnext\n";
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_blocks(0..4, &[block(1, 3), block(2, 1)]);
    // `\nbody` folded: body's line break shows, so its block does, below `head ▼`.
    assert!(map.fold(4..9, " ▼"));
    let display = map.snapshot();
    let wrap = WrapSnapshot::unwrapped(&display);
    assert_eq!(wrap.block_rows(), 2);
    // `\nbody\nnext` folded: body's line break is hidden, next's shows.
    assert!(map.unfold(4..9));
    assert!(map.fold(4..14, " ▼"));
    let display = map.snapshot();
    let wrap = WrapSnapshot::unwrapped(&display);
    assert_eq!(wrap.block_rows(), 1);
    assert_eq!(
        shown(&wrap, &display),
        [
            Shown::Text(0, 0, 0, false),
            Shown::Block(1),
            Shown::Text(15, 1, 0, false)
        ]
    );
}

#[test]
fn provisional_rows_count_the_blocks_row() {
    let text = "a\nb\nc\nd\ne\nf\n";
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_blocks(0..7, &[block(2, 2), block(6, 1)]);
    let display = map.snapshot();
    let provisional = WrapSnapshot::provisional(&display, Fit::new(20, WrapRule::Words));
    assert_eq!(provisional.y_count(), 7 + 2);
    assert_eq!(
        shown(
            &WrapSnapshot::provisional(&display, Fit::UNWRAPPED),
            &display
        ),
        shown(&WrapSnapshot::unwrapped(&display), &display),
        "rows that do not wrap are exact at once"
    );
}

#[test]
fn a_provisional_row_where_two_folds_meet_goes_on_with_its_line() {
    let rope = Rope::from("\nb\nc");
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    assert!(map.fold(1..3, " ▼"));
    let before = map.snapshot();
    let wrap = WrapSnapshot::unwrapped(&before);
    // The fold of the first line break meets the one after it: offset 1, where they meet,
    // reads as column 0 of the line that starts at 0, but no line starts there.
    assert!(map.fold(0..1, " ▼"));
    let after = map.snapshot();
    assert_eq!(after.row_count(), 1);
    let edit = changed(&before, &after, 0..1);
    let (spent, stale) = wrap.edited_within(&before, &after, &edit, &mut 0);
    assert!(stale.is_some(), "provisional");
    assert_eq!(
        spent.tree.summary().lines,
        1,
        "a line, its provisional row going on"
    );
    // The next edit reads its rows by the display's lines.
    let before = after;
    let range = map.set_blocks(0..2, &[block(1, 1)]).expect("a block set");
    let after = map.snapshot();
    let edit = changed(&before, &after, range);
    let fresh = WrapSnapshot::unwrapped(&after);
    let edited = spent.edited(&before, &after, &edit);
    assert_eq!(edited.tree.summary(), fresh.tree.summary());
}

/// One change to a text, its folds or its blocks.
#[derive(Clone, Debug)]
enum Change {
    Blocks(usize, usize, Vec<(usize, u32)>),
    Fold(usize, usize),
    Unfold(usize, usize),
    Edit(usize, usize, String),
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        (
            0usize..12,
            0usize..12,
            prop::collection::vec((0usize..12, 0u32..50), 0..4)
        )
            .prop_map(|(a, b, blocks)| Change::Blocks(a, b, blocks)),
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Change::Fold(a, b)),
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Change::Unfold(a, b)),
        (any::<usize>(), 0usize..6, "[ab \n]{0,5}")
            .prop_map(|(at, len, text)| Change::Edit(at, len, text)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn rows_with_blocks_follow_sets_folds_and_edits_as_a_reference(
        text in "[ab \n日]{0,50}",
        changes in prop::collection::vec(change(), 1..8),
        columns in prop_oneof![Just(None), (10usize..24).prop_map(Some)],
        budget in 0usize..40,
        row in 1usize..40,
    ) {
        // Pixels a row of text; a block's row is as tall as the block.
        let weights = Weights { row, scaled: row };
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let mut plain = DisplayMap::new(&rope, TabWidth::new(4));
        // The blocks as the model has them: anchor and height.
        let mut model: Vec<(usize, u16)> = Vec::new();
        let mut wrap = wrap_of(&map.snapshot(), columns);
        // The same rows, each change read within `budget` bytes: past it, provisional.
        let mut budgeted = wrap.clone();
        for change in changes {
            let bounds: Vec<usize> =
                text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
            let at = |n: usize| bounds[n % bounds.len()];
            let before = map.snapshot();
            let edit = match change {
                Change::Blocks(a, b, blocks) => {
                    let lines = a.min(b)..a.max(b);
                    let blocks: Vec<Block> =
                        blocks.iter().map(|&(line, height)| block(line, height)).collect();
                    let line_anchors = anchors(&text);
                    let Some(range) = map.set_blocks(lines.clone(), &blocks) else {
                        continue;
                    };
                    let in_lines = |anchor: &usize| {
                        line_anchors
                            .iter()
                            .position(|at| at == anchor)
                            .is_some_and(|line| lines.contains(&line))
                    };
                    model.retain(|(anchor, _)| !in_lines(anchor));
                    for block in &blocks {
                        if let Some(&anchor) = line_anchors.get(block.line)
                            && lines.contains(&block.line)
                            && block.height > 0
                        {
                            model.retain(|(at, _)| *at != anchor);
                            model.push((anchor, u16::try_from(block.height).unwrap()));
                        }
                    }
                    changed(&before, &map.snapshot(), range)
                }
                Change::Fold(a, b) | Change::Unfold(a, b) => {
                    let range = at(a).min(at(b))..at(a).max(at(b));
                    let done = match change {
                        Change::Fold(..) => {
                            plain.fold(range.clone(), " ▼");
                            map.fold(range.clone(), " ▼")
                        }
                        _ => {
                            plain.unfold(range.clone());
                            map.unfold(range.clone())
                        }
                    };
                    if !done {
                        continue;
                    }
                    changed(&before, &map.snapshot(), range)
                }
                Change::Edit(start, len, insert) => {
                    let start = at(start);
                    let end = bounds
                        .iter()
                        .copied()
                        .find(|&bound| bound >= (start + len).min(text.len()))
                        .unwrap_or(text.len());
                    text.replace_range(start..end, &insert);
                    let edit = rope.replace(start..end, &insert);
                    map.sync_replaced(&rope, &edit, start..end, insert.len(), EditKind::Spliced);
                    plain.sync_replaced(&rope, &edit, start..end, insert.len(), EditKind::Spliced);
                    let delta = insert.len() as isize - (end - start) as isize;
                    model.retain(|(anchor, _)| *anchor < start || *anchor >= end);
                    for (anchor, _) in &mut model {
                        if *anchor >= end {
                            *anchor = anchor.checked_add_signed(delta).unwrap();
                        }
                    }
                    edit
                }
            };
            let after = map.snapshot();
            model.sort_unstable();
            let kept: Vec<(usize, u16)> =
                after.blocks_from(0).map(|block| (block.anchor, block.height)).collect();
            prop_assert_eq!(&kept, &model, "the blocks follow as the model says");
            wrap = wrap.edited(&before, &after, &edit);
            let mut left = budget;
            budgeted = budgeted.edited_within(&before, &after, &edit, &mut left).0;
            // Provisional rows wrap nothing, but count each shown block's row and pixels at once,
            // and end as many lines as the display has.
            prop_assert_eq!(budgeted.tree.summary().lines, after.row_count(), "provisional lines");
            prop_assert_eq!(budgeted.block_rows(), wrap.block_rows(), "provisional");
            prop_assert_eq!(
                budgeted.tree.summary().block_px,
                wrap.tree.summary().block_px,
                "provisional pixels"
            );
            let fresh = wrap_of(&after, columns);
            let expected = reference(&wrap_of(&plain.snapshot(), columns), &after, &model);
            prop_assert_eq!(shown(&fresh, &after), expected.clone(), "from scratch");
            prop_assert_eq!(shown(&wrap, &after), expected, "kept through the changes");
            prop_assert_eq!(wrap.tree.summary(), fresh.tree.summary());
            // Pixels and rows both ways (ADR 0246), kept rows as those from scratch.
            let tops = check(&wrap, &after, weights)?;
            prop_assert_eq!(check(&fresh, &after, weights)?, tops, "pixels kept through the changes");
            check(&budgeted, &after, weights)?;
            // y and row both ways; no offset is in a block's row.
            for row in 0..wrap.row_count() {
                prop_assert_eq!(wrap.at_y(wrap.y_of(row)), AtY::Text(row));
            }
            let bounds = text.char_indices().map(|(at, _)| at).chain([text.len()]);
            for offset in bounds {
                let row = wrap.row_of(&after, offset.min(after.len()));
                prop_assert_eq!(wrap.at_y(wrap.y_of(row)), AtY::Text(row));
            }
        }
    }
}
