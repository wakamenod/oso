//! What the windows and headers show of a program under the debugger.
//!
//! Must not depend on: the host.

use super::*;
use crate::buffer::{Baseline, DiskState, FileStamp};
use crate::display_map::TabWidth;
use crate::editor::edit_tests::edit;
use crate::editor::{Gutter, Status};
use crate::load::decode_all;
use crate::selection::{Selection, SelectionSet};
use crate::window::ViewSize;

const STAMP: FileStamp = FileStamp {
    modified: std::time::UNIX_EPOCH,
    len: 1,
    mode: 0,
    identity: None,
};

const A: &str = "/w/a.rs";

/// An editor on `/w/a.rs`, 6 rows high, with breakpoints on its lines at `rows`, whose text now is the one
/// a program was built from.
fn built(rows: &[usize]) -> (Editor, BufferId) {
    let mut buffer = Buffer::visiting(A.into());
    let text = "one\ntwo\nthree\nfour\nfive\n";
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(A)]));
    buffer.set_baseline(Baseline {
        location: A.into(),
        file: Some(STAMP),
    });
    for row in rows {
        buffer.toggle_breakpoint(*row);
    }
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(6, 40));
    let id = editor.window().buffer();
    let same = DiskState::File(STAMP);
    let seen: Vec<_> = (editor.keep_built_texts(Path::new("/w")).into_iter())
        .map(|file| (file, same, same))
        .collect();
    editor.built_files_seen(&seen);
    (editor, id)
}

/// Shows the program at the row `stopped` of the text built from, with the breakpoint of its row `refused`
/// not placed.
fn show(editor: &mut Editor, id: BufferId, stopped: Option<usize>, refused: Option<usize>) {
    let stopped = stopped.map(|row| (Path::new(A), row));
    let why = |_: &Path, row| (Some(row) == refused).then(|| "no code there".to_owned());
    let rows = editor.debug_rows(id, stopped, why);
    editor.set_debug_rows(vec![(id, rows)]);
    editor.fit_gutter();
}

fn marks(editor: &Editor) -> Vec<Option<LineMark>> {
    let mut gutter = Gutter::default();
    editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
    gutter.marks().to_vec()
}

fn point(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections =
        SelectionSet::from_parts(vec![Selection::at(offset)], 0).unwrap();
}

/// What the selected window's header says, and whether as a stop.
fn header(editor: &Editor) -> (String, bool) {
    let mut status = Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert!(status.modeline().contains(&status.debug));
    (status.debug.trim_end().to_owned(), status.debug_stopped)
}

fn debugged(root: &str, state: DebugState) -> Debugged {
    Debugged {
        root: root.into(),
        state,
    }
}

#[test]
fn each_line_has_the_mark_of_what_the_debugger_told() {
    let (mut editor, id) = built(&[0, 1, 2]);
    show(&mut editor, id, Some(1), Some(2));
    assert_eq!(
        marks(&editor)[..4],
        [
            Some(LineMark::Breakpoint),
            Some(LineMark::StoppedAtBreakpoint),
            Some(LineMark::NotPlaced),
            None
        ]
    );
    show(&mut editor, id, Some(3), None);
    assert_eq!(marks(&editor)[3], Some(LineMark::Stopped));
    assert_eq!(marks(&editor)[2], Some(LineMark::Breakpoint));
    editor.set_debug_rows(Vec::new());
    assert_eq!(marks(&editor)[3], None);
}

#[test]
fn a_stop_has_a_sign_column_and_a_band_in_a_file_with_no_breakpoint() {
    let (mut editor, id) = built(&[]);
    assert_eq!(editor.tiled_regions().gutter.columns, 0);
    show(&mut editor, id, Some(1), None);
    assert_eq!(editor.tiled_regions().gutter.columns, 1);
    let window = editor.tiled().0.id();
    let band = editor.stopped_line_cells(window, &editor.screen_now());
    let text = editor.tiled_regions().text;
    let band = band.unwrap();
    assert_eq!((band.row, band.rows), (text.row + 1, 1));
    assert_eq!((band.column, band.columns), (text.column, text.columns));
    editor.set_debug_rows(Vec::new());
    editor.fit_gutter();
    assert_eq!(editor.tiled_regions().gutter.columns, 0);
}

#[test]
fn a_caller_s_line_has_a_band_of_its_own_and_no_mark() {
    let (mut editor, id) = built(&[]);
    let rows = DebugRows {
        caller: Some(2),
        ..DebugRows::default()
    };
    editor.set_debug_rows(vec![(id, rows)]);
    editor.fit_gutter();
    let (window, screen) = (editor.tiled().0.id(), editor.screen_now());
    let band = editor.caller_line_cells(window, &screen).unwrap();
    assert_eq!(band.row, editor.tiled_regions().text.row + 2);
    assert_eq!(editor.stopped_line_cells(window, &screen), None);
    assert!(marks(&editor).iter().all(Option::is_none));
}

#[test]
fn the_marks_are_where_the_lines_built_from_are_now() {
    let (mut editor, id) = built(&[3]);
    editor.apply_edits(id, &[edit(0..0, "zero\n")]).unwrap();
    show(&mut editor, id, Some(1), Some(3));
    let marks = marks(&editor);
    assert_eq!(marks[2], Some(LineMark::Stopped));
    assert_eq!(marks[4], Some(LineMark::NotPlaced));
}

#[test]
fn a_fold_shows_a_stop_it_hides_and_is_hollow_only_if_none_in_it_was_placed() {
    let (mut editor, id) = built(&[1, 2]);
    assert!(editor.fold(id, 3..13, "…"));
    show(&mut editor, id, None, Some(1));
    assert_eq!(marks(&editor)[0], Some(LineMark::Breakpoint));
    show(&mut editor, id, None, None);
    assert_eq!(marks(&editor)[0], Some(LineMark::Breakpoint));
    show(&mut editor, id, Some(2), None);
    assert_eq!(marks(&editor)[0], Some(LineMark::StoppedAtBreakpoint));
    let (mut editor, id) = built(&[1]);
    assert!(editor.fold(id, 3..13, "…"));
    show(&mut editor, id, None, Some(1));
    assert_eq!(marks(&editor)[0], Some(LineMark::NotPlaced));
}

#[test]
fn why_a_breakpoint_was_not_placed_is_known_on_its_line_alone() {
    let (mut editor, id) = built(&[1]);
    // A line that is new since the build, with a breakpoint: `one`, `new`, `two`.
    editor.apply_edits(id, &[edit(4..4, "new\n")]).unwrap();
    editor.buffer_mut(id).unwrap().toggle_breakpoint(1);
    show(&mut editor, id, None, Some(1));
    point(&mut editor, 5);
    let changed = Some("the line is not in the program that was built");
    assert_eq!(editor.breakpoint_not_placed_at_point(), changed);
    point(&mut editor, 9);
    let told = Some("no code there");
    assert_eq!(editor.breakpoint_not_placed_at_point(), told);
    point(&mut editor, 1);
    assert_eq!(editor.breakpoint_not_placed_at_point(), None);
    // Taken away, before the rows are worked out again.
    editor.buffer_mut(id).unwrap().toggle_breakpoint(2);
    point(&mut editor, 9);
    assert_eq!(editor.breakpoint_not_placed_at_point(), None);
}

#[test]
fn a_header_says_how_long_a_program_runs_and_where_it_stands() {
    let (mut editor, _) = built(&[]);
    // No project has the file: its directory is its root.
    let says = |editor: &mut Editor, root, state| {
        editor.set_debugged(vec![debugged(root, state)]);
        header(editor)
    };
    let mut in_w = |state| says(&mut editor, "/w", state);
    let runs = |seconds| DebugState::Runs { seconds };
    assert_eq!(in_w(DebugState::Starts), ("debug: starting".into(), false));
    assert_eq!(in_w(runs(42)), ("debug 0:42".into(), false));
    assert_eq!(in_w(runs(3723)), ("debug 1:02:03".into(), false));
    assert_eq!(in_w(DebugState::Ends), ("debug: ending".into(), false));
    let at = |path: &str| DebugState::Stands(Some((path.into(), 30)));
    assert_eq!(in_w(at(A)), ("stopped".into(), true));
    let elsewhere = ("stopped: total.rs:31".to_owned(), true);
    assert_eq!(in_w(at("/w/total.rs")), elsewhere);
    assert_eq!(in_w(DebugState::Stands(None)), ("stopped".into(), true));
    // Of another project's program only that it stands.
    assert_eq!(says(&mut editor, "/v", runs(1)), (String::new(), false));
    assert_eq!(says(&mut editor, "/v", at("/v/total.rs")), elsewhere);
    editor.set_debugged(Vec::new());
    assert_eq!(header(&editor), (String::new(), false));
}
