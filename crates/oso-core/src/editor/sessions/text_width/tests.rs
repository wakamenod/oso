//! Tests of how wide a transcript's text is (ADR 0327), and of its place ("The text's place, as
//! amended").
//!
//! Must not depend on: the host's threads, files or processes.

use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::Editor;
use crate::editor::wrap_tests::settle;
use crate::frame::FrameSize;
use crate::window::DockSlot;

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

/// Centred, a conversation's text and its composer's float stand in the middle of a window wider
/// than the text, the float over the text alone, and as wide as at the left (ADR 0327, "The text's
/// place, as amended"). A narrower window, one with no limit, and one whose lines do not wrap keep
/// them at the left.
#[test]
fn a_centred_conversation_and_its_composer_stand_in_the_middle() {
    let placed = |columns, limit, centred, wraps| {
        let mut editor = Editor::default();
        editor.set_session_text_width(limit);
        editor.set_session_text_centred(centred);
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.set_wraps(host, wraps);
        editor.show(host);
        let input = editor.add_internal_buffer("*compose: s*".to_owned(), Mode::Composer);
        editor.set_wraps(input, true);
        editor.set_dock(host, DockSlot::Composer, Some(input));
        editor.set_frame_size(FrameSize { rows: 40, columns });
        editor.set_internal_text(input, &"word ".repeat(40));
        let text = editor.regions(editor.window().id()).unwrap().text;
        let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
        let float = editor.frame().floated(composer).unwrap();
        (
            text.column,
            float.column,
            float.columns,
            editor
                .regions(composer)
                .map_or(0, |regions| regions.text.rows),
        )
    };
    let left = placed(200, Some(60), false, true);
    assert_eq!((left.0, left.1, left.2), (0, 1, 59));
    // Half of the 139 columns past the text and its wrap's mark.
    let centred = placed(200, Some(60), true, true);
    assert_eq!(centred, (69, 70, 59, left.3));
    // Narrower than the text, or with no limit, or not wrapped: at the left.
    assert_eq!(
        placed(50, Some(60), true, true),
        placed(50, Some(60), false, true)
    );
    assert_eq!(
        placed(200, None, true, true),
        placed(200, None, false, true)
    );
    assert_eq!(placed(200, Some(60), true, false).0, 0);
}

/// The margin follows the window's width, and the setting applies at once.
#[test]
fn a_centred_conversations_margin_follows_its_window() {
    let mut editor = Editor::default();
    editor.set_session_text_width(Some(60));
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.set_wraps(host, true);
    editor.show(host);
    let column = |editor: &Editor| editor.regions(editor.window().id()).unwrap().text.column;
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 200,
    });
    assert_eq!(column(&editor), 0);
    editor.set_session_text_centred(true);
    assert!(editor.session_text_centred());
    assert_eq!(column(&editor), 69);
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 121,
    });
    assert_eq!(column(&editor), 30);
    // Another buffer in the window has no margin.
    let file = editor.add_buffer(Buffer::from_text("a.txt", "a\n"));
    editor.show(file);
    assert_eq!(column(&editor), 0);
    editor.show(host);
    assert_eq!(column(&editor), 30);
    editor.set_session_text_centred(false);
    assert_eq!(column(&editor), 0);
}
