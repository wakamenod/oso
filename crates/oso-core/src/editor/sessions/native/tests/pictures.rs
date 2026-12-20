//! A native transcript's end stays in view past the pictures above it (ADR 0165, ADR 0246): one
//! nearly as tall as the window with the composer's float over its last rows (ADR 0308), and ones
//! whose height comes once their rows are in. And one that fits goes out of view a row at a time
//! (ADR 0246, "A picture that fits, as amended").
//!
//! Must not depend on: the host's threads, files or processes.

use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::Block;
use crate::editor::Editor;
use crate::frame::{FrameSize, PixelGrid, Way};
use crate::minibuffer::Kind;
use crate::selection::SelectionSet;
use crate::window::{DockSlot, Recenter, Screen, Scroll, WindowId};

/// A row of text's pixels.
const ROW: u32 = 10;

/// The line of the transcript with the picture below it.
const PICTURE: usize = 60;

/// A window showing a transcript of sixty rows and a picture's label, at its end, in a frame of
/// 42 rows by 80, with a composer of `draft` floating over its last rows: the editor, the
/// transcript and the window.
fn transcript(draft: &str) -> (Editor, BufferId, WindowId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 80,
    });
    editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let composer = editor.add_internal_buffer("*compose: s*".to_owned(), Mode::Composer);
    editor.set_internal_text(composer, draft);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let window = editor.window().id();
    add(&mut editor, host, &"row\n".repeat(PICTURE));
    add(&mut editor, host, "image\n");
    (editor, host, window)
}

fn add(editor: &mut Editor, host: BufferId, rows: &str) {
    let end = editor.buffer(host).unwrap().text().len();
    editor.replace_native_rows(host, end..end, rows, &[]);
}

/// The picture's size is read: its block is `height` pixels tall.
fn read(editor: &mut Editor, host: BufferId, height: u32) {
    let block = Block {
        line: PICTURE,
        height,
        key: 1,
    };
    assert!(editor.set_blocks(host, PICTURE..PICTURE + 1, &[block]));
}

/// The text rows of `window`, and those of them above the composer's float.
fn heights(editor: &Editor, host: BufferId, window: WindowId) -> (u32, u32) {
    let rows = editor.regions(window).unwrap().text.rows;
    let composer = editor.dock_window(host, DockSlot::Composer);
    let covered = (composer.and_then(|composer| editor.frame().floated(composer)))
        .map_or(0, |float| float.rows);
    (rows as u32, (rows - covered) as u32)
}

/// How many pixels below the window's top the bottom of the transcript's last row is, as a frame
/// draws it, or `None` where it draws none of it.
fn end_px(editor: &Editor, host: BufferId, window: WindowId) -> Option<i64> {
    let mut screen = Screen::default();
    editor.drawn_screen_of(window, &mut screen);
    let display = editor.buffer(host).unwrap().display();
    let at = screen.row_of(display.offset_to_display_point(display.len()))?;
    let (top, height) = screen.span_px(at..at + 1)?;
    Some(top + i64::from(height))
}

/// The rows past a window's first ones are counted by the pixels those take, so a picture's row
/// takes as many as it is tall, and is past them while they show it in part.
#[test]
fn the_rows_past_a_windows_first_ones_are_told_by_their_pixels() {
    let (mut editor, host, window) = transcript("");
    read(&mut editor, host, 20 * ROW);
    add(&mut editor, host, &"after\n".repeat(60));
    let top = |editor: &Editor| {
        let window = editor.window_by_id(window).unwrap();
        let display = editor.buffer(host).unwrap().display();
        (window.top_row(&display), window.vscroll())
    };
    for _ in 0..100 {
        if top(&editor) != (PICTURE, 0) {
            editor.scroll_view(window, -1);
        }
    }
    assert_eq!(top(&editor), (PICTURE, 0), "its label is the first row");
    // The label, the picture, the rows after it and the empty one at the end.
    let past = |editor: &Editor| [0, 1, 20, 21, 22].map(|rows| editor.rows_past(window, rows));
    assert_eq!(past(&editor), [63, 62, 62, 61, 60]);
    editor.scroll_view(window, 1);
    assert_eq!(top(&editor), (PICTURE, ROW));
    assert_eq!(past(&editor), [62, 62, 61, 60, 59]);
    assert_eq!(editor.rows_past(window, 1000), 0);
}

/// However many rows come after a picture nearly as tall as the window, the newest is drawn above
/// the composer, with or without a draft, and `M->`, the wheel and `C-l` keep it there.
#[test]
fn the_end_shows_above_the_composer_past_a_picture_nearly_as_tall_as_the_window() {
    for draft in ["", "a draft\nof two lines"] {
        for after in [0, 1, 8, 20, 33, 37, 60] {
            let (mut editor, host, window) = transcript(draft);
            let (rows, seen) = heights(&editor, host, window);
            assert!(seen < rows - 2, "the float covers rows");
            read(&mut editor, host, (rows - 2) * ROW);
            for row in 0..after {
                add(&mut editor, host, &format!("after {row}\n"));
            }
            let shows = |editor: &Editor, what: &str| {
                let end = end_px(editor, host, window);
                assert!(
                    end.is_some_and(|end| end <= i64::from(seen * ROW)),
                    "{what}, {after} rows after, {draft:?}: {end:?} of {seen} rows"
                );
            };
            shows(&editor, "as the rows come");
            // `M->` in the transcript.
            editor.select_window(window);
            editor.follow_cursor();
            shows(&editor, "M->");
            for _ in 0..30 {
                editor.scroll_view(window, -3);
            }
            for _ in 0..60 {
                editor.scroll_view(window, 3);
            }
            shows(&editor, "the wheel");
            editor.recenter(Recenter::Middle);
            editor.follow_cursor();
            shows(&editor, "C-l");
            add(&mut editor, host, "newest\n");
            shows(&editor, "another row");
        }
    }
}

/// A picture shorter than the window but taller than the rows above the float is gone through as
/// one that is too tall: every part of it shows above the float as the wheel goes down.
#[test]
fn the_wheel_goes_through_a_picture_the_float_covers_the_end_of() {
    let (mut editor, host, window) = transcript("");
    let (rows, seen) = heights(&editor, host, window);
    read(&mut editor, host, (rows - 2) * ROW);
    add(&mut editor, host, &"after\n".repeat(40));
    for _ in 0..60 {
        editor.scroll_view(window, -3);
    }
    let bottom = |editor: &Editor| {
        let mut screen = Screen::default();
        editor.drawn_screen_of(window, &mut screen);
        let at = screen.rows().iter().position(|row| row.block.is_some())?;
        let (top, height) = screen.span_px(at..at + 1)?;
        Some(top + i64::from(height))
    };
    let mut before = None;
    for _ in 0..80 {
        editor.scroll_view(window, 1);
        let now = bottom(&editor);
        if let (Some(before), Some(now)) = (before, now) {
            assert!(now < before, "each step moves it: {before} to {now}");
            assert!(before - now <= 2 * i64::from(ROW), "by the rows asked for");
        }
        if now.is_none() && before.is_some() {
            break;
        }
        before = now;
    }
    assert!(before.is_some_and(|before| before <= i64::from(seen * ROW)));
}

/// A picture whose size is read with no row to come after it leaves the end in view, in each
/// window that follows it, under an open prompt too; one the person reads in stays.
#[test]
fn a_pictures_height_read_late_leaves_the_end_in_view() {
    for prompt in [false, true] {
        let (mut editor, host, window) = transcript("");
        let reading = editor.split_window(Way::Across, false).unwrap();
        let start = Scroll::default();
        editor.restore_positions_in(reading, SelectionSet::new(0), start);
        editor.select_window(window);
        if prompt {
            let kind = Kind::Number { history: None };
            editor.open_prompt("Go to line: ", kind).unwrap();
        }
        add(&mut editor, host, "the last row\n");
        let (rows, seen) = heights(&editor, host, window);
        read(&mut editor, host, rows * ROW / 2);
        let end = end_px(&editor, host, window);
        assert!(
            end.is_some_and(|end| end <= i64::from(seen * ROW)),
            "prompt {prompt}: {end:?} of {seen} rows"
        );
        assert_eq!(editor.window_by_id(reading).unwrap().scroll(), start);
    }
}

/// How many pixels below the window's top the top and the bottom of the picture are, as a frame
/// draws it, or `None` where it draws none of it.
fn picture_px(editor: &Editor, window: WindowId) -> Option<(i64, i64)> {
    let mut screen = Screen::default();
    editor.drawn_screen_of(window, &mut screen);
    let at = screen.rows().iter().position(|row| row.block.is_some())?;
    let (top, height) = screen.span_px(at..at + 1)?;
    Some((top, top + i64::from(height)))
}

/// Rows that come after a picture that fits above the composer move it up by their own height
/// each, until it is gone, and the newest row stays right above the composer.
#[test]
fn a_picture_that_fits_goes_out_of_view_a_row_at_a_time() {
    let (mut editor, host, window) = transcript("");
    let (_, seen) = heights(&editor, host, window);
    // Its label, and a blank row above the composer.
    read(&mut editor, host, (seen - 4) * ROW);
    let room = i64::from((seen - 1) * ROW);
    let (mut before, mut moved) = (picture_px(&editor, window).unwrap(), 0);
    for row in 0..seen + 8 {
        add(&mut editor, host, &format!("after {row}\n"));
        assert_eq!(end_px(&editor, host, window), Some(room), "row {row}");
        let Some(now) = picture_px(&editor, window) else {
            break;
        };
        assert_eq!(before.1 - now.1, i64::from(ROW), "row {row}");
        (before, moved) = (now, moved + 1);
    }
    assert!(
        before.1 <= i64::from(ROW),
        "its last row was the last to go"
    );
    assert!(
        moved > seen - 6,
        "it went a row at a time: {moved} of {seen}"
    );
}

/// The wheel goes through it by its own rows, down and up, and `C-p` to its label shows it whole.
#[test]
fn the_wheel_goes_through_a_picture_that_fits_and_c_p_shows_it_whole() {
    let (mut editor, host, window) = transcript("");
    let (_, seen) = heights(&editor, host, window);
    let height = (seen - 4) * ROW;
    read(&mut editor, host, height);
    add(&mut editor, host, &"after\n".repeat(60));
    editor.select_window(window);
    let label = 4 * PICTURE;
    editor.current_mut().0.selections = SelectionSet::new(label);
    editor.recenter(Recenter::Line(0));
    editor.follow_cursor();
    let whole = (i64::from(ROW), i64::from(ROW + height));
    assert_eq!(picture_px(&editor, window), Some(whole));
    let mut at = whole;
    for rows in [1, 3, 3, -2, 1, -4] {
        editor.scroll_view(window, rows);
        editor.follow_cursor();
        let now = picture_px(&editor, window).unwrap();
        assert_eq!(at.1 - now.1, rows as i64 * i64::from(ROW), "{rows}");
        at = now;
    }
    let cursor = editor.window().selections.primary().cursor;
    assert_eq!(cursor, label + "image\n".len(), "past its label");
    editor.current_mut().0.selections = SelectionSet::new(label);
    editor.follow_cursor();
    assert_eq!(picture_px(&editor, window), Some(whole));
}

/// A transcript shown in a window that showed another buffer scrolls so at once, and the other
/// buffer's blocks still go whole.
#[test]
fn another_buffers_block_that_fits_goes_whole() {
    let (mut editor, host, window) = transcript("");
    read(&mut editor, host, 8 * ROW);
    add(&mut editor, host, &"after\n".repeat(60));
    let other = editor.add_buffer(Buffer::from_text("notes.org", &"line\n".repeat(80)));
    editor.select_window(window);
    editor.show(other);
    let block = Block {
        line: 0,
        height: 8 * ROW,
        key: 1,
    };
    assert!(editor.set_blocks(other, 0..1, &[block]));
    editor.current_mut().0.selections = SelectionSet::new(0);
    editor.recenter(Recenter::Line(0));
    editor.scroll_view(window, 2);
    assert_eq!(editor.window().vscroll(), 0);
    assert_eq!(picture_px(&editor, window), None, "all of it at once");
    editor.show(host);
    editor.current_mut().0.selections = SelectionSet::new(4 * PICTURE);
    editor.recenter(Recenter::Line(0));
    editor.scroll_view(window, 2);
    assert_eq!(editor.window().vscroll(), 2 * ROW);
}
