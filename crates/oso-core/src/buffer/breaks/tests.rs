//! Tests of a buffer's breakpoints through edits, undo and a load (ADR 0371), whatever else follows
//! the buffer.
//!
//! Must not depend on: `window`, `editor` or `command`.

use proptest::prelude::*;

use super::*;
use crate::buffer::Replacement;
use crate::display_map::TabWidth;
use crate::load::{Builder, LoadSnapshot};
use crate::undo::{Direction, Opening};

pub(super) const CODE: &str = "fn a() {\n    one();\n    two();\n}\n";

pub(super) fn edit(buffer: &mut Buffer, edits: &[(std::ops::Range<usize>, &str)]) {
    let edits: Vec<Replacement<'_>> = (edits.iter())
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    if let Some(staged) = buffer.stage_edits(&edits).unwrap() {
        buffer.commit_edit(staged, Opening::New(None), None);
    }
}

pub(super) fn loaded(text: &str) -> LoadSnapshot {
    let mut builder = Builder::new(None, TabWidth::default());
    builder.push_text(text);
    LoadSnapshot {
        done: true,
        ..builder.snapshot()
    }
}

#[test]
fn breakpoints_follow_edits_undo_and_redo_in_a_buffer_nothing_else_follows() {
    let mut buffer = Buffer::from_text("t", CODE);
    assert_eq!(buffer.toggle_breakpoint(2), Some(true));
    assert_eq!(buffer.toggle_breakpoint(1), Some(true));
    assert_eq!(buffer.toggle_breakpoint(99), None);
    // Two cursors.
    edit(&mut buffer, &[(0..0, "// a\n"), (9..9, "\n")]);
    assert_eq!(buffer.breakpoints(), [3, 4]);
    buffer.cross_whole(Direction::Undo).unwrap();
    assert_eq!(buffer.breakpoints(), [1, 2]);
    buffer.cross_whole(Direction::Redo).unwrap();
    assert_eq!(buffer.breakpoints(), [3, 4]);
}

#[test]
fn a_breakpoint_set_while_an_undo_goes_on_is_found_by_its_line() {
    let mut buffer = Buffer::from_text("t", CODE);
    edit(&mut buffer, &[(0..0, "// a\n// b\n")]);
    let mut staged = buffer.stage_crossing(Direction::Undo).unwrap();
    assert_eq!(buffer.toggle_breakpoint(4), Some(true));
    let mut budget = crate::buffer::sliced::Budget::new(usize::MAX, None, crate::buffer::PIECE);
    assert!((buffer.apply_slice(&mut staged, &mut budget, &mut Vec::new())).unwrap());
    assert!(buffer.commit_crossing(staged).is_ok());
    assert_eq!(buffer.breakpoints(), [2]);
}

#[test]
fn a_load_finds_the_lines_in_its_text_and_loses_those_that_are_gone() {
    let mut buffer = Buffer::from_text("t", CODE);
    buffer.toggle_breakpoint(1);
    buffer.toggle_breakpoint(3);
    let part = LoadSnapshot {
        done: false,
        ..loaded("x")
    };
    let whole = buffer.kept_breakpoints();
    buffer.apply_load(part);
    assert_eq!(buffer.kept_breakpoints(), whole, "as in the text before");
    assert_eq!(buffer.breakpoints(), [1, 3], "more is to come");
    buffer.apply_load(loaded("x\ny\n    one();\nz"));
    assert_eq!(buffer.breakpoints(), [2, 3]);
    assert!(!buffer.is_lost_breakpoint(2) && buffer.is_lost_breakpoint(3));
    let built = buffer.lines_as_built(&[2, 3]);
    assert_eq!(built, [Err(Unplaced::NoText), Err(Unplaced::Lost)]);
    // The text it was set in is back.
    buffer.apply_load(loaded(CODE));
    assert_eq!(buffer.breakpoints(), [1, 3]);
    assert!(!buffer.is_lost_breakpoint(3));
}

#[test]
fn an_internal_buffer_has_no_breakpoints() {
    let mut internal = Buffer::internal("*list*");
    assert_eq!(internal.toggle_breakpoint(0), None);
}

proptest! {
    /// Lines that each read as no other stay under their breakpoints through any edits that leave
    /// them alone, there and back.
    #[test]
    fn breakpoints_stay_on_their_lines(
        rows in prop::collection::btree_set(0usize..20, 1..8),
        steps in prop::collection::vec((0usize..400, "[xy \n]{0,5}", any::<bool>()), 1..12),
    ) {
        let code: String = (0..20).map(|row| format!("  line {row:02}\n")).collect();
        let mut buffer = Buffer::from_text("t", &code);
        for row in &rows {
            prop_assert_eq!(buffer.toggle_breakpoint(*row), Some(true));
        }
        let holds = |buffer: &Buffer| {
            let text = buffer.text().to_string();
            let now: Vec<usize> = (rows.iter())
                .map(|row| text.lines().position(|line| line.contains(&format!("line {row:02}"))).unwrap())
                .collect();
            prop_assert_eq!(buffer.breakpoints(), &now[..], "{}", text);
            Ok(())
        };
        for (at, new, twice) in &steps {
            // Only at a line's start or end, where no line is cut in two.
            let text = buffer.text().clone();
            let place = |at: usize| {
                let row = at % text.line_count();
                if at.is_multiple_of(2) { text.line_start(row) } else { text.line_end(row) }
            };
            let (first, second) = (place(*at), place(at / 3));
            let mut edits = vec![(first..first, &new[..])];
            if *twice && second != first {
                edits.push((second..second, &new[..]));
                edits.sort_by_key(|(range, _)| range.start);
            }
            edit(&mut buffer, &edits);
            holds(&buffer)?;
        }
        while buffer.cross_whole(Direction::Undo).is_ok() {
            holds(&buffer)?;
        }
        while buffer.cross_whole(Direction::Redo).is_ok() {
            holds(&buffer)?;
        }
    }
}
