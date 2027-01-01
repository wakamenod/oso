//! Tests of the hints (ADR 0369) against a list of anchors and texts: what setting and showing a
//! line's hints leaves, how edits move or drop them, and which snapshots have them.
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use proptest::prelude::*;

use super::{Hint, MAX_HINT_BYTES, MAX_LINE_HINTS};
use crate::display_map::{DisplayMap, DisplayPoint, DisplaySnapshot, EditKind, TabWidth};
use crate::rope::Rope;

/// A hint as the model holds it: its anchor, its text and whether it shows.
type Held = (usize, String, bool);

pub(crate) fn hint(offset: usize, text: &str) -> Hint {
    Hint {
        offset,
        text: text.to_owned(),
    }
}

fn held(map: &DisplayMap) -> Vec<Held> {
    let hints = map.hints.from(0);
    hints
        .map(|(anchor, entry)| (anchor, entry.text().to_owned(), entry.shown))
        .collect()
}

fn row(snapshot: &DisplaySnapshot, line: usize) -> String {
    let clusters = snapshot.clusters(DisplayPoint::new(line, 0));
    clusters.map(|cluster| cluster.text).collect()
}

fn map(text: &str) -> DisplayMap {
    DisplayMap::new(&Rope::from(text), TabWidth::default())
}

#[test]
fn only_the_drawn_view_has_the_hints() {
    let mut map = map("let n = 1;\nlet m = n;\n");
    assert!(map.set_hints(0..2, &[hint(5, ": i32"), hint(16, ": i32")]));
    let (drawn, text) = (map.drawn(), map.snapshot());
    assert_eq!(row(&drawn, 0), "let n: i32 = 1;");
    assert_eq!(row(&drawn, 1), "let m: i32 = n;");
    assert_eq!(row(&text, 0), "let n = 1;");
    assert_eq!(drawn.row_count(), text.row_count());
    assert_eq!(drawn.offset_to_display_point(5), DisplayPoint::new(0, 10));
    assert_eq!(text.offset_to_display_point(5), DisplayPoint::new(0, 5));
    // The bytes are the buffer's in both.
    let read = |snapshot: &DisplaySnapshot| snapshot.text_in(0..10).collect::<String>();
    assert_eq!(read(&drawn), "let n = 1;");
    assert_eq!(read(&text), "let n = 1;");
    assert_eq!((drawn.hint_revision(), text.hint_revision()), (1, 0));
    // The same again changes nothing.
    assert!(!map.set_hints(0..2, &[hint(5, ": i32"), hint(16, ": i32")]));
    assert_eq!(map.drawn().hint_revision(), 1);
}

#[test]
fn a_line_keeps_the_hints_it_does_not_show() {
    let mut map = map("let n = 1;\nlet m = n;\n");
    map.set_hints(0..2, &[hint(5, ": i32"), hint(16, ": i32")]);
    assert!(map.show_hints(0..1, false));
    assert!(!map.show_hints(0..1, false));
    assert_eq!(row(&map.drawn(), 0), "let n = 1;");
    assert_eq!(row(&map.drawn(), 1), "let m: i32 = n;");
    assert!(map.show_hints(0..1, true));
    assert_eq!(row(&map.drawn(), 0), "let n: i32 = 1;");
}

#[test]
fn what_a_hint_may_not_hold_is_left_out() {
    let mut map = map("abc");
    for text in ["", "a\nb", "\t", "\u{202e}x", "x\u{200b}", "\u{7f}"] {
        assert!(!map.set_hints(0..1, &[hint(1, text)]), "{text:?}");
    }
    assert!(!map.set_hints(0..1, &[hint(1, &"x".repeat(MAX_HINT_BYTES + 1))]));
    // Past the text, and on another line than those asked for.
    assert!(!map.set_hints(0..1, &[hint(4, "x")]));
    assert!(!map.set_hints(1..2, &[hint(1, "x")]));
    // Several at one place, until they are too long.
    let long = "y".repeat(MAX_HINT_BYTES - 1);
    assert!(map.set_hints(0..1, &[hint(1, "a"), hint(1, &long), hint(1, "b")]));
    assert_eq!(held(&map), vec![(1, format!("a{long}"), true)]);
}

#[test]
fn a_line_has_so_many_hints_and_the_last_line_has_its_end() {
    let text = "x".repeat(MAX_LINE_HINTS + 5);
    let mut map = map(&format!("{text}\nab"));
    let all: Vec<Hint> = (0..text.len()).map(|at| hint(at, "h")).collect();
    map.set_hints(0..1, &all);
    assert_eq!(held(&map).len(), MAX_LINE_HINTS);
    let end = text.len() + 3;
    assert!(map.set_hints(1..2, &[hint(end, "end")]));
    assert_eq!(held(&map).len(), MAX_LINE_HINTS + 1);
    assert_eq!(row(&map.drawn(), 1), "abend");
}

#[test]
fn a_hint_goes_to_its_clusters_start() {
    // An accent and a line break of two bytes.
    let mut map = map("ae\u{301}x\r\ny");
    map.set_hints(0..1, &[hint(2, "<"), hint(6, ">")]);
    assert_eq!(
        held(&map),
        vec![(1, "<".to_owned(), true), (5, ">".to_owned(), true)]
    );
    assert_eq!(row(&map.drawn(), 0), "a<e\u{301}x>");
    assert_eq!(row(&map.drawn(), 1), "y");
}

#[test]
fn an_edit_that_leaves_a_hint_inside_a_cluster_shows_it_at_the_start() {
    // An accent with a line of its own joins `a` once the line break between them goes, and the
    // hint before it is then inside their cluster.
    let joined = |hints: &[Hint]| {
        let mut rope = Rope::from("ba\n\u{301}c");
        let mut map = DisplayMap::new(&rope, TabWidth::default());
        map.set_hints(0..2, hints);
        assert_eq!(map.hints.count(), hints.len());
        let edit = rope.replace(2..3, "");
        map.sync_replaced(&rope, &edit, 2..3, 0, EditKind::Spliced);
        assert_eq!(map.hints.count(), hints.len());
        map.drawn()
    };
    let drawn = joined(&[hint(3, "2"), hint(5, "3")]);
    assert_eq!(row(&drawn, 0), "b2a\u{301}3c");
    assert_eq!(drawn.offset_to_display_point(4), DisplayPoint::new(0, 4));
    // The first of several at one start.
    let drawn = joined(&[hint(1, "1"), hint(3, "2"), hint(5, "3")]);
    assert_eq!(row(&drawn, 0), "b1a\u{301}3c");
}

#[test]
fn no_debug_output_quotes_a_hint() {
    assert_eq!(format!("{:?}", hint(7, "secret")), "Hint { .. }");
}

/// The offsets of `lines` in `text`, its end among the last line's.
fn anchors(text: &str, lines: &Range<usize>) -> Range<usize> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let at = |line: usize| starts.get(line).copied().unwrap_or(text.len() + 1);
    at(lines.start)..at(lines.end)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn sets_shows_and_edits_leave_what_the_model_does(
        text in "[ab\n]{0,30}",
        ops in prop::collection::vec(
            (
                0..4usize,
                any::<usize>(),
                any::<usize>(),
                prop::collection::vec((any::<usize>(), "[xy]{0,2}"), 0..5),
                "[ab\n]{0,3}",
            ),
            0..12,
        ),
    ) {
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::default());
        let mut model: Vec<Held> = Vec::new();
        for (op, a, b, hints, inserted) in ops {
            let before = model.clone();
            if op == 0 {
                let (a, b) = (a % (text.len() + 1), b % (text.len() + 1));
                let range = a.min(b)..a.max(b);
                text.replace_range(range.clone(), &inserted);
                let edit = rope.replace(range.clone(), &inserted);
                map.sync_replaced(
                    &rope,
                    &edit,
                    range.clone(),
                    inserted.len(),
                    EditKind::Spliced,
                );
                model.retain(|(anchor, ..)| !range.contains(anchor));
                for (anchor, ..) in &mut model {
                    if *anchor >= range.end {
                        *anchor = *anchor + inserted.len() - range.len();
                    }
                }
            } else {
                let first = a % (rope.line_count() + 1);
                let lines = first..first + b % 3;
                let range = anchors(&text, &lines);
                let changed = if op == 1 {
                    for (anchor, _, shown) in &mut model {
                        if range.contains(anchor) {
                            *shown = b % 2 == 0;
                        }
                    }
                    map.show_hints(lines, b % 2 == 0)
                } else {
                    let hints: Vec<Hint> = hints
                        .iter()
                        .map(|(at, text_of)| hint(at % (text.len() + 2), text_of))
                        .collect();
                    model.retain(|(anchor, ..)| !range.contains(anchor));
                    let mut new: Vec<&Hint> = hints
                        .iter()
                        .filter(|hint| hint.offset <= text.len() && range.contains(&hint.offset))
                        .filter(|hint| !hint.text.is_empty())
                        .collect();
                    new.sort_by_key(|hint| hint.offset);
                    let mut joined: Vec<Held> = Vec::new();
                    for hint in new {
                        match joined.last_mut() {
                            Some(last) if last.0 == hint.offset => last.1.push_str(&hint.text),
                            _ => joined.push((hint.offset, hint.text.clone(), true)),
                        }
                    }
                    model.extend(joined);
                    model.sort_by_key(|(anchor, ..)| *anchor);
                    map.set_hints(lines, &hints)
                };
                prop_assert_eq!(changed, before != model);
            }
            prop_assert_eq!(held(&map), model.clone());
            prop_assert_eq!(map.hints.count(), model.len());
        }
    }
}
