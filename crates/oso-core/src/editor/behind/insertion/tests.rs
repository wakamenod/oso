//! Tests of `M-y`'s entry drawn put in behind its float (ADR 0233, PR F): where it goes, that
//! nothing of the buffer or the window changes, what is never drawn, and that the text after it
//! keeps its colours.
//!
//! Must not depend on: the host's window, threads or I/O.

use super::MOST_DRAWN;
use crate::buffer::{Buffer, BufferId, Mode, Replacement};
use crate::editor::Editor;
use crate::frame::FrameSize;
use crate::kill::Piece;
use crate::rope::Rope;
use crate::selection::{Selection, SelectionSet};
use crate::syntax::{Highlight, Highlights};
use crate::window::Screen;

/// Sixty numbered lines.
fn lines() -> String {
    (1..=60).map(|line| format!("line {line}\n")).collect()
}

/// An editor in a frame of 20 rows by 80 columns on `a`, of [`lines`], its cursor at the start
/// of line 3, with `kills` in the ring, the oldest first, each its pieces and whether it is
/// secret.
fn editor(kills: &[(&[&str], bool)]) -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", &lines()));
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    let id = editor.tiled().0.buffer();
    let third = "line 1\nline 2\n".len();
    editor.current_mut().0.selections.move_primary(third);
    for (pieces, secret) in kills {
        let pieces = pieces
            .iter()
            .map(|piece| Piece::from(Rope::from(*piece)))
            .collect();
        editor.kills.ring.push(pieces, *secret);
    }
    (editor, id)
}

/// Opens `M-y`, as the dispatcher does, and ends the command.
fn m_y(editor: &mut Editor) {
    editor.open_kill_list("Yank from kill ring:").unwrap();
    editor.follow_cursor();
}

/// Moves the selection by `by` rows and ends the command.
fn step(editor: &mut Editor, by: isize) {
    editor.move_completion(by).unwrap();
    editor.follow_cursor();
}

/// The text the window draws in place of its buffer's, and where its cursor is in it.
fn drawn(editor: &Editor) -> (String, (usize, usize)) {
    let id = editor.tiled().0.id();
    let (display, _, _, _, cursor) = editor.drawn_insertion(id).expect("an entry put in");
    let text: String = display.text_in(0..display.len()).collect();
    (text, (cursor.row, cursor.column))
}

/// All a yank could change: the buffer's text, revision and undo, and the window's cursors and
/// view.
fn visible(editor: &Editor, id: BufferId) -> String {
    let buffer = editor.buffer(id).unwrap();
    let window = editor.tiled().0;
    format!(
        "{:?} {} {:?} {:?} {:?}",
        buffer.text().to_string(),
        buffer.revision(),
        buffer.undo_lens(),
        window.selections,
        window.scroll(),
    )
}

#[test]
fn the_selected_entry_is_drawn_at_the_cursor_and_nothing_changes() {
    let (mut editor, id) = editor(&[(&["older\ntext"], false), (&["new"], false)]);
    let before = visible(&editor, id);
    m_y(&mut editor);
    let third = "line 1\nline 2\n".len();
    let (text, cursor) = drawn(&editor);
    assert_eq!(&text[third..third + "newline 3".len()], "newline 3");
    assert_eq!(cursor, (2, 3), "after it, where RET leaves it");
    // Its cells in the region's face, on the cursor's row.
    let window = editor.tiled().0.id();
    let mut screen = Screen::default();
    editor.drawn_screen_of(window, &mut screen);
    let mut cells = Vec::new();
    editor.insertion_cells(window, &screen, &mut cells);
    let covered: usize = cells.iter().map(|cell| cell.columns).sum();
    assert_eq!(covered, "new".len());
    assert!(editor.preview_behind().is_none(), "no other buffer");
    assert_eq!(editor.window_behind(), Some(window));
    step(&mut editor, 1);
    let (text, cursor) = drawn(&editor);
    assert!(text[third..].starts_with("older\ntextline 3"), "{text}");
    assert_eq!(cursor, (3, 4));
    assert_eq!(visible(&editor, id), before, "nothing edited or moved");
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.window_behind(), None);
    assert_eq!(visible(&editor, id), before);
}

#[test]
fn right_after_a_yank_the_entry_takes_its_place_as_ret_would() {
    let (mut editor, _) = editor(&[(&["older"], false), (&["new"], false)]);
    editor.yank(0, false).unwrap();
    m_y(&mut editor);
    step(&mut editor, 1);
    let third = "line 1\nline 2\n".len();
    let (text, _) = drawn(&editor);
    assert!(text[third..].starts_with("olderline 3"), "{text}");
    // As RET puts it.
    editor.submit_prompt().unwrap();
    editor.yank_picked().unwrap();
    assert_eq!(editor.current().1.text().to_string(), text);
}

#[test]
fn each_cursor_takes_its_piece_and_the_view_moves_past_what_went_in_before_it() {
    let (mut editor, _) = editor(&[(&["one", "two"], false)]);
    let (first, second) = ("line 1\n".len(), "line 1\nline 2\nline 3\n".len());
    let window = &mut editor.current_mut().0;
    let parts = [first, second]
        .into_iter()
        .map(|at| Selection {
            cursor: at,
            mark: None,
            goal: None,
        })
        .collect();
    window.selections = SelectionSet::from_parts(parts, 1).unwrap();
    m_y(&mut editor);
    let (text, cursor) = drawn(&editor);
    assert!(
        text.starts_with("line 1\noneline 2\nline 3\ntwoline 4"),
        "{text}"
    );
    assert_eq!(cursor, (3, 3), "the primary's");
}

#[test]
fn a_secret_entry_or_buffer_or_one_ret_would_refuse_draws_nothing() {
    let (mut editor, _) = editor(&[(&["key"], true), (&["new"], false)]);
    m_y(&mut editor);
    assert!(editor.drawn_insertion(editor.tiled().0.id()).is_some());
    step(&mut editor, 1);
    assert_eq!(editor.window_behind(), None, "the secret entry");
    // A buffer found to hold secrets while it draws stops at once.
    step(&mut editor, -1);
    let id = editor.tiled().0.buffer();
    editor.buffer_mut(id).unwrap().treat_as_secret();
    editor.follow_cursor();
    assert_eq!(editor.window_behind(), None, "the secret buffer");
    // A read-only buffer, which RET would not yank into.
    let (mut editor, _) = self::editor(&[(&["new"], false)]);
    let report = editor.add_internal_buffer("*Report*", Mode::Fundamental);
    editor.set_internal_text(report, "text\n");
    editor.show(report);
    m_y(&mut editor);
    assert_eq!(editor.window_behind(), None, "read-only");
}

#[test]
fn an_edit_behind_the_float_is_followed_and_a_large_entry_is_cut() {
    let large = "x".repeat(MOST_DRAWN + 10);
    let (mut editor, id) = editor(&[(&[large.as_str()], false)]);
    m_y(&mut editor);
    let (text, _) = drawn(&editor);
    assert_eq!(text.len(), lines().len() + MOST_DRAWN);
    let edit = Replacement {
        range: 0..0,
        text: "top\n",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.follow_cursor();
    let (text, _) = drawn(&editor);
    assert!(text.starts_with("top\nline 1\nline 2\n"));
    assert_eq!(text.len(), "top\n".len() + lines().len() + MOST_DRAWN);
}

#[test]
fn the_text_after_the_entry_keeps_its_colours_moved_along() {
    let (mut editor, id) = editor(&[(&["new"], false)]);
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_mode(Mode::Rust);
    let revision = buffer.revision();
    let third = "line 1\nline 2\n".len();
    let mut highlights = Highlights::new(lines().len());
    highlights.replace(third..third + 4, [(4, Some(Highlight::Keyword))]);
    assert!(buffer.take_highlights(revision, highlights));
    m_y(&mut editor);
    let (_, highlights, _, _, _) = editor
        .drawn_insertion(editor.tiled().0.id())
        .expect("drawn");
    let highlights = highlights.expect("coloured");
    let moved = third + "new".len();
    assert_eq!(highlights.at(moved), Some(Highlight::Keyword));
    assert_eq!(highlights.at(moved + 4), None);
    assert_eq!(highlights.len(), lines().len() + "new".len());
}
