//! Tests of a buffer's blocks (ADR 0250): where a line's anchor is, how a set replaces a
//! stretch's blocks, and how blocks follow edits.
//!
//! Must not depend on: windows or the renderer.

use super::*;
use crate::display_map::{EditKind, TabWidth};
use crate::rope::Rope;

fn block(line: usize, height: u32, key: u64) -> Block {
    Block { line, height, key }
}

/// The blocks of `map` as (anchor, height, key).
fn placed(map: &DisplayMap) -> Vec<(usize, u16, u64)> {
    map.snapshot()
        .blocks_from(0)
        .map(|block| (block.anchor, block.height, block.key))
        .collect()
}

fn map_of(text: &str) -> (Rope, DisplayMap) {
    let rope = Rope::from(text);
    let map = DisplayMap::new(&rope, TabWidth::new(4));
    (rope, map)
}

#[test]
fn a_lines_anchor_is_its_line_break_or_the_buffers_end() {
    let (_, mut map) = map_of("ab\r\ncd\n\nlast");
    let range = map.set_blocks(
        0..4,
        &[
            block(0, 1, 1),
            block(1, 2, 2),
            block(2, 3, 3),
            block(3, 4, 4),
        ],
    );
    assert_eq!(range, Some(0..12));
    assert_eq!(placed(&map), [(2, 1, 1), (6, 2, 2), (7, 3, 3), (12, 4, 4)]);
    let display = map.snapshot();
    assert!(display.has_blocks());
    assert_eq!(display.block_revision(), 1);
    // Each display line's block, by where the line ends.
    assert_eq!(
        display.block_below(0, 4).map(|b| b.key),
        Some(1),
        "past `\\r\\n`"
    );
    assert_eq!(
        display.block_below(2, 8).map(|b| b.key),
        Some(3),
        "an empty line"
    );
    assert_eq!(
        display.block_below(3, 12).map(|b| b.key),
        Some(4),
        "the last line"
    );
}

#[test]
fn the_empty_last_line_after_a_line_break_has_the_buffers_end() {
    let (_, mut map) = map_of("a\n");
    map.set_blocks(0..2, &[block(0, 1, 0), block(1, 1, 1)]);
    assert_eq!(placed(&map), [(1, 1, 0), (2, 1, 1)]);
}

#[test]
fn a_set_replaces_its_lines_blocks_and_keeps_the_rest() {
    let (_, mut map) = map_of("a\nb\nc\nd\n");
    map.set_blocks(0..5, &[block(0, 1, 0), block(2, 1, 2), block(3, 1, 3)]);
    // Lines 1 and 2: line 2's goes, line 1 gets one, the last of two on it, its height clamped.
    let tall = MAX_BLOCK_HEIGHT + 999;
    let range = map.set_blocks(
        1..3,
        &[block(1, 1, 10), block(1, tall, 11), block(3, 1, 99)],
    );
    assert_eq!(range, Some(2..6));
    assert_eq!(placed(&map), [(1, 1, 0), (3, u16::MAX, 11), (7, 1, 3)]);
    assert_eq!(
        map.set_blocks(1..3, &[block(1, tall, 11)]),
        None,
        "nothing changed"
    );
    assert_eq!(map.snapshot().block_revision(), 2);
    assert_eq!(
        map.set_blocks(0..9, &[block(0, 0, 0)]).map(|_| ()),
        Some(())
    );
    assert!(
        !map.snapshot().has_blocks(),
        "a block of no pixels is left out"
    );
}

#[test]
fn blocks_follow_edits_and_go_with_their_line_break() {
    let (mut rope, mut map) = map_of("ab\ncd\nef");
    map.set_blocks(0..3, &[block(0, 1, 0), block(1, 1, 1), block(2, 1, 2)]);
    let edit =
        |rope: &mut Rope, map: &mut DisplayMap, range: std::ops::Range<usize>, text: &str| {
            let done = rope.replace(range.clone(), text);
            map.sync_replaced(rope, &done, range, text.len(), EditKind::Spliced);
        };
    // Typed at the end of the first line: its block stays below it.
    edit(&mut rope, &mut map, 2..2, "x\ny");
    assert_eq!(rope.to_string(), "abx\ny\ncd\nef");
    assert_eq!(placed(&map), [(5, 1, 0), (8, 1, 1), (11, 1, 2)]);
    // The second line's break deleted: its block goes, the third's moves.
    edit(&mut rope, &mut map, 8..9, "");
    assert_eq!(placed(&map), [(5, 1, 0), (10, 1, 2)]);
    // Appended at the end: the last line's block stays at the end.
    edit(&mut rope, &mut map, 10..10, "!");
    assert_eq!(placed(&map), [(5, 1, 0), (11, 1, 2)]);
    // A replacement over the first line's break drops it.
    edit(&mut rope, &mut map, 4..6, "zz");
    assert_eq!(placed(&map), [(11, 1, 2)]);
}

#[test]
fn no_debug_tells_where_blocks_are() {
    let (_, mut map) = map_of("secret\nline\n");
    map.set_blocks(0..2, &[block(1, 3, 77)]);
    let debug = format!("{:?} {:?}", map.snapshot().blocks, block(1234, 3, 77));
    assert!(!debug.contains("1234") && !debug.contains("11"), "{debug}");
}
