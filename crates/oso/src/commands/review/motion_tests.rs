//! A review's hunk motions across its two panes (ADR 0201).
//!
//! Must not depend on: `app` or winit; commands run on an editor made here.

use std::sync::Arc;

use oso_core::command::Args;
use oso_core::load::decode_all;
use oso_core::review::{RowKind, Rows, Section, Side};
use oso_core::rope::Rope;
use oso_core::syntax::Highlights;

use super::{in_project, line, put_at, run, with_review};

#[test]
fn n_to_a_hunk_with_no_line_in_this_pane_selects_the_other_pane_at_it() {
    let (mut editor, project) = in_project(true);
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 30,
        columns: 200,
    });
    let review = with_review(&mut editor, project);
    assert_eq!(
        run(&mut editor, "review-toggle-panes", Args::NONE).0,
        Ok(())
    );
    // Whole files, no hunk header (ADR 0201): a line added between c and d, which the old pane
    // has a filler row across.
    let pane = |text: &str, side: Side| {
        let mut title = Section::new(Box::default());
        title.push(RowKind::Note, 1);
        let mut a = Section::new(b"a".as_slice().into());
        a.push(RowKind::File, 1);
        a.push(RowKind::Context { old: 1, new: 1 }, 1);
        if side == Side::Old {
            a.push(RowKind::Filler, 1);
        } else {
            a.push(
                RowKind::Lines {
                    hunk: 0,
                    side,
                    first: 2,
                    paired: false,
                },
                1,
            );
        }
        a.push(RowKind::Context { old: 2, new: 3 }, 1);
        let rows = Rows::new(vec![Arc::new(title), Arc::new(a)]);
        let loaded = decode_all(text.as_bytes(), Default::default()).compared_with(&Rope::new());
        (loaded, rows, Highlights::new(text.len()))
    };
    let _ = editor.set_review_panes(
        review,
        pane("Review\nmodified  a\n c\n\n d\n", Side::Old),
        pane("Review\nmodified  a\n c\n+n\n d\n", Side::New),
        &|_, _, number| Some(number),
    );
    let window = editor.window().id();
    editor
        .show_review_panes(window, oso_core::frame::Way::Across)
        .unwrap();
    let (old, new) = editor.review_panes(review).unwrap();
    let old_window = if editor.window_by_id(window).unwrap().buffer() == old {
        window
    } else {
        editor.pair_of(window).unwrap()
    };
    editor.select_window(old_window);
    put_at(&mut editor, &[2]);
    assert_eq!(run(&mut editor, "review-next-hunk", Args::NONE).0, Ok(()));
    assert_eq!(editor.window().buffer(), new, "the pane that has the line");
    assert_eq!(line(&editor), 3);
}
