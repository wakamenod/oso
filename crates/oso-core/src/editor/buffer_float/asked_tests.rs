//! Tests of the room a call's questions' float keeps for its title and its keys (ADR 0353), in
//! windows of every height, as it opens and as the frame changes under it.
//!
//! Must not depend on: threads or the file system.

use super::LEAST_ASKED;
use super::tests::editor_with;
use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::frame::{
    Bound, FloatFamily, FloatPlace, FloatRegions, FrameSize, Percent, buffer_float_regions,
};

/// As tall as `rows` of text, as there is room.
fn place(rows: usize) -> FloatPlace {
    let of = |max| Bound {
        max,
        share: Percent::new(100),
        least: 1,
    };
    FloatPlace::Centred {
        columns: of(78),
        rows: of(rows),
    }
}

/// An editor of `height` rows with a float of `rows` rows of text, a call's questions' if `asked`.
fn opened(height: usize, rows: usize, asked: bool) -> (Editor, BufferId) {
    let text: String = (0..rows).map(|n| format!("row {n}\n")).collect();
    let (mut editor, id) = editor_with(text.trim_end());
    resize(&mut editor, height);
    match asked {
        true => editor.open_request_float(id, place(rows)).unwrap(),
        false => editor.open_buffer_float(id, place(rows)).unwrap(),
    }
    (editor, id)
}

fn resize(editor: &mut Editor, rows: usize) {
    editor.set_frame_size(FrameSize { rows, columns: 100 });
}

/// The rows of padding above and below its text.
fn padding(regions: &FloatRegions) -> (usize, usize) {
    let (outer, inner) = (regions.outer, regions.inner);
    (
        inner.row - outer.row,
        outer.row + outer.rows - inner.row - inner.rows,
    )
}

#[test]
fn questions_keep_both_rows_of_padding_or_neither_at_any_height() {
    for rows in [1, 2, 3, 4, 5, 9, 14, 30] {
        for height in 1..40 {
            let (editor, _) = opened(height, rows, true);
            let regions = editor.buffer_float_layout().unwrap();
            let anchor = editor.float_anchor(FloatFamily::Request);
            let plain = buffer_float_regions(anchor, place(rows));
            let (above, below) = padding(&regions);
            assert_eq!(above, below, "{rows} in {height}");
            assert_eq!(regions.keys_row().is_some(), above == 1);
            assert_eq!(editor.window().size(), regions.inner.view_size());
            // Within what it covered without them, and its columns are the same.
            assert!(regions.outer.rows <= plain.outer.rows.max(regions.inner.rows + 2));
            assert!(regions.outer.rows <= anchor.rows);
            assert_eq!(regions.inner.columns, plain.inner.columns);
            if padding(&plain).0 == 1 {
                assert_eq!(regions, plain, "{rows} in {height}: room for all");
            } else if above == 1 {
                // It gave up no more rows than it had to, and never too many.
                assert!((LEAST_ASKED..rows).contains(&regions.inner.rows));
                assert_eq!(
                    regions.inner.rows + 2,
                    plain.inner.rows.max(anchor.rows - 2)
                );
            } else {
                assert_eq!(regions, plain, "{rows} in {height}: too short");
                assert!(anchor.rows < LEAST_ASKED + 4 || rows <= LEAST_ASKED);
            }
        }
    }
}

#[test]
fn a_resize_leaves_the_questions_as_opening_them_there_does() {
    let heights = [40, 20, 9, 8, 7, 6, 5, 3, 1, 6, 12, 7, 40];
    let (mut editor, _) = opened(40, 14, true);
    for height in heights {
        resize(&mut editor, height);
        let (fresh, _) = opened(height, 14, true);
        let regions = editor.buffer_float_layout().unwrap();
        assert_eq!(regions, fresh.buffer_float_layout().unwrap(), "{height}");
        assert_eq!(editor.window().size(), regions.inner.view_size());
    }
}

/// Every other float gives the padding up first, as before.
#[test]
fn no_other_float_keeps_its_padding_in_a_short_window() {
    for rows in [1, 5, 14, 30] {
        for height in 1..40 {
            let (editor, _) = opened(height, rows, false);
            let anchor = editor.float_anchor(FloatFamily::View);
            let regions = editor.buffer_float_layout().unwrap();
            assert_eq!(regions, buffer_float_regions(anchor, place(rows)));
        }
    }
}
