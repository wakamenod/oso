//! Tests of `C-x C-r`'s preview behind its float on `C-M-n` (ADR 0233, PR E): nothing as the
//! selection moves, a file no buffer holds read from its start, one a buffer holds drawn as
//! `C-x b` draws that buffer, and one that may hold secrets never drawn. A project's search
//! and a server's places have theirs beside their lists' code.
//!
//! Must not depend on: the host's window, threads or I/O.

use std::path::{Path, PathBuf};

use crate::buffer::{Buffer, BufferId};
use crate::complete::Candidate;
use crate::display_map::TabWidth;
use crate::editor::{
    CompletionStyle, Editor, Excerpt, FilePreviewRead, FilePreviewRequest, MatchCells, Status,
    VisitColumn,
};
use crate::frame::FrameSize;
use crate::load::decode_all;
use crate::window::Screen;

/// The home directory of these tests, spelled for the OS.
fn home() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Users\me")
    } else {
        PathBuf::from("/home/me")
    }
}

/// An editor in a frame of 20 rows by 80 columns on `a`, of sixty lines, that remembers
/// `~/notes/todo.md` and `~/src/main.rs`, with `C-x C-r` open over them, as the dispatcher
/// opens it, the first selected. A name that may hold secrets is never kept (ADR 0148).
fn recent_files() -> Editor {
    let lines: String = (1..=60).map(|line| format!("line {line}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("a", &lines));
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    editor.set_home(Some(home()));
    let files = [
        home().join("notes").join("todo.md"),
        home().join("src").join("main.rs"),
    ];
    editor.remember_recent_files(files.clone());
    let rows: Vec<Candidate> = files
        .iter()
        .map(|path| Candidate::new(editor.recent_file_row(path), "", ""))
        .collect();
    let style = CompletionStyle {
        given_order: true,
        behind: true,
        behind_on_key: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Open recent file:", "recentf", rows.into(), style)
        .unwrap();
    editor.follow_cursor();
    editor
}

/// A buffer visiting `path`, holding `text`, judged ordinary.
fn visiting(path: &Path, text: &str) -> Buffer {
    let mut buffer = Buffer::visiting(path.to_path_buf());
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[path.to_path_buf()]));
    buffer
}

/// Moves the selection by `by` rows and ends the command.
fn step(editor: &mut Editor, by: isize) {
    editor.move_completion(by).unwrap();
    editor.follow_cursor();
}

/// Presses `C-M-n` on the selected row, as the command does, and ends the command.
fn press(editor: &mut Editor) -> Result<(), &'static str> {
    let pressed = editor.preview_selected_file();
    editor.follow_cursor();
    pressed
}

/// Gives the host's read of `request`: `lines` from the file's first line.
fn read(editor: &mut Editor, request: &FilePreviewRequest, lines: &str) {
    let excerpt = Excerpt::new(lines.as_bytes(), 1, (1, VisitColumn::Chars(0)), None);
    editor.preview_read(request.generation, FilePreviewRead::Text(excerpt));
    editor.follow_cursor();
}

/// All `RET` could change: the window's buffer, cursors and view, the buffers and the recent
/// files.
fn visible(editor: &Editor) -> String {
    let window = editor.tiled().0;
    format!(
        "{:?} {:?} {:?} {:?} {:?}",
        window.buffer(),
        window.selections,
        window.scroll(),
        editor.buffers_by_recency(),
        editor.recent_files(),
    )
}

#[test]
fn c_x_c_r_draws_nothing_as_it_moves_and_a_files_start_on_c_m_n() {
    let mut editor = recent_files();
    let before = visible(&editor);
    step(&mut editor, 1);
    assert_eq!(editor.window_behind(), None, "nothing as it moves");
    assert!(editor.take_preview_request().is_none());
    step(&mut editor, -1);
    press(&mut editor).unwrap();
    let request = editor.take_preview_request().expect("the file is read");
    assert_eq!(request.root, home().join("notes"));
    assert_eq!(&*request.path, "todo.md");
    assert_eq!(request.at.line(), 1);
    read(&mut editor, &request, "first\nsecond\n");
    let id = editor.tiled().0.id();
    let (_, _, regions, cursor) = editor.drawn_excerpt(id).expect("its lines are drawn");
    assert_eq!(cursor, 0, "from its start");
    assert_eq!(regions.gutter.columns, 0);
    let mut status = Status::default();
    editor.drawn_status_into(id, &mut status);
    assert_eq!(
        (status.name.as_str(), status.state.as_str()),
        ("%% todo.md  ", "not open")
    );
    let mut screen = Screen::default();
    editor.drawn_screen_of(id, &mut screen);
    let (mut band, mut cells) = (Vec::new(), MatchCells::default());
    editor.place_cells(id, &screen, &mut band, &mut cells);
    assert!(band.is_empty(), "a file's start has no place to mark");
    step(&mut editor, 1);
    assert!(editor.drawn_excerpt(id).is_some(), "a move keeps it");
    assert_eq!(visible(&editor), before, "nothing opened, nothing moved");
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.window_behind(), None);
    assert_eq!(visible(&editor), before);
}

#[test]
fn c_x_c_r_draws_a_file_a_buffer_holds_as_c_x_b_draws_that_buffer() {
    let mut editor = recent_files();
    let path = home().join("src").join("main.rs");
    let held: BufferId = editor.add_buffer(visiting(&path, "fn main() {}\n"));
    step(&mut editor, 1);
    press(&mut editor).unwrap();
    assert!(editor.take_preview_request().is_none(), "drawn from memory");
    let id = editor.tiled().0.id();
    assert_eq!(editor.preview_behind(), Some((id, held)));
    assert_eq!(
        editor.place_behind(),
        None,
        "where the window would be in it"
    );
}

#[test]
fn c_x_c_r_never_draws_a_buffer_that_may_hold_secrets() {
    let mut editor = recent_files();
    let path = home().join("src").join("main.rs");
    let mut held = visiting(&path, "TOKEN=1\n");
    held.treat_as_secret();
    editor.add_buffer(held);
    step(&mut editor, 1);
    assert_eq!(press(&mut editor), Err("may hold secrets"));
    assert!(editor.take_preview_request().is_none());
    assert_eq!(editor.window_behind(), None);
}
