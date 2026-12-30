//! Tests of a list whose selected row shows whole (ADR 0361): the float has room for it in every window, and a list
//! with no such row, or with one that fits, is as it was.
//!
//! Must not depend on: threads or the file system; the rows are made up.

use std::sync::Arc;

use crate::complete::{Candidate, ShownRow};
use crate::editor::Editor;
use crate::frame::FrameSize;
use crate::minibuffer::Kind;

const LONG: &str =
    "cmake --build cmake-build-debug && ctest --test-dir cmake-build-debug --output-on-failure";
const NOTE: &str = "Debug, may get packages";

fn listing(rows: usize, columns: usize, texts: &[&str], whole: bool) -> Editor {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns });
    let kind = Kind::Text {
        history: Some("compile"),
    };
    let id = editor.open_prompt("Run in ~/src/shop: ", kind).unwrap();
    let items: Arc<[Candidate]> = (texts.iter())
        .map(|text| Candidate::new(*text, "", NOTE))
        .map(|one| {
            if whole {
                one.whole_when_selected()
            } else {
                one
            }
        })
        .collect();
    assert!(editor.list_under_text(id, items, true));
    editor
}

/// The rows of the list, as `place` or `place+line`.
fn shown(editor: &Editor) -> Vec<String> {
    let (candidates, _) = editor.prompts.last().unwrap().completion.as_ref().unwrap();
    let mut last = 0;
    (candidates.shown_rows(editor.candidate_rows()).iter())
        .map(|row| match row {
            ShownRow::Title(title) => (*title).to_owned(),
            ShownRow::Candidate(place, _) => {
                last = *place;
                place.to_string()
            }
            ShownRow::More(line, _) => format!("{last}+{line}"),
        })
        .collect()
}

#[test]
fn the_selected_row_unfolds_and_the_list_keeps_its_height() {
    let mut editor = listing(42, 100, &[LONG, LONG, LONG], true);
    assert_eq!(shown(&editor), ["0", "0+1", "0+2", "1", "2"]);
    let float = editor.prompt_layout().unwrap().regions.outer;
    editor.move_completion(1).unwrap();
    assert_eq!(shown(&editor), ["0", "1", "1+1", "1+2", "2"]);
    assert_eq!(editor.prompt_layout().unwrap().regions.outer, float);
}

#[test]
fn a_row_that_fits_and_a_list_without_such_rows_are_as_they_were() {
    for columns in [40, 60, 80, 120, 240] {
        for texts in [&["just ci", "just test"][..], &["make"]] {
            let (with, without) = (
                listing(42, columns, texts, true),
                listing(42, columns, texts, false),
            );
            if columns >= 80 {
                assert_eq!(shown(&with), shown(&without), "{columns}");
                assert_eq!(with.prompt_layout(), without.prompt_layout(), "{columns}");
            }
        }
        let without = listing(42, columns, &[LONG, LONG], false);
        assert_eq!(shown(&without), ["0", "1"], "{columns}");
    }
}

/// The selected row's last line, which has the annotation, is in view wherever the list has a row at all.
#[test]
fn the_selected_row_is_in_view_in_every_window() {
    let many = [LONG; 15];
    for rows in 1..40 {
        for columns in (1..130).step_by(3) {
            for texts in [&many[..], &many[..1]] {
                let mut editor = listing(rows, columns, texts, true);
                for last in [false, true] {
                    editor.select_completion_end(last).unwrap();
                    let room = editor.candidate_rows();
                    let list = editor.prompt_layout().unwrap().regions.candidates;
                    if room == 0 || list.columns == 0 {
                        continue;
                    }
                    let seen = shown(&editor);
                    let (candidates, _) =
                        editor.prompts.last().unwrap().completion.as_ref().unwrap();
                    let place = candidates.selected().unwrap();
                    let end = match candidates.unfolded() {
                        Some(more) if more > 0 => format!("{place}+{more}"),
                        _ => place.to_string(),
                    };
                    assert!(seen.len() <= room, "{rows} x {columns}: {seen:?}");
                    assert!(
                        seen.contains(&end),
                        "{rows} x {columns}: no {end} in {seen:?}"
                    );
                }
            }
        }
    }
}
