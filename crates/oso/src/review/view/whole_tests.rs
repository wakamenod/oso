//! The two panes showing whole files (ADR 0201): every unchanged line, no hunk header or gap.
//!
//! Must not depend on: `app`, `dispatch` or winit; these lay out readings made here.

use oso_core::review::RowKind;

use super::{file_of, numbered, reading_of};
use crate::review::view::section::tests::lines_of;

#[test]
fn the_panes_show_whole_files_with_no_hunk_header_or_gap() {
    // Lines 1 to 20, with 5 and 15 changed and line 11 gone from the new side.
    let old = numbered(20, &[]);
    let new: String = numbered(20, &[5, 15])
        .lines()
        .filter(|line| *line != "l11")
        .map(|line| format!("{line}\n"))
        .collect();
    let file = file_of(reading_of(old, new, b"a"));
    let sides = file.render_panes(usize::MAX, false);
    let (old, new) = (lines_of(&sides.old), lines_of(&sides.new));
    assert_eq!(old.len(), new.len(), "in step");
    let kinds: Vec<RowKind> = old.iter().map(|(_, kind)| *kind).collect();
    assert!(
        !kinds
            .iter()
            .any(|kind| matches!(kind, RowKind::Hunk { .. } | RowKind::Gap { .. })),
        "{kinds:?}"
    );
    let text = |pane: &[(String, RowKind)]| -> Vec<String> {
        pane.iter().skip(1).map(|(text, _)| text.clone()).collect()
    };
    let old_text = text(&old);
    let new_text = text(&new);
    // Every line of each side, in order, the removed line across a filler row.
    assert_eq!(old_text.len(), 20, "{old_text:?}");
    assert_eq!(old_text[0], " l1");
    assert_eq!(old_text[4], "-l5");
    assert_eq!(new_text[4], "+L5");
    assert_eq!(old_text[10], "-l11");
    assert_eq!(new_text[10], "", "a filler row across it");
    assert_eq!(old_text[19], " l20");
    assert_eq!(new_text[19], " l20");
}
