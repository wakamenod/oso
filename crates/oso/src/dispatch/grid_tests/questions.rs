//! Text-grid snapshots of a call's questions' float (ADR 0310, ADR 0315): its text as
//! `sessions::native::request::float` writes it at the float's width, in a request's anchor over
//! the window it is about, at 80 and 60 columns and in a short window that scrolls it. And the
//! buffer float's rows in any snapshot that shows one.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};
use oso_core::window::Screen;

use super::rows::{Style, blank_row, draw_row, screen_row};
use super::{as_the_app, check_editor};
use crate::sessions::native::request::float::{Says, float};
use crate::sessions::native::request::picks::Picks;
use crate::sessions::native::request::questions::tests::asked;

/// The buffer float, if one shows: where it is, its text's place in it, then its rows between `║`
/// edges, the cursor `^` below its row.
pub(super) fn draw_buffer_float(editor: &Editor, lines: &mut Vec<String>) {
    let (Some(regions), Some(id)) = (editor.buffer_float_layout(), editor.buffer_float()) else {
        return;
    };
    let Some(buffer) = editor.buffer(id) else {
        return;
    };
    let (outer, inner) = (regions.outer, regions.inner);
    lines.push(format!(
        "{} at row {}, column {}: {} x {}, text at row {}, column {}: {} x {}",
        buffer.name(),
        outer.row,
        outer.column,
        outer.rows,
        outer.columns,
        inner.row,
        inner.column,
        inner.rows,
        inner.columns
    ));
    let mut screen = Screen::default();
    editor.buffer_float_screen(&mut screen);
    let display = buffer.display();
    let window = editor.window();
    let cursor = display.offset_to_display_point(window.selections.primary().cursor);
    let style = Style {
        cursor: '^',
        whitespace: false,
    };
    for index in 0..inner.rows {
        let (text, marks) = match screen_row(&screen, index, inner.columns) {
            Some(row) => {
                // The float's buffer does not wrap: a row is its line.
                let at = (row.line == cursor.row)
                    .then(|| cursor.column.saturating_sub(row.view.start))
                    .map_or(0..0, |column| column..column + 1);
                draw_row(&display, &row, at, None, style)
            }
            None => blank_row(inner.columns),
        };
        lines.push(format!("║{text}║"));
        if marks.iter().any(|mark| *mark != ' ') {
            lines.push(format!(":{}:", marks.iter().collect::<String>()));
        }
    }
}

/// Where the float goes, `rows` rows of text tall at most, as the app places it.
fn place(rows: usize) -> FloatPlace {
    let bound = |max: usize| Bound {
        max: max.max(1),
        share: Percent::new(100),
        least: 1,
    };
    FloatPlace::Centred {
        columns: bound(78),
        rows: bound(rows),
    }
}

/// The CI matrix's two questions, the first's two options taken.
fn picks() -> Picks {
    let mut platforms = asked("Which platforms should CI run on?", &[], true);
    platforms.header = "Platforms".to_owned();
    platforms.options = vec![
        ("Linux".into(), "The cheapest runner; every push.".into()),
        ("macOS".into(), "Needed for the GUI tests.".into()),
        ("Windows".into(), "Slow to start; nightly only.".into()),
    ];
    let mut toolchain = asked("Which Rust toolchain?", &[], false);
    toolchain.header = "Toolchain".to_owned();
    toolchain.options = vec![
        ("stable".into(), "What oso builds with.".into()),
        ("beta".into(), "Catches breakage early.".into()),
    ];
    let mut picks = Picks::new(vec![platforms, toolchain]);
    picks.pick(1);
    picks.pick(2);
    picks
}

/// A frame of `rows` by `columns` with the session's window, and the questions' float open over
/// it as the app opens it: as wide as its anchor leaves it, then as tall as its rows.
fn opened((rows, columns): (usize, usize), unread: bool) -> (Editor, String) {
    let transcript = "Claude: I will set up CI.\n".repeat(rows);
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", &transcript));
    as_the_app(&mut editor);
    editor.set_frame_size(FrameSize { rows, columns });
    let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
    editor.set_wraps(id, false);
    editor.open_request_float(id, place(1)).unwrap();
    let width = editor.buffer_float_layout().unwrap().inner.columns;
    let picks = picks();
    let written = float(&picks, Says { unread }, width);
    editor.set_internal_text(id, &written.shown.text);
    editor
        .open_request_float(id, place(written.rows.len()))
        .unwrap();
    // Its cursor on the mark's row, which it follows.
    let row = written.row_of(picks.spot()).unwrap();
    let at: usize = (written.shown.text.split_inclusive('\n').take(row))
        .map(str::len)
        .sum();
    let (window, _) = editor.current_mut();
    window.selections.keep_primary();
    window.selections.move_primary(at);
    editor.follow_cursor();
    (editor, transcript)
}

#[test]
fn a_calls_questions_float_at_80_columns() {
    let (editor, transcript) = opened((30, 100), false);
    check_editor("questions_float_80", transcript.as_bytes(), editor, &[""]);
}

#[test]
fn a_calls_questions_float_at_60_columns() {
    let (editor, transcript) = opened((30, 64), false);
    check_editor("questions_float_60", transcript.as_bytes(), editor, &[""]);
}

/// In a short window the float is shorter than its rows: it scrolls, and its Send row says so.
#[test]
fn a_calls_questions_float_in_a_short_window_scrolls() {
    let (editor, transcript) = opened((10, 100), true);
    check_editor(
        "questions_float_short",
        transcript.as_bytes(),
        editor,
        &[""],
    );
}
