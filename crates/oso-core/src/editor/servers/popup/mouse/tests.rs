//! Tests of the completion popup under the mouse (ADR 0269, step 2): a click inserts its row as
//! one undo step and closes the popup, a row not shown inserts nothing, and the wheel scrolls
//! the rows, the selection kept among them and the preview following it.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use crate::buffer::Buffer;
use crate::display_map::Preedit;
use crate::editor::Editor;
use crate::editor::servers::{CompletionPopupAnswer, CompletionPopupItem};
use crate::frame::FrameSize;
use crate::selection::SelectionSet;

/// An editor showing `text` with the cursor at `at`, and a popup over `labels` open there.
fn popup(text: &str, at: usize, labels: &[String]) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", text));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(at);
    let at = editor.ask_at();
    let items = (labels.iter())
        .map(|label| CompletionPopupItem {
            label: label.as_str().into(),
            annotation: "function".into(),
            filter: None,
            text: label.as_str().into(),
            stops: Box::default(),
            choices: Box::default(),
            kind: Default::default(),
            as_is: true,
            own: false,
            range: None,
            extra: Vec::new(),
        })
        .collect();
    let answer = CompletionPopupAnswer {
        serial: 7,
        at,
        revision: at.revision,
        items,
        incomplete: false,
        invoked: false,
    };
    editor.open_completion_popup(answer).unwrap();
    editor
}

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// `pri01` to `pri15`, more than the popup shows.
fn many() -> Vec<String> {
    (1..=15).map(|n| format!("pri{n:02}")).collect()
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// The rows shown, and where the selected one is among them.
fn shown(editor: &Editor) -> (Vec<String>, Option<usize>) {
    let popup = editor.completion_popup().unwrap();
    let rows = popup.rows().map(|(_, row)| row.text().to_owned()).collect();
    (rows, popup.rows().position(|(selected, _)| selected))
}

fn preview(editor: &Editor) -> Option<String> {
    editor
        .completion_preview()
        .map(Preedit::text)
        .map(str::to_owned)
}

#[test]
fn a_click_inserts_its_row_as_one_undo_step_and_closes_the_popup() {
    let mut editor = popup(
        "let x = pri;",
        11,
        &labels(&["println", "printf", "print!"]),
    );
    assert_eq!(editor.completion_popup_click(1), Ok(()));
    assert_eq!(text(&editor), "let x = printf;");
    assert!(editor.completion_popup().is_none());
    assert_eq!(editor.window().selections.primary().cursor, 14);
    editor.undo().unwrap();
    assert_eq!(text(&editor), "let x = pri;");
}

#[test]
fn a_click_inserts_its_own_row_not_the_previewed_one() {
    let mut editor = popup(
        "let x = pri;",
        11,
        &labels(&["println", "printf", "print!"]),
    );
    editor.completion_popup_move(1);
    assert_eq!(preview(&editor).as_deref(), Some("printf"));
    assert_eq!(editor.completion_popup_click(2), Ok(()));
    assert_eq!(text(&editor), "let x = print!;");
}

#[test]
fn a_row_not_shown_inserts_nothing_and_the_popup_stays() {
    let mut editor = popup("let x = pri;", 11, &labels(&["println", "printf"]));
    assert_eq!(editor.completion_popup_click(2), Err(None));
    assert_eq!(text(&editor), "let x = pri;");
    assert!(editor.completion_popup().is_some());
}

#[test]
fn the_wheel_scrolls_the_rows_and_keeps_the_selection_among_them() {
    let mut editor = popup("let x = pri;", 11, &many());
    assert!(editor.scroll_completion_popup(3));
    let (rows, selected) = shown(&editor);
    assert_eq!((rows[0].as_str(), rows.len()), ("pri04", 10));
    assert_eq!(
        selected,
        Some(0),
        "the first was selected: the first shown is"
    );
    assert_eq!(
        preview(&editor).as_deref(),
        Some("pri04"),
        "the preview follows"
    );
    // No further than the last row.
    assert!(editor.scroll_completion_popup(10));
    assert_eq!(shown(&editor).0[0], "pri06");
    assert!(!editor.scroll_completion_popup(1));
    // A selection still in view stays.
    editor.completion_popup_move(3);
    assert_eq!(shown(&editor).1, Some(3));
    assert!(editor.scroll_completion_popup(-1));
    assert_eq!(shown(&editor), (shown(&editor).0, Some(4)));
    assert_eq!(shown(&editor).0[4], "pri09");
    // Back to the top, it is kept on the last row shown, and a click inserts the row clicked.
    assert!(editor.scroll_completion_popup(-10));
    assert_eq!(shown(&editor).1, Some(8));
    assert!(!editor.scroll_completion_popup(-1));
    assert_eq!(editor.completion_popup_click(0), Ok(()));
    assert_eq!(text(&editor), "let x = pri01;");
}

#[test]
fn with_no_popup_the_mouse_does_nothing() {
    let mut editor = popup("let x = pri;", 11, &labels(&["println", "printf"]));
    editor.close_completion_popup();
    assert_eq!(editor.completion_popup_click(0), Err(None));
    assert!(!editor.scroll_completion_popup(1));
}
