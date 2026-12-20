//! Tests of a server's description at point (ADR 0138, Hover, step 10): where its float goes,
//! what it refuses, what closes it, its size, its scroll and its buffer.
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::editor::edit_tests::edit;
use crate::frame::{CellRect, FrameSize};
use crate::selection::SelectionSet;

fn area() -> CellRect {
    CellRect {
        row: 0,
        column: 4,
        rows: 30,
        columns: 100,
    }
}

#[test]
fn a_float_at_point_goes_below_its_row_or_above_with_more_room_and_never_over_it() {
    let below = frame::at_point(area(), (5, 10), (20, 40)).unwrap();
    assert_eq!((below.outer.row, below.outer.rows), (6, 20));
    // Its text starts at the anchor's column, its padding left of it, as the popup's does.
    assert_eq!((below.outer.column, below.outer.columns), (9, 42));
    assert_eq!((below.inner.column, below.inner.columns), (10, 40));
    // Near the bottom, above, as tall as the room there.
    let above = frame::at_point(area(), (25, 10), (20, 40)).unwrap();
    assert_eq!((above.outer.row, above.outer.rows), (5, 20));
    assert!(
        above.outer.row + above.outer.rows <= 25,
        "never over the row"
    );
    // Few rows fit either way: the side with more, cut.
    let cut = frame::at_point(area(), (14, 10), (40, 40)).unwrap();
    assert_eq!((cut.outer.row, cut.outer.rows), (15, 15));
    // Moved left to fit, and cut to the area's columns.
    let right = frame::at_point(area(), (5, 95), (3, 40)).unwrap();
    assert_eq!(right.outer.column + right.outer.columns, 104);
    let wide = frame::at_point(area(), (5, 10), (3, 500)).unwrap();
    assert_eq!((wide.outer.column, wide.outer.columns), (4, 100));
    // Outside the area, or with no room, nothing.
    assert!(frame::at_point(area(), (30, 10), (3, 4)).is_none());
    let one = CellRect { rows: 1, ..area() };
    assert!(frame::at_point(one, (0, 10), (3, 4)).is_none());
}

/// An editor with a frame of 40 by 120 showing a buffer of `text`, and where an ask there is.
fn asked(text: &str) -> (Editor, AskAt) {
    let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", text));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let at = editor.ask_at();
    (editor, at)
}

#[test]
fn a_description_shows_in_its_own_buffer_only_while_nothing_moved() {
    let (mut editor, at) = asked("fn main() {}\n");
    assert!(editor.show_hover(at, "srv", "fn main()\nThe entry."));
    let shown = *editor.hover().unwrap();
    let buffer = editor.buffer(shown.buffer()).unwrap();
    assert!(buffer.is_internal() && buffer.withheld_from_agents());
    assert_eq!(
        buffer.text().to_string(),
        "srv\nfn main()\nThe entry.",
        "below a row naming it"
    );
    assert_eq!(shown.label(), 3);
    assert!(editor.buffer_named(DESCRIBED).is_none(), "no list shows it");
    assert!(editor.hover_layout().is_some());
    // It takes the highlights the host drew, whatever its mode, and only those of its text.
    let len = buffer.text().len();
    let (id, drawn) = (shown.buffer(), |len| crate::syntax::Highlights::new(len));
    assert!(editor.set_internal_highlights(id, drawn(len + 1)).is_some());
    assert!(editor.set_internal_highlights(id, drawn(len)).is_none());
    assert!(editor.buffer(id).unwrap().highlights().is_some());
    // A move of the cursor puts it away, and an edit would too.
    editor.windows[0].selections = SelectionSet::new(3);
    assert!(editor.hover().is_none() && editor.hover_layout().is_none());
    // An ask that something moved since shows nothing; nor does an empty text.
    let (mut editor, at) = asked("fn main() {}\n");
    let id = editor.window().buffer();
    editor.apply_edits(id, &[edit(0..0, "x")]).unwrap();
    assert!(!editor.show_hover(at, "srv", "text"));
    let (mut editor, at) = asked("fn main() {}\n");
    assert!(!editor.show_hover(at, "srv", " \n "));
}

#[test]
fn its_float_fits_its_text_at_most_80_by_20_and_scrolls_by_pages() {
    let (mut editor, at) = asked("x\n");
    assert!(editor.show_hover(at, "srv", "short\nlonger line"));
    let regions = editor.hover_layout().unwrap();
    assert_eq!(
        (regions.inner.rows, regions.inner.columns),
        (3, 11),
        "its name, then its text"
    );
    let long: String = (0..60)
        .map(|n| format!("line {n} {}\n", "y".repeat(100)))
        .collect();
    let (mut editor, at) = asked("x\n");
    assert!(editor.show_hover(at, "srv", &long));
    let regions = editor.hover_layout().unwrap();
    assert_eq!((regions.inner.rows, regions.inner.columns), (20, 80));
    assert!(!editor.scroll_hover(-1), "at the top already");
    assert_eq!(editor.hover_page(), 18);
    assert!(editor.scroll_hover(18));
    assert_eq!(editor.hover().unwrap().top(), 18);
    let mut screen = Screen::default();
    editor.hover_screen(&mut screen);
    assert_eq!(screen.rows().len(), 20);
    while editor.scroll_hover(18) {}
    assert!(editor.scroll_hover(-1));
    editor.close_hover();
    assert!(editor.hover().is_none());
}

#[test]
fn a_buffer_that_may_hold_secrets_shows_none_and_one_put_away_never_comes_back() {
    let (mut editor, at) = asked("fn main() {}\n");
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().judge_moved_secret();
    assert!(
        !editor.show_hover(at, "srv", "text"),
        "it may hold secrets now"
    );
    // Put away by a prompt, it stays gone once the prompt has closed.
    let (mut editor, at) = asked("fn main() {}\n");
    assert!(editor.show_hover(at, "srv", "text"));
    editor
        .open_prompt(
            "Go to line: ",
            crate::minibuffer::Kind::Number { history: None },
        )
        .unwrap();
    assert!(editor.hover().is_none());
    editor.quit();
    assert!(editor.hover().is_none(), "it does not come back");
    // Put away by a move outside a command, the next command lets it go.
    let (mut editor, at) = asked("fn main() {}\n");
    assert!(editor.show_hover(at, "srv", "text"));
    editor.windows[0].selections = SelectionSet::new(3);
    editor.follow_cursor();
    editor.windows[0].selections = SelectionSet::new(0);
    assert!(editor.hover().is_none(), "back at its place, it stays gone");
}

#[test]
fn a_text_of_more_lines_than_are_measured_takes_the_widest_float() {
    let text = "a\n".repeat(MEASURED_LINES);
    let (mut editor, at) = asked("x\n");
    assert!(editor.show_hover(at, "srv", &text));
    assert_eq!(editor.hover_layout().unwrap().inner.columns, COLUMNS_MAX);
    let (mut editor, at) = asked("x\n");
    assert!(editor.show_hover(at, "srv", &"a\n".repeat(MEASURED_LINES - 3)));
    assert_eq!(
        editor.hover_layout().unwrap().inner.columns,
        3,
        "as wide as its name"
    );
}

#[test]
fn below_a_block_its_float_hangs_from_the_cursor_s_row_s_pixel_bottom() {
    // Rows of text 10 px, the block below the first line 14 px: the cursor's line 24–34 px.
    let (mut editor, _) = asked("x\nfn main() {}\n");
    editor.set_pixel_grid(crate::frame::PixelGrid::new(8.0, 10.0));
    let id = editor.window().buffer();
    let block = crate::display_map::Block {
        line: 0,
        height: 14,
        key: 1,
    };
    editor.set_blocks(id, 0..3, &[block]);
    editor.windows[0].selections = SelectionSet::new(2);
    let at = editor.ask_at();
    assert!(editor.show_hover(at, "srv", "text"));
    let regions = editor.hover_layout().unwrap();
    let text = editor.tiled_regions().text;
    assert_eq!((regions.outer.row, regions.shift), (text.row + 3, 4));
}
