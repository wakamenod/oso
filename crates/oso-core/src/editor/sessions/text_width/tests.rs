//! Tests of how wide a transcript's text is (ADR 0327).
//!
//! Must not depend on: the host's threads, files or processes.

use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::editor::wrap_tests::settle;
use crate::frame::FrameSize;

/// An editor of `columns`, whose window shows a transcript of `text`, wrapped.
fn transcript(columns: usize, text: &str) -> (Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 24, columns });
    let id = editor.add_native_session_buffer("*claude: s*");
    editor.set_wraps(id, true);
    editor.replace_native_rows(id, 0..0, text, &[]);
    editor.show(id);
    (editor, id)
}

/// The rows of the selected window once its wraps are done, the spaces at their ends left out.
fn rows(editor: &mut Editor) -> Vec<String> {
    settle(editor);
    let mut screen = crate::window::Screen::default();
    let window = editor.window().id();
    editor.screen_of(window, &mut screen);
    let text = editor.shown(editor.window()).text().to_string();
    let rows = screen.rows().iter();
    rows.map(|row| text[row.start..row.end].trim_end().to_owned())
        .collect()
}

/// Twenty words of nine letters, ten cells each with the space after it.
fn words() -> String {
    format!("{}\n", ["ninechars"; 20].join(" "))
}

#[test]
fn a_transcripts_rows_hold_at_most_the_limit_in_a_wide_window_alone() {
    let (mut editor, _) = transcript(160, &words());
    let wide = rows(&mut editor)[0].len();
    assert!(wide > 100, "{wide}");
    editor.set_session_text_width(Some(60));
    assert_eq!(editor.session_text_width(), Some(60));
    // Six words and their spaces are 60 cells, the last space's among them.
    assert_eq!(rows(&mut editor)[0].len(), 59);
    // The window of 41 columns keeps one for the mark, and is narrower than the limit.
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 41,
    });
    let narrow = rows(&mut editor);
    editor.set_session_text_width(None);
    assert_eq!(rows(&mut editor), narrow);
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 160,
    });
    assert_eq!(rows(&mut editor)[0].len(), wide);
}

#[test]
fn the_limit_is_a_transcripts_alone_and_one_made_later_has_it() {
    let (mut editor, _) = transcript(160, &words());
    editor.set_session_text_width(Some(60));
    let file = editor.add_buffer(Buffer::from_text("a.txt", &words()));
    editor.set_wraps(file, true);
    editor.show(file);
    assert!(rows(&mut editor)[0].len() > 100);
    let later = editor.add_native_session_buffer("*claude: t*");
    editor.set_wraps(later, true);
    editor.replace_native_rows(later, 0..0, &words(), &[]);
    editor.show(later);
    assert_eq!(rows(&mut editor)[0].len(), 59);
    // One whose lines the person truncates runs on.
    editor.set_wraps(later, false);
    assert_eq!(rows(&mut editor)[0].len(), 199);
}

#[test]
fn a_window_at_the_end_stays_there_as_the_limit_changes() {
    let text = words().repeat(30);
    let (mut editor, _) = transcript(160, &text);
    assert_eq!(rows(&mut editor).last().map(String::as_str), Some(""));
    editor.set_session_text_width(Some(40));
    assert_eq!(rows(&mut editor).last().map(String::as_str), Some(""));
}
