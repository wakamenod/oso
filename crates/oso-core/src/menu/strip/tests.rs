//! A menu as one line.
//!
//! Must not depend on: `keymap`.

use std::sync::Arc;

use super::*;
use crate::menu::{Head, HeadAction, Open};

fn menu(strip: &[(usize, &str)]) -> Definition {
    let mut menu = Definition::new("steps", "Steps").unwrap();
    menu.add_group(Some("Step"), 1).unwrap();
    for key in ["n", "s", "q"] {
        menu.add_head(Head {
            keys: key.parse().unwrap(),
            label: format!("a long label of {key}"),
            action: HeadAction::Quit,
            stay: None,
            count: None,
        })
        .unwrap();
    }
    for (head, label) in strip {
        menu.add_to_strip(*head, label).unwrap();
    }
    menu
}

fn area(columns: usize) -> CellRect {
    CellRect {
        row: 2,
        column: 10,
        rows: 20,
        columns,
    }
}

#[test]
fn the_line_is_at_the_bottom_with_short_labels_and_the_key_to_all() {
    let layout = strip(&menu(&[(0, "next"), (1, "into")]), area(40));
    // ` n next  s into  ? all `
    assert_eq!((layout.outer.row, layout.outer.rows), (21, 1));
    assert_eq!((layout.outer.column, layout.outer.columns), (18, 23));
    let rows: Vec<_> = (layout.columns.iter())
        .map(|column| &column.rows[0])
        .map(|row| {
            (
                row.head,
                row.key.column,
                row.label.column,
                row.label.columns,
            )
        })
        .collect();
    assert_eq!(rows, [(0, 19, 21, 4), (1, 27, 29, 4)]);
    let whole = layout.quit.unwrap();
    assert_eq!((whole.column, whole.columns), (35, 5));
}

#[test]
fn a_narrow_line_leaves_its_last_heads_out_and_keeps_the_key_to_all() {
    let menu = menu(&[(0, "next"), (1, "into")]);
    let layout = strip(&menu, area(22));
    assert_eq!(layout.columns.len(), 1);
    assert_eq!(layout.quit.unwrap().columns, 5);
    let layout = strip(&menu, area(7));
    assert!(layout.columns.is_empty());
    assert!(layout.quit.is_some());
    for columns in 0..7 {
        let layout = strip(&menu, area(columns));
        assert!(layout.quit.is_none());
        assert!(layout.outer.columns <= columns);
    }
}

#[test]
fn a_menu_is_one_line_once_a_head_ran_until_the_person_asks_for_all() {
    let mut open = Open::new(Arc::new(menu(&[(0, "next")])));
    assert!(!open.is_strip());
    assert!(open.shrink());
    assert!(open.is_strip());
    assert!(!open.shrink(), "it is one already");
    assert!(open.flip_size());
    assert!(!open.is_strip());
    assert!(!open.shrink(), "the person asked for all of it");
    assert!(open.flip_size());
    assert!(open.is_strip());
}

#[test]
fn a_menu_that_names_no_heads_for_it_stays_whole() {
    let mut open = Open::new(Arc::new(menu(&[])));
    assert!(!open.shrink());
    assert!(!open.flip_size());
    assert!(!open.is_strip());
}
