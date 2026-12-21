//! What a frame drawn before the worker reports shows of a buffer that wraps (ADR 0100,
//! ADR 0103): the rows in view wrapped as the report will have them, with the budget the app
//! has, after edits no command made.
//!
//! Must not depend on: the window, the renderer or the worker's thread; the jobs run where a test
//! takes them.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::display_map::wrap_map::COMMAND_BUDGET;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, Way};
use oso_core::window::{DockSlot, Screen, WindowId};

/// Runs every job the windows want until none is left.
fn settle(editor: &mut Editor) {
    for _ in 0..100 {
        let jobs = editor.take_wrap_jobs();
        if jobs.is_empty() {
            return;
        }
        for report in jobs.into_iter().filter_map(|job| job.run()) {
            editor.take_wrap_report(report);
        }
    }
    panic!("the jobs never settled");
}

/// The rows a frame draws of `window`, as their text and whether each goes on, and how many rows
/// its buffer has.
fn drawn(editor: &Editor, window: WindowId) -> (Vec<(String, bool)>, usize) {
    let mut screen = Screen::default();
    editor.screen_of(window, &mut screen);
    let shown = editor.window_by_id(window).unwrap();
    let buffer = editor.buffer(shown.buffer()).unwrap();
    let text = buffer.text().to_string();
    let rows = (screen.rows().iter())
        .map(|row| (text[row.start..row.end].to_owned(), row.continues))
        .collect();
    (rows, shown.row_count(&buffer.display()))
}

/// Holds that a frame drawn now shows `window` as one drawn after the worker's reports will, and
/// how many rows its buffer has too, if the edit was `short` enough to wrap whole.
fn holds(editor: &mut Editor, window: WindowId, (what, short): (&str, bool)) {
    let before = drawn(editor, window);
    settle(editor);
    let after = drawn(editor, window);
    assert!(
        after.0.iter().any(|(_, continues)| *continues),
        "{what}: a row in view wraps"
    );
    assert_eq!(before.0, after.0, "{what}");
    if short {
        assert_eq!(before.1, after.1, "{what}: the rows in all");
    }
}

/// Whether an edit to `text` in a transcript wraps whole: past 16 KiB, its rows in view alone are.
fn short(text: &str) -> bool {
    text.len() <= 16 * 1024
}

/// A tool's row of `words` words, longer than a row from 20 on.
fn tool(name: usize, words: usize) -> String {
    format!(
        "▸ $ Bash             run {name} {}\n",
        "word ".repeat(words)
    )
}

/// An editor whose window, `columns` wide, shows a transcript of 60 long rows, at most 100 cells
/// wide, that follows its end, its composer selected over it: the editor, the transcript's window
/// and the transcript.
fn transcript(columns: usize) -> (Editor, WindowId, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 40, columns });
    // A limit narrower than the widest window here.
    editor.set_session_text_width(Some(100));
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.set_wraps(host, true);
    editor.show(host);
    let window = editor.window().id();
    let rows: String = (0..60).map(|row| tool(row, 50)).collect();
    editor.replace_native_rows(host, 0..0, &rows, &[]);
    let mut composer = Buffer::from_text("*compose: s*", "");
    composer.set_mode(Mode::Composer);
    let composer = editor.add_buffer(composer);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.select_window(composer);
    settle(&mut editor);
    (editor, window, host)
}

/// The bytes of the last `lines` lines of `id`.
fn last_lines(editor: &Editor, id: BufferId, lines: usize) -> std::ops::Range<usize> {
    let text = editor.buffer(id).unwrap().text();
    text.line_start(text.max_point().row - lines)..text.len()
}

/// Edits of the transcript's end, as a turn runs: what each is, how many lines it replaces and
/// with what.
fn edits() -> Vec<(&'static str, usize, String)> {
    let run = |lines, words| (0..lines).map(|row| tool(row, words)).collect::<String>();
    vec![
        ("a row drawn again", 1, run(1, 60)),
        ("several rows drawn again", 3, run(3, 60)),
        ("rows added", 0, run(2, 60)),
        ("a row that becomes more", 1, run(4, 60)),
        ("long rows", 2, run(20, 300)),
    ]
}

#[test]
fn no_frame_draws_a_transcripts_rows_unwrapped_as_its_end_is_rewritten() {
    for columns in [60, 100, 101, 200, 380] {
        for scrolled in [0, 4, 12, 60] {
            let (mut editor, window, host) = transcript(columns);
            if scrolled > 0 {
                editor.scroll_view(window, -scrolled);
                settle(&mut editor);
            }
            for (what, lines, text) in edits() {
                // As the app does before it draws what a batch changed.
                editor.refill_wraps();
                let range = last_lines(&editor, host, lines);
                let before = top(&editor, window);
                editor.replace_native_rows(host, range, &text, &[]);
                let what = format!("{what}, {columns} columns, {scrolled} up");
                if scrolled > 12 {
                    assert_eq!(top(&editor, window), before, "{what}");
                }
                holds(&mut editor, window, (what.as_str(), short(&text)));
            }
        }
    }
}

#[test]
fn several_windows_on_a_transcript_each_draw_its_rows_wrapped() {
    let (mut editor, upper, host) = transcript(200);
    editor.select_window(upper);
    let lower = editor.split_window(Way::Down, false).unwrap();
    let side = editor.split_window(Way::Across, false).unwrap();
    settle(&mut editor);
    editor.scroll_view(side, -6);
    editor.scroll_view(lower, -4);
    settle(&mut editor);
    for (what, lines, text) in edits() {
        for window in [upper, lower, side] {
            editor.refill_wraps();
            let range = last_lines(&editor, host, lines);
            editor.replace_native_rows(host, range, &text, &[]);
            holds(&mut editor, window, (what, short(&text)));
        }
    }
}

/// Where the top of `window` is, and the text of its first row.
fn top(editor: &Editor, window: WindowId) -> (usize, String) {
    let start = editor.window_by_id(window).unwrap().scroll().start;
    (start, drawn(editor, window).0[0].0.clone())
}

/// An edit of more than the budget: the rows in view are wrapped first, at the end and away from
/// it, and a window that does not follow stays where it is.
#[test]
fn an_edit_past_the_budget_wraps_the_rows_in_view_first() {
    for scrolled in [0, 4, 20] {
        let (mut editor, window, host) = transcript(200);
        if scrolled > 0 {
            editor.scroll_view(window, -scrolled);
            settle(&mut editor);
        }
        let before = top(&editor, window);
        let text: String = (0..1200).map(|row| tool(row, 60)).collect();
        assert!(text.len() > 2 * COMMAND_BUDGET);
        editor.refill_wraps();
        let range = last_lines(&editor, host, 1);
        editor.replace_native_rows(host, range, &text, &[]);
        if scrolled > 0 {
            assert_eq!(top(&editor, window), before, "{scrolled} up");
        }
        let rows = drawn(&editor, window).0;
        settle(&mut editor);
        assert_eq!(rows, drawn(&editor, window).0, "{scrolled} up");
    }
}

/// One window at the end and one scrolled up, in either order on the frame: each draws its rows
/// wrapped in the same frame, also past the budget, and the one scrolled up stays.
#[test]
fn a_window_at_the_end_and_one_scrolled_up_share_the_budget() {
    let long: String = (0..1200).map(|row| tool(row, 60)).collect();
    for first_up in [false, true] {
        let (mut editor, first, host) = transcript(200);
        editor.select_window(first);
        let second = editor.split_window(Way::Down, false).unwrap();
        let (at_end, up) = match first_up {
            true => (second, first),
            false => (first, second),
        };
        editor.select_window(at_end);
        settle(&mut editor);
        editor.scroll_view(up, -8);
        settle(&mut editor);
        let before = top(&editor, up);
        for text in [tool(1, 60), tool(2, 60).repeat(8), long.clone()] {
            editor.refill_wraps();
            let range = last_lines(&editor, host, 0);
            editor.replace_native_rows(host, range, &text, &[]);
            let rows = [at_end, up].map(|window| drawn(&editor, window).0);
            assert_eq!(top(&editor, up), before, "{} bytes", text.len());
            settle(&mut editor);
            let after = [at_end, up].map(|window| drawn(&editor, window).0);
            assert_eq!(rows, after, "{} bytes, {first_up}", text.len());
        }
    }
}

#[test]
fn a_wrapped_messages_buffer_not_selected_draws_its_new_rows_wrapped() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 100,
    });
    // Few enough that the next one is in view.
    for row in 0..3 {
        editor.message(tool(row, 50).trim_end().to_owned());
    }
    let messages = editor.messages_buffer();
    editor.set_wraps(messages, true);
    let window = editor.window().id();
    editor.show(messages);
    let other = editor.split_window(Way::Down, false).unwrap();
    let file = editor.add_buffer(Buffer::from_text("a.txt", "x\n"));
    editor.show_in(other, file);
    editor.select_window(other);
    settle(&mut editor);
    editor.scroll_view(window, -100);
    settle(&mut editor);
    editor.refill_wraps();
    editor.message(tool(11, 60).trim_end().to_owned());
    let (rows, _) = drawn(&editor, window);
    assert!(
        rows.iter().any(|(row, _)| row.contains("run 11")),
        "in view"
    );
    holds(&mut editor, window, ("a message logged", false));
}

/// A window 100 cells wide on a wrapped buffer that `added` adds, over the selected one, which is on
/// a file: the editor, the window and the buffer.
fn beside(added: impl FnOnce(&mut Editor) -> BufferId) -> (Editor, WindowId, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 100,
    });
    let window = editor.window().id();
    let other = editor.split_window(Way::Down, false).unwrap();
    let file = editor.add_buffer(Buffer::from_text("a.txt", "x\n"));
    editor.show_in(other, file);
    let id = added(&mut editor);
    editor.set_wraps(id, true);
    editor.show(id);
    editor.select_window(other);
    settle(&mut editor);
    editor.refill_wraps();
    (editor, window, id)
}

/// Text the host writes whole, as a card's, in a window that is not selected.
#[test]
fn text_written_whole_into_a_window_not_selected_is_drawn_wrapped() {
    let long: String = (0..60).map(|row| tool(row, 50)).collect();
    let (mut editor, window, id) =
        beside(|editor| editor.add_internal_buffer("*card*", Mode::NativeSession));
    editor.set_internal_text(id, &long);
    holds(&mut editor, window, ("written whole", false));
}

/// A file edited in a window that is not selected, as over the agent channel.
#[test]
fn a_wrapped_file_edited_in_a_window_not_selected_is_drawn_wrapped() {
    let long: String = (0..60).map(|row| tool(row, 50)).collect();
    let (mut editor, window, id) =
        beside(|editor| editor.add_buffer(Buffer::from_text("b.txt", &long)));
    let edit = Replacement {
        range: 0..20,
        text: &long,
    };
    editor.apply_edits(id, &[edit]).unwrap();
    // As the agent channel's change does, after it.
    editor.follow_cursor();
    holds(&mut editor, window, ("edited", false));
}

/// Typing in `*compose*`, whose window wraps at its own width.
#[test]
fn typing_in_a_wrapped_composer_draws_its_rows_wrapped() {
    let (mut editor, _, host) = transcript(100);
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let draft = editor.window_by_id(composer).unwrap().buffer();
    editor.set_wraps(draft, true);
    for _ in 0..6 {
        editor.refill_wraps();
        let end = editor.buffer(draft).unwrap().text().len();
        let edit = Replacement {
            range: end..end,
            text: &"word ".repeat(40),
        };
        editor.apply_edits(draft, &[edit]).unwrap();
        editor.follow_cursor();
        holds(&mut editor, composer, ("typed in the composer", true));
    }
}
