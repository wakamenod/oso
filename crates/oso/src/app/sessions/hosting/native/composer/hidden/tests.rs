//! Tests of what a click on the mark of the rows below does (ADR 0308, as amended).
//!
//! Must not depend on: the window or the renderer; where the mark is, is the drawing's to test.

use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, Way};

use super::to_end;

/// The window is at its end again and follows it, also with long rows no worker wrapped yet, and
/// it is not selected.
#[test]
fn a_click_goes_to_the_end_and_the_window_follows_it_again() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 60,
    });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let window = editor.window().id();
    let other = editor.split_window(Way::Down, false).unwrap();
    let add = |editor: &mut Editor, row: usize| {
        let end = editor.buffer(host).unwrap().text().len();
        let text = format!("row {row} {}\n", "word ".repeat(40));
        editor.replace_native_rows(host, end..end, &text, &[]);
    };
    (0..80).for_each(|row| add(&mut editor, row));
    editor.select_window(other);
    editor.scroll_view(window, -100);
    let shown = editor.regions(window).unwrap().text.rows;
    let rows = editor.rows_past(window, shown);
    assert!(rows > 0, "scrolled up");
    to_end(&mut editor, window, rows);
    assert_eq!(editor.rows_past(window, shown), 0, "at its end");
    assert_eq!(editor.window().id(), other, "not selected");
    add(&mut editor, 80);
    assert_eq!(editor.rows_past(window, shown), 0, "it follows");
}
