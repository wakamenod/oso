//! The window split off for a page: at the right of a wide window, below a narrow one, the
//! selection staying where it was, in the side window or a docked one too; and the other window
//! a page opens in, split off a lone window below, or at the right for a judge's problem page.
//!
//! Must not depend on: the app or CEF; only an editor's windows.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, Side, Way};
use oso_core::window::{DockSlot, WindowId};

use super::{PAGE_ACROSS, PROBLEM_ACROSS, other_or_split, split_for_page};

/// An editor showing a transcript in one window `columns` wide, its composer docked under it.
fn transcript(columns: usize) -> (Editor, WindowId) {
    let lines: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", &lines));
    editor.set_frame_size(FrameSize { rows: 40, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.replace_native_rows(host, 0..0, &lines, &[]);
    let composer = editor.add_internal_buffer("*compose: s*", Mode::Composer);
    editor.show(host);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let id = editor.window().id();
    (editor, id)
}

/// Where window `id` starts, its row and its column.
fn at(editor: &Editor, id: WindowId) -> (usize, usize) {
    let text = editor.frame().regions(id).unwrap().area();
    (text.row, text.column)
}

#[test]
fn a_wide_window_splits_at_the_right_and_a_narrow_one_below() {
    for (columns, way) in [
        (PAGE_ACROSS + 40, Way::Across),
        (PAGE_ACROSS + 1, Way::Across),
        (PAGE_ACROSS - 1, Way::Down),
        (100, Way::Down),
    ] {
        let (mut editor, here) = transcript(columns);
        let buffer = editor.window().buffer();
        let split = split_for_page(&mut editor).unwrap();
        assert_ne!(split, here);
        assert_eq!(editor.window().id(), here, "{columns}");
        assert_eq!(editor.window().buffer(), buffer, "{columns}");
        let ((row, column), (split_row, split_column)) = (at(&editor, here), at(&editor, split));
        match way {
            Way::Across => assert!(split_row == row && split_column > column, "{columns}"),
            Way::Down => assert!(split_column == column && split_row > row, "{columns}"),
        }
    }
}

#[test]
fn the_selection_stays_in_a_docked_window_or_the_side_window() {
    // The composer selected: its host, the transcript's window, is split.
    let (mut editor, host) = transcript(PAGE_ACROSS + 40);
    editor.windmove(Side::Down).unwrap();
    let composer = editor.window().id();
    assert_ne!(composer, host);
    let split = split_for_page(&mut editor).unwrap();
    assert_eq!(editor.window().id(), composer);
    assert_ne!(split, host);

    // The transcript in the side window: the tree's window is split, the side one stays.
    let lines: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", &lines));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 240,
    });
    let tree = editor.window().id();
    let session = editor.add_native_session_buffer("*claude: s*");
    let side = editor.show_side_window(session, 80);
    editor.select_window(side);
    assert_eq!(editor.window().id(), side);
    let split = split_for_page(&mut editor).unwrap();
    assert_eq!(editor.window().id(), side);
    assert_eq!(editor.window().buffer(), session);
    assert!(split != tree && split != side);
}

#[test]
fn no_room_splits_nothing() {
    let (mut editor, here) = transcript(PAGE_ACROSS + 40);
    editor.set_frame_size(FrameSize {
        rows: 3,
        columns: 6,
    });
    let before = editor.frame().windows().len();
    assert_eq!(split_for_page(&mut editor), None);
    assert_eq!(editor.window().id(), here);
    assert_eq!(editor.frame().windows().len(), before);
}

/// An editor showing a file in one window `columns` wide.
fn lone(columns: usize) -> (Editor, WindowId) {
    let lines: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", &lines));
    editor.set_frame_size(FrameSize { rows: 40, columns });
    let id = editor.window().id();
    (editor, id)
}

#[test]
fn a_problem_page_splits_a_lone_window_at_the_right_if_wide_enough_else_below() {
    for (columns, way) in [
        (PROBLEM_ACROSS + 40, Way::Across),
        (PROBLEM_ACROSS, Way::Across),
        (PROBLEM_ACROSS - 1, Way::Down),
        (40, Way::Down),
    ] {
        let (mut editor, here) = lone(columns);
        let buffer = editor.window().buffer();
        let other = other_or_split(&mut editor, Some(PROBLEM_ACROSS)).unwrap();
        assert_ne!(other, here);
        assert_eq!(editor.window().id(), here, "{columns}");
        assert_eq!(editor.window().buffer(), buffer, "{columns}");
        let ((row, column), (other_row, other_column)) = (at(&editor, here), at(&editor, other));
        match way {
            Way::Across => assert!(other_row == row && other_column > column, "{columns}"),
            Way::Down => assert!(other_column == column && other_row > row, "{columns}"),
        }
    }
}

#[test]
fn a_link_s_page_splits_a_lone_window_below_however_wide() {
    let (mut editor, here) = lone(PAGE_ACROSS + 40);
    let other = other_or_split(&mut editor, None).unwrap();
    assert_eq!(editor.window().id(), here);
    let ((row, column), (other_row, other_column)) = (at(&editor, here), at(&editor, other));
    assert!(other_column == column && other_row > row);
}

#[test]
fn an_other_window_there_is_taken_as_it_is() {
    let (mut editor, here) = lone(PROBLEM_ACROSS + 40);
    let below = editor.split_window(Way::Down, false).unwrap();
    let windows = editor.frame().windows().len();
    for across in [None, Some(PROBLEM_ACROSS)] {
        assert_eq!(other_or_split(&mut editor, across), Ok(below));
        assert_eq!(editor.window().id(), here);
        assert_eq!(editor.frame().windows().len(), windows);
    }
}

#[test]
fn no_room_below_either_gives_no_other_window() {
    let (mut editor, here) = lone(PROBLEM_ACROSS + 40);
    editor.set_frame_size(FrameSize {
        rows: 3,
        columns: 6,
    });
    let windows = editor.frame().windows().len();
    assert!(other_or_split(&mut editor, Some(PROBLEM_ACROSS)).is_err());
    assert_eq!(editor.window().id(), here);
    assert_eq!(editor.frame().windows().len(), windows);
}

/// Shows a page buffer in the other window, as a link's page or a page's popup is, and gives
/// the window it went to.
fn show_a_page(editor: &mut Editor) -> WindowId {
    let other = other_or_split(editor, None).unwrap();
    let page = editor.add_buffer(Buffer::from_text("*page*", "page\n"));
    editor.show_in(other, page);
    other
}

/// What window `id` shows.
fn shown(editor: &Editor, id: WindowId) -> oso_core::buffer::BufferId {
    editor.window_by_id(id).unwrap().buffer()
}

#[test]
fn a_page_never_goes_to_a_composer_and_so_never_over_its_transcript() {
    // The transcript selected, its composer docked under it: a window split below it.
    let (mut editor, host) = transcript(PAGE_ACROSS);
    let session = editor.window().buffer();
    let composer = editor.dock_window(session, DockSlot::Composer).unwrap();
    let other = show_a_page(&mut editor);
    assert!(other != composer && other != host);
    assert_eq!(shown(&editor, host), session);
    assert_eq!(editor.window().id(), host, "the selection stays");
    let ((row, column), (other_row, other_column)) = (at(&editor, host), at(&editor, other));
    assert!(other_column == column && other_row > row, "below");

    // The composer selected, as when a page's popup comes while the person types: not the
    // transcript's window either.
    let (mut editor, host) = transcript(PAGE_ACROSS);
    let session = editor.window().buffer();
    editor.windmove(Side::Down).unwrap();
    let composer = editor.window().id();
    assert_ne!(composer, host);
    let other = show_a_page(&mut editor);
    assert!(other != composer && other != host);
    assert_eq!(shown(&editor, host), session);
    assert_eq!(editor.window().id(), composer, "the selection stays");

    // Another tree window there is taken, from either.
    for from_composer in [false, true] {
        let (mut editor, host) = transcript(PAGE_ACROSS);
        let session = editor.window().buffer();
        let notes = editor.split_window(Way::Down, false).unwrap();
        if from_composer {
            editor.windmove(Side::Down).unwrap();
        }
        assert_eq!(show_a_page(&mut editor), notes, "{from_composer}");
        assert_eq!(shown(&editor, host), session, "{from_composer}");
    }
}

#[test]
fn a_problem_page_beside_a_transcript_and_its_composer_splits_it_at_the_right() {
    for from_composer in [false, true] {
        let (mut editor, host) = transcript(PROBLEM_ACROSS + 40);
        let session = editor.window().buffer();
        if from_composer {
            editor.windmove(Side::Down).unwrap();
        }
        let here = editor.window().id();
        let other = other_or_split(&mut editor, Some(PROBLEM_ACROSS)).unwrap();
        assert_ne!(other, host);
        assert_eq!(
            editor.window().id(),
            here,
            "{from_composer}: the selection stays"
        );
        assert_eq!(shown(&editor, host), session);
        let ((row, column), (other_row, other_column)) = (at(&editor, host), at(&editor, other));
        assert!(
            other_row == row && other_column > column,
            "{from_composer}: at the right"
        );
    }
}
