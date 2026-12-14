//! Where the key list goes and how it reads (ADR 0117, step 6): at its anchor's bottom, in
//! columns down then across, a page line where it has more pages than rows, names cut to their
//! column, and never with a menu.
//!
//! Must not depend on: key presses or commands; these lay out lists made here.

use oso_core::buffer::Buffer;
use oso_core::display_map::text_clusters;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily, FrameSize};
use oso_core::minibuffer::Kind;
use oso_render::Span;

use super::{KeyListPlaced, KeyListSpans};
use crate::dispatch::{KeyListEntry, KeyListShown};

fn entry(key: &str, name: &str) -> KeyListEntry {
    KeyListEntry {
        key: key.to_owned(),
        name: name.to_owned(),
        more: name.starts_with('+'),
    }
}

/// `count` entries, `a0` to `a{count - 1}`, each naming a command of `name_cells` cells.
fn entries(count: usize, name_cells: usize) -> Vec<KeyListEntry> {
    (0..count)
        .map(|i| entry(&format!("a{i}"), &"n".repeat(name_cells)))
        .collect()
}

fn anchor(rows: usize, columns: usize) -> CellRect {
    CellRect {
        row: 2,
        column: 5,
        rows,
        columns,
    }
}

fn line_text(line: &[Span<'_>]) -> String {
    line.iter().map(|span| span.text).collect()
}

fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

#[test]
fn it_sits_on_its_anchors_bottom_a_column_in_from_each_side() {
    let anchor = anchor(40, 80);
    let shown = KeyListShown::of_entries(entries(6, 8), 0);
    let placed = KeyListPlaced::of(anchor, &shown).unwrap();
    assert_eq!(
        placed.outer.row + placed.outer.rows,
        anchor.row + anchor.rows
    );
    assert_eq!(placed.outer.column, anchor.column + 1);
    assert_eq!(placed.outer.columns, anchor.columns - 2);
    assert_eq!(placed.inner.column, placed.outer.column + 1);
    assert_eq!(placed.inner.columns, anchor.columns - 4);
    // `a0 → nnnnnnnn`, 13 cells, and a gap of 2: five columns in 76.
    assert_eq!((placed.columns, placed.rows, placed.pages), (5, 2, 1));
    assert_eq!(placed.outer.rows, 2, "no page line for one page");
}

#[test]
fn its_entries_go_down_then_across() {
    let shown = KeyListShown::of_entries(entries(6, 8), 0);
    let placed = KeyListPlaced::of(anchor(40, 80), &shown).unwrap();
    let key = |row, column| {
        placed
            .entry(shown.entries(), (row, column))
            .map(|e| e.key.as_str())
    };
    assert_eq!(key(0, 0), Some("a0"));
    assert_eq!(key(1, 0), Some("a1"));
    assert_eq!(key(0, 1), Some("a2"));
    assert_eq!(key(1, 2), Some("a5"));
    assert_eq!(key(0, 3), None);
}

#[test]
fn it_takes_a_quarter_of_its_anchors_rows_or_3_and_pages_the_rest() {
    // 20 rows: at most 5, of which the last says the page. `a10 → nnnnnnnn` is 14 cells: four
    // columns in 76.
    let shown = KeyListShown::of_entries(entries(100, 8), 0);
    let placed = KeyListPlaced::of(anchor(20, 80), &shown).unwrap();
    assert_eq!((placed.columns, placed.rows), (4, 4));
    assert_eq!(placed.outer.rows, 5);
    assert_eq!(placed.pages, 7);
    // 8 rows: still 3, as Q10 keeps.
    let placed = KeyListPlaced::of(anchor(8, 80), &shown).unwrap();
    assert_eq!((placed.rows, placed.outer.rows), (2, 3));
    assert_eq!(placed.pages, 13);
}

#[test]
fn its_pages_go_round_and_its_last_row_says_which() {
    let editor = editor(24, 84);
    let shown = KeyListShown::of_entries(entries(100, 8), -1);
    let mut page = String::new();
    let spans = KeyListSpans::of(&editor, (Some(&shown), &mut page), false).unwrap();
    let lines = spans.lines();
    let pages = spans.placed.pages;
    assert_eq!(
        spans.placed.page,
        pages - 1,
        "back from the first is the last"
    );
    assert_eq!(lines.len(), spans.placed.outer.rows);
    assert_eq!(
        line_text(lines.last().unwrap()),
        format!("{pages} of {pages} · C-h for more")
    );
    let first = line_text(lines[0]);
    let at = (pages - 1) * spans.placed.rows * spans.placed.columns;
    assert!(first.starts_with(&format!("a{at} → ")), "{first}");
}

#[test]
fn a_long_name_is_cut_to_its_column() {
    let mut list = entries(1, 8);
    list.push(entry("C-f", &"x".repeat(200)));
    let shown = KeyListShown::of_entries(list, 0);
    let editor = editor(24, 44);
    let mut page = String::new();
    let spans = KeyListSpans::of(&editor, (Some(&shown), &mut page), false).unwrap();
    let inner = spans.placed.inner.columns;
    for line in spans.lines() {
        let text = line_text(line);
        assert!(cells(&text) <= inner, "{text:?} in {inner}");
    }
    let long = spans
        .lines()
        .iter()
        .map(|line| line_text(line))
        .find(|t| t.contains("C-f"));
    assert!(long.unwrap().trim_end().ends_with('…'));
}

#[test]
fn a_menu_or_a_prompt_hides_it() {
    let mut editor = editor(24, 84);
    let shown = KeyListShown::of_entries(entries(3, 8), 0);
    let mut page = String::new();
    assert!(KeyListSpans::of(&editor, (Some(&shown), &mut page), true).is_none());
    assert!(KeyListSpans::of(&editor, (None, &mut page), false).is_none());
    let anchor = editor.float_anchor(FloatFamily::Card);
    let spans = KeyListSpans::of(&editor, (Some(&shown), &mut page), false).unwrap();
    assert_eq!(spans.placed.anchor, anchor);
    (editor.open_prompt("Say: ", Kind::Text { history: None })).unwrap();
    assert!(editor.prompt().is_some());
    assert!(KeyListSpans::of(&editor, (Some(&shown), &mut page), false).is_none());
}

fn editor(rows: usize, columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\n"));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}
