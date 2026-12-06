//! Tests of a project search's preview, drawn behind the float on `C-M-n` and `C-M-p`
//! (ADR 0114, ADR 0233, PR E): nothing read as the selection moves, a read asked for once per
//! press and dropped once stale, an open buffer drawn from memory at the place, what was drawn
//! kept as the selection moves and the answer is edited, and never a secret file.
//!
//! Must not depend on: threads or the file system.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::buffer::{Baseline, Buffer, FileStamp};
use crate::display_map::TabWidth;
use crate::editor::edit_tests::edit;
use crate::editor::{
    Editor, Excerpt, FilePreviewRead, MatchCells, PreviewAt, ProjectSearchRow, VisitColumn,
};
use crate::frame::FrameSize;
use crate::load::decode_all;
use crate::window::{Screen, WindowId};

/// An editor with a frame wide enough for the float's preview, and a search of `/w/oso` open
/// whose input is `needle`, with the rows of `rows` taken in.
fn searching(rows: Vec<ProjectSearchRow>) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 160,
    });
    editor
        .open_project_search(PathBuf::from("/w/oso"), "oso", "project-search")
        .unwrap();
    let id = editor.prompt().unwrap().buffer();
    editor.apply_edits(id, &[edit(0..0, "needle")]).unwrap();
    editor.match_completion();
    let generation = editor.take_search_request().unwrap().generation;
    editor.rows_found(generation, rows, None);
    editor
}

fn row(path: &str, line: usize, offset: u64) -> ProjectSearchRow {
    ProjectSearchRow {
        path: path.into(),
        line,
        offset,
        column: 4,
        text: "one needle".into(),
        secret: false,
    }
}

/// A buffer visiting `path`, holding `text`, judged ordinary, of the file `identity`.
fn visiting(path: &str, text: &str, identity: Option<(u64, u64)>) -> Buffer {
    let path = PathBuf::from(path);
    let mut buffer = Buffer::visiting(path.clone());
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(std::slice::from_ref(&path)));
    buffer.set_baseline(Baseline {
        location: path,
        file: Some(FileStamp {
            modified: std::time::SystemTime::UNIX_EPOCH,
            len: text.len() as u64,
            mode: 0o644,
            identity,
        }),
    });
    buffer
}

/// Presses `C-M-n` on the selected row, as the command does, and ends the command.
fn press(editor: &mut Editor) -> Result<(), &'static str> {
    let pressed = editor.preview_selected_file();
    editor.follow_cursor();
    pressed
}

/// Takes in `read` for `generation`, as the host hands it over, and ends the command.
fn read(editor: &mut Editor, generation: u64, read: FilePreviewRead) {
    editor.preview_read(generation, read);
    editor.follow_cursor();
}

/// The tiled window, behind the float.
fn window(editor: &Editor) -> WindowId {
    editor.tiled().0.id()
}

/// What the innermost prompt says beside its answer.
fn said(editor: &Editor) -> Option<&str> {
    editor.prompt().and_then(|prompt| prompt.message())
}

/// The band and the matches the window behind draws.
fn marks(editor: &Editor) -> (usize, MatchCells) {
    let id = window(editor);
    let mut screen = Screen::default();
    editor.drawn_screen_of(id, &mut screen);
    let (mut band, mut cells) = (Vec::new(), MatchCells::default());
    editor.place_cells(id, &screen, &mut band, &mut cells);
    (band.len(), cells)
}

#[test]
fn a_move_reads_nothing_and_the_list_takes_the_floats_width() {
    let mut editor = searching(vec![row("a.rs", 3, 40), row("b.rs", 9, 120)]);
    assert!(editor.take_preview_request().is_none());
    editor.move_completion(1).unwrap();
    editor.follow_cursor();
    assert!(editor.take_preview_request().is_none());
    assert_eq!(editor.preview(), None);
    assert_eq!(editor.window_behind(), None);
    let layout = editor.prompt_layout().unwrap();
    assert_eq!(layout.regions.preview.columns, 0, "no split");
}

#[test]
fn a_press_reads_the_rows_file_once_and_a_stale_read_is_dropped() {
    let mut editor = searching(vec![row("a.rs", 3, 40), row("b.rs", 9, 120)]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().expect("a read for the row");
    assert_eq!(&*request.path, "a.rs");
    assert_eq!(
        request.at,
        PreviewAt::Offset {
            offset: 40,
            line: 3,
            column: 4
        }
    );
    assert_eq!(request.root, Path::new("/w/oso"));
    assert!(request.rows > 0);
    assert!(!format!("{request:?}").contains("a.rs"));
    assert!(editor.take_preview_request().is_none(), "once per press");
    editor.move_completion(1).unwrap();
    editor.follow_cursor();
    assert!(
        editor.take_preview_request().is_none(),
        "a move reads nothing"
    );
    press(&mut editor).unwrap();
    let second = editor
        .take_preview_request()
        .expect("a read for the next row");
    assert_eq!(&*second.path, "b.rs");
    assert_ne!(
        request.live.load(Ordering::Relaxed),
        request.generation,
        "a newer press stops the read"
    );
    let excerpt = Excerpt::new(b"one needle\n", 9, (9, VisitColumn::Chars(4)), None);
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    assert_eq!(editor.window_behind(), None, "the stale read is dropped");
    let excerpt = Excerpt::new(b"one needle\n", 9, (9, VisitColumn::Chars(4)), None);
    read(
        &mut editor,
        second.generation,
        FilePreviewRead::Text(excerpt),
    );
    let id = window(&editor);
    let (_, _, _, cursor) = editor.drawn_excerpt(id).expect("its lines are drawn");
    assert_eq!(cursor, 4, "at the place");
    assert_eq!(editor.place_behind(), None, "not a buffer's place");
    let (band, cells) = marks(&editor);
    assert_eq!(band, 1, "the place's line");
    assert_eq!(cells.current.len(), 1, "the row's match is the current one");
    assert!(cells.others.is_empty());
}

#[test]
fn what_a_press_drew_stays_as_the_selection_moves_and_the_answer_is_edited() {
    let mut editor = searching(vec![row("a.rs", 3, 40), row("b.rs", 9, 120)]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    let excerpt = Excerpt::new(b"one needle\n", 3, (3, VisitColumn::Chars(4)), None);
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    let id = window(&editor);
    editor.move_completion(1).unwrap();
    editor.follow_cursor();
    assert!(editor.drawn_excerpt(id).is_some(), "a move keeps it");
    let answer = editor.prompt().unwrap().buffer();
    let end = editor.buffer(answer).unwrap().text().len();
    editor.apply_edits(answer, &[edit(end..end, "s")]).unwrap();
    editor.match_completion();
    editor.follow_cursor();
    assert!(editor.drawn_excerpt(id).is_some(), "a key typed keeps it");
    assert_eq!(request.live.load(Ordering::Relaxed), request.generation);
    editor.quit();
    editor.follow_cursor();
    assert!(editor.drawn_excerpt(id).is_none());
    assert_eq!(editor.window_behind(), None, "the prompt's end drops it");
}

#[test]
fn a_secret_row_is_never_read_and_says_so() {
    let secret = ProjectSearchRow {
        secret: true,
        text: "".into(),
        ..row(".env", 2, 0)
    };
    let mut editor = searching(vec![secret, row("a.rs", 1, 0)]);
    assert_eq!(press(&mut editor), Err("may hold secrets"));
    assert!(editor.take_preview_request().is_none());
    assert_eq!(editor.window_behind(), None);
    // A file the host found may hold secrets as it read it says so too.
    editor.move_completion(1).unwrap();
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    read(&mut editor, request.generation, FilePreviewRead::Withheld);
    assert_eq!(said(&editor), Some("may hold secrets"));
    assert_eq!(editor.window_behind(), None);
}

#[test]
fn an_unreadable_file_says_not_read() {
    let mut editor = searching(vec![row("a.rs", 1, 0)]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    read(&mut editor, request.generation, FilePreviewRead::Unreadable);
    assert_eq!(said(&editor), Some("not read"));
    assert_eq!(editor.window_behind(), None);
}

#[test]
fn an_open_buffer_of_the_file_is_drawn_from_memory_at_the_place() {
    let mut editor = searching(vec![row("a.rs", 2, 6)]);
    let text = "first\none needle\nthird\n";
    let id = editor.add_buffer(visiting("/w/oso/a.rs", text, None));
    press(&mut editor).unwrap();
    assert!(editor.take_preview_request().is_none(), "nothing to read");
    let behind = window(&editor);
    assert_eq!(editor.place_behind(), Some((behind, id, 10)));
    let (band, cells) = marks(&editor);
    assert_eq!(band, 1);
    assert_eq!(cells.current.len(), 1);
}

#[test]
fn a_buffer_the_agent_channel_is_still_opening_is_read_as_a_file() {
    let mut editor = searching(vec![row("a.rs", 2, 6)]);
    let mut by_path = visiting("/w/oso/a.rs", "first\none needle\n", None);
    by_path.set_agent_pending(true);
    editor.add_buffer(by_path);
    let mut by_identity = visiting("/w/oso/b.rs", "first\none needle\n", Some((1, 2)));
    by_identity.set_agent_pending(true);
    editor.add_buffer(by_identity);
    // The file is read as if no buffer had it, and the read shows.
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().expect("a read");
    let excerpt = Excerpt::new(
        b"first\none needle\n",
        1,
        (2, VisitColumn::Chars(4)),
        Some((1, 2)),
    );
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    assert!(editor.drawn_excerpt(window(&editor)).is_some());
}

#[test]
fn an_open_buffer_of_the_same_file_by_its_identity_replaces_the_lines() {
    let mut editor = searching(vec![row("a.rs", 1, 0)]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    let id = editor.add_buffer(visiting("/elsewhere/a.rs", "one needle\n", Some((7, 8))));
    let excerpt = Excerpt::new(b"one needle\n", 1, (1, VisitColumn::Chars(4)), Some((7, 8)));
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    let behind = window(&editor);
    assert_eq!(editor.place_behind(), Some((behind, id, 4)));
    assert!(editor.drawn_excerpt(behind).is_none());
}

#[test]
fn an_open_buffer_that_may_hold_secrets_is_never_drawn() {
    let mut editor = searching(vec![row("a.rs", 1, 0)]);
    let mut buffer = visiting("/w/oso/a.rs", "one needle\n", None);
    buffer.treat_as_secret();
    editor.add_buffer(buffer);
    assert_eq!(press(&mut editor), Err("may hold secrets"));
    assert!(editor.take_preview_request().is_none());
    assert_eq!(editor.window_behind(), None);
}

#[test]
fn a_place_past_the_windows_width_scrolls_it_into_view() {
    let column = 400;
    let line = format!("{}needle", "z".repeat(column));
    let mut editor = searching(vec![ProjectSearchRow {
        column,
        ..row("a.rs", 1, 0)
    }]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    let excerpt = Excerpt::new(line.as_bytes(), 1, (1, VisitColumn::Chars(column)), None);
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    let (_, cells) = marks(&editor);
    assert_eq!(cells.current.len(), 1, "the match shows");
}

#[test]
fn a_file_open_in_a_buffer_that_may_hold_secrets_is_withheld_after_its_read() {
    let mut editor = searching(vec![row("a.rs", 1, 0)]);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().unwrap();
    let mut buffer = visiting("/elsewhere/.env", "one needle\n", Some((7, 8)));
    buffer.treat_as_secret();
    editor.add_buffer(buffer);
    let excerpt = Excerpt::new(b"one needle\n", 1, (1, VisitColumn::Chars(4)), Some((7, 8)));
    read(
        &mut editor,
        request.generation,
        FilePreviewRead::Text(excerpt),
    );
    assert_eq!(said(&editor), Some("may hold secrets"));
    assert!(
        editor.read_excerpt().is_none(),
        "nothing of the read is kept"
    );
    assert_eq!(editor.window_behind(), None);
}
