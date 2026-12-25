//! Where the key list goes and how it reads (ADR 0117, step 6): where a completion's float
//! opens, as large as what it lists, its groups in columns under their titles, its pages in a
//! float of one size, names cut to their column, and never with a menu.
//!
//! Must not depend on: key presses or commands; these lay out lists made here.

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily, FrameSize};
use oso_core::minibuffer::Kind;
use oso_render::{Face, InFloat, PaneRows};

use super::{CHROME, KeyList, cells_of};
use crate::dispatch::{KeyListEntry, KeyListShown};

/// The tiled area of a frame of 40 rows of 120 columns.
const ANCHOR: CellRect = CellRect {
    row: 1,
    column: 4,
    rows: 40,
    columns: 120,
};

fn entry(group: &'static str, keys: &[&str], name: &str) -> KeyListEntry {
    KeyListEntry {
        keys: keys.iter().map(|&key| key.to_owned()).collect(),
        name: name.to_owned(),
        more: false,
        group,
    }
}

/// `count` entries of `group`, each `key` and its number, named by as many cells as `name`.
fn many(group: &'static str, key: &str, count: usize, name: usize) -> Vec<KeyListEntry> {
    (0..count)
        .map(|i| entry(group, &[&format!("{key}{i}")], &"n".repeat(name)))
        .collect()
}

/// `C-x`'s list of `entries`, on `page`.
fn list(entries: Vec<KeyListEntry>, page: usize) -> KeyListShown {
    KeyListShown::of_entries(("C-x", "Files, buffers, windows"), entries, page)
}

/// What `keys` says, each pane's rows by its first cell, and the rows its words are on.
fn said(keys: &KeyList<'_>) -> Vec<(CellRect, Vec<String>)> {
    let words = keys.words();
    (words.0.iter())
        .map(|words| {
            let rows = (words.spans.iter())
                .map(|spans| spans.iter().map(|span| span.text).collect())
                .collect();
            (words.cells, rows)
        })
        .collect()
}

#[test]
fn it_opens_where_a_completions_float_does_and_is_as_large_as_its_list() {
    let shown = list(many("Files", "a", 3, 8), 0);
    let keys = KeyList::placed(ANCHOR, &shown).unwrap();
    // A completion's top is a seventh of 40 rows down, from row 1.
    assert_eq!(keys.outer.row, 6);
    assert_eq!(keys.outer.rows, 3 + CHROME);
    // As wide as its title, and centred.
    let title = cells_of("C-x  Files, buffers, windows");
    assert_eq!(keys.outer.columns, title + 6);
    let left = keys.outer.column - ANCHOR.column;
    let right = ANCHOR.columns - left - keys.outer.columns;
    assert!(left.abs_diff(right) <= 1, "{left} {right}");
}

#[test]
fn a_tall_list_moves_up_to_stay_a_row_in_from_its_anchors_edge() {
    let small = CellRect { rows: 24, ..ANCHOR };
    let shown = list(many("Files", "a", 200, 30), 0);
    let keys = KeyList::placed(small, &shown).unwrap();
    assert_eq!(keys.outer.row, small.row + 1);
    assert_eq!(keys.outer.rows, small.rows - 2);
    assert!(keys.outer.column >= small.column + 2);
}

#[test]
fn its_groups_go_down_columns_under_their_titles() {
    let mut entries = many("Files", "a", 5, 4);
    entries.extend(many("Windows", "b", 4, 4));
    entries.push(entry("Git", &["g"], "git status"));
    entries.push(entry("Other", &["u"], "undo"));
    let shown = list(entries, 0);
    let keys = KeyList::placed(ANCHOR, &shown).unwrap();
    let said = said(&keys);
    assert_eq!(said[0].1, ["C-x  Files, buffers, windows"]);
    assert_eq!(said[1].1[0], "Files");
    assert_eq!(said[1].1[1], "a0  nnnn");
    assert_eq!(said[1].1.len(), 6);
    assert_eq!(said[2].1[0], "Windows");
    // A group of one is with the others, first.
    assert_eq!(said[3].1[0], "Other");
    assert_eq!(said[3].1[1..], ["g  git status", "u  undo"]);
    assert_eq!(said.last().unwrap().1, ["C-g leave"]);
    // The columns are side by side, under the title and a blank row.
    assert!(said[1..4].iter().all(|(cells, _)| cells.row == 9));
    assert!(said[1].0.column + said[1].0.columns < said[2].0.column);
}

#[test]
fn a_short_list_has_no_titles() {
    let mut entries = many("Files", "a", 3, 4);
    entries.extend(many("Windows", "b", 5, 4));
    let shown = list(entries, 0);
    let keys = KeyList::placed(ANCHOR, &shown).unwrap();
    let said = said(&keys);
    assert_eq!(said.len(), 3, "the title, one column and its keys");
    assert_eq!(said[1].1[0], "a0  nnnn");
    assert_eq!(said[1].1.len(), 8);
}

#[test]
fn what_does_not_fit_is_on_pages_of_one_size_that_go_round() {
    let small = CellRect {
        rows: 16,
        columns: 60,
        ..ANCHOR
    };
    let entries = many("Files", "a", 60, 16);
    let mut listed = Vec::new();
    let mut outer = None;
    let mut pages = 0;
    loop {
        let shown = list(entries.clone(), pages);
        let keys = KeyList::placed(small, &shown).unwrap();
        assert_eq!(*outer.get_or_insert(keys.outer), keys.outer, "one size");
        let said = said(&keys);
        let last = &said.last().unwrap().1[0];
        if pages > 0 && last.starts_with("C-h next page, 1 of") {
            break;
        }
        pages += 1;
        assert!(
            last.starts_with(&format!("C-h next page, {pages} of")),
            "{last}"
        );
        let columns = &said[1..said.len() - 1];
        listed.extend(columns.iter().flat_map(|(_, rows)| rows.clone()));
    }
    assert!(pages > 1);
    assert_eq!(listed.len(), 60, "each entry on one page: {listed:?}");
}

#[test]
fn its_keys_end_at_one_column_in_a_face_of_their_own() {
    let shown = list(
        vec![
            entry("Edit", &["C-a", "b"], "both"),
            entry("Edit", &["x"], "one"),
        ],
        0,
    );
    let keys = KeyList::placed(ANCHOR, &shown).unwrap();
    assert_eq!(said(&keys)[1].1, ["C-a b  both", "    x  one"]);
    let words = keys.words();
    let faces = |pane: usize, row: usize| -> Vec<(&str, Face)> {
        (words.0[pane].spans[row].iter())
            .filter(|span| !span.text.trim().is_empty())
            .map(|span| (span.text, span.face))
            .collect()
    };
    assert_eq!(faces(0, 0)[0], ("C-x", Face::KeyListKey), "the keys typed");
    let both = [
        ("C-a", Face::KeyListKey),
        ("b", Face::KeyListKey),
        ("both", Face::Text),
    ];
    assert_eq!(faces(1, 0), both);
}

#[test]
fn its_own_keys_are_on_its_last_row() {
    let shown = list(many("Files", "a", 3, 8), 0);
    let keys = KeyList::placed(ANCHOR, &shown).unwrap();
    let words = keys.words();
    let hint = words.0.last().unwrap();
    assert!(matches!(hint.rows, PaneRows::InFloat(InFloat::ViewKeys)));
    assert_eq!(hint.cells, keys.edge);
    assert_eq!(hint.cells.row, keys.outer.row + keys.outer.rows - 1);
}

#[test]
fn a_long_name_is_cut_to_the_room_and_what_leads_on_is_marked() {
    let narrow = CellRect {
        columns: 40,
        ..ANCHOR
    };
    let mut long = entry("Files", &["a"], &"x".repeat(200));
    long.more = true;
    let shown = list(vec![long, entry("Files", &["b"], "short")], 0);
    let keys = KeyList::placed(narrow, &shown).unwrap();
    let said = said(&keys);
    let (cells, rows) = &said[1];
    assert!(cells.columns <= 30);
    assert_eq!(cells_of(&rows[0]), cells.columns);
    assert!(rows[0].ends_with("x… ›"), "{}", rows[0]);
    assert_eq!(rows[1], "b  short");
}

#[test]
fn an_anchor_with_no_room_shows_none() {
    let shown = list(many("Files", "a", 3, 8), 0);
    for (rows, columns) in [(8, 120), (40, 29), (0, 0)] {
        let anchor = CellRect {
            rows,
            columns,
            ..ANCHOR
        };
        assert!(
            KeyList::placed(anchor, &shown).is_none(),
            "{rows}x{columns}"
        );
    }
    assert!(KeyList::placed(ANCHOR, &list(Vec::new(), 0)).is_none());
}

#[test]
fn a_menu_or_a_prompt_hides_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\n"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 84,
    });
    let shown = list(many("Files", "a", 3, 8), 0);
    assert!(KeyList::of(&editor, Some(&shown), true).is_none());
    assert!(KeyList::of(&editor, None, false).is_none());
    let keys = KeyList::of(&editor, Some(&shown), false).unwrap();
    assert_eq!(keys.anchor, editor.float_anchor(FloatFamily::Completion));
    (editor.open_prompt("Say: ", Kind::Text { history: None })).unwrap();
    assert!(editor.prompt().is_some());
    assert!(KeyList::of(&editor, Some(&shown), false).is_none());
}
