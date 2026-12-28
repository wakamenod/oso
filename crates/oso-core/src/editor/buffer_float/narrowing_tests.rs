//! A prompt on the buffer float's first row: the float stays below it, a row shorter, and takes
//! the keys again once it closes.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::Preedit;
use crate::editor::Editor;
use crate::frame::{FloatPlace, FrameSize};
use crate::minibuffer::Kind;
use crate::window::Screen;

const TEXT: Kind = Kind::Text { history: None };

/// An editor whose float shows ten lines in at most `rows` rows.
fn floating(rows: usize) -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let id = editor.add_internal_buffer("*Pages*", Mode::PageList);
    let text: Vec<String> = (0..10).map(|n| format!("row {n}")).collect();
    editor.set_internal_text(id, &text.join("\n"));
    editor
        .open_buffer_float(id, FloatPlace::CompletionPlace { rows })
        .unwrap();
    (editor, id)
}

#[test]
fn the_float_stays_below_the_prompt_a_row_shorter_and_is_whole_again_after() {
    let (mut editor, id) = floating(6);
    let whole = editor.buffer_float_layout().unwrap();
    let prompt = editor.open_prompt("/ ", TEXT).unwrap();
    assert!(!editor.prompt_in_float() && editor.buffer_float_shown().is_none());
    editor.set_prompt_in_float(prompt);
    assert!(editor.prompt_in_float());
    assert!(
        editor.buffer_float_layout().is_none(),
        "the prompt has the keys"
    );
    let (window, buffer, below) = editor.buffer_float_shown().unwrap();
    assert_eq!((window.buffer(), buffer.mode()), (id, Mode::PageList));
    assert_eq!(below.outer, whole.outer);
    assert_eq!(below.inner.row, whole.inner.row + 1);
    assert_eq!(below.inner.rows, whole.inner.rows - 1);
    assert_eq!(window.size().rows, below.inner.rows);
    let input = editor.prompt_layout().unwrap().input;
    assert_eq!(input.row, whole.inner.row);
    assert_eq!(input.column, whole.inner.column + 2, "after the label");
    let mut screen = Screen::default();
    editor.buffer_float_screen(&mut screen);
    assert_eq!(screen.in_view(20).len(), below.inner.rows);
    // `C-g` closes the prompt alone.
    editor.quit();
    assert_eq!(editor.buffer_float_layout(), Some(whole));
    let (window, _) = editor.current();
    assert_eq!((window.buffer(), window.size().rows), (id, 6));
}

#[test]
fn what_is_typed_and_composed_is_the_prompt_s_at_its_own_cells() {
    let (mut editor, _) = floating(6);
    let prompt = editor.open_prompt("/ ", TEXT).unwrap();
    editor.set_prompt_in_float(prompt);
    assert_eq!(
        editor.selected_origin(),
        editor.float_origin(editor.buffer_float_family())
    );
    editor.set_preedit(Some(Preedit::new("みなと".into(), None)));
    let mut answer = Screen::default();
    editor.prompt_screen(&mut answer);
    assert_eq!(answer.in_view(5).len(), 1);
    assert_eq!(editor.selected_region().row, {
        let (_, _, below) = editor.buffer_float_shown().unwrap();
        below.inner.row - 1
    });
}

#[test]
fn a_prompt_over_it_hides_both_and_a_short_float_is_hidden_as_before() {
    let (mut editor, _) = floating(6);
    let prompt = editor.open_prompt("/ ", TEXT).unwrap();
    editor.set_prompt_in_float(prompt);
    editor.open_prompt("Other: ", TEXT).unwrap();
    assert!(!editor.prompt_in_float() && editor.buffer_float_shown().is_none());
    editor.quit();
    assert!(editor.prompt_in_float(), "it is the only one again");
    editor.close_buffer_float();
    assert!(editor.prompt().is_none(), "it goes with its float");
    assert!(editor.buffer_float().is_none());
    assert_eq!(editor.window().id(), editor.tiled().0.id());

    let (mut editor, _) = floating(1);
    let prompt = editor.open_prompt("/ ", TEXT).unwrap();
    editor.set_prompt_in_float(prompt);
    assert!(!editor.prompt_in_float() && editor.buffer_float_shown().is_none());
}

#[test]
fn the_chosen_row_s_cursor_moves_under_the_prompt_too() {
    let (mut editor, id) = floating(4);
    let prompt = editor.open_prompt("/ ", TEXT).unwrap();
    editor.set_prompt_in_float(prompt);
    editor.set_buffer_float_cursor(id, 6);
    let cursor = |editor: &Editor| {
        let (window, _, _) = editor.buffer_float_shown().unwrap();
        window.selections.primary().cursor
    };
    assert_eq!(cursor(&editor), 6);
    assert_eq!(editor.window().selections.primary().cursor, 0);
    editor.quit();
    assert_eq!(cursor(&editor), 6);
}

#[test]
fn only_a_prompt_for_a_text_reads_there() {
    let (mut editor, _) = floating(6);
    let question = editor.ask("Close it?", "keyboard-quit").unwrap();
    editor.set_prompt_in_float(question);
    assert!(!editor.prompt_in_float());
}

#[test]
fn what_is_typed_over_a_list_withheld_from_agents_is_withheld_too() {
    for withheld in [false, true] {
        let (mut editor, id) = floating(6);
        editor
            .buffer_mut(id)
            .unwrap()
            .set_withheld_from_agents(withheld);
        let prompt = editor.open_prompt("/ ", TEXT).unwrap();
        editor.set_prompt_in_float(prompt);
        assert_eq!(editor.prompt().unwrap().around_secret(), withheld);
        editor.set_preedit(Some(Preedit::new("みなと".into(), None)));
        assert_eq!(editor.preedit_withheld(), withheld);
        editor.set_preedit(None);
        assert!(!editor.preedit_withheld());
    }
}
