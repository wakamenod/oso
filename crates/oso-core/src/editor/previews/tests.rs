//! Tests of a file's named previews as rows, and of the buffer that lists them (ADR 0360).
//!
//! Must not depend on: `command` or `keymap`.

use crate::buffer::{Buffer, Mode};
use crate::editor::{Editor, NamedPreview, PreviewRequest, ReviewCells, Status};
use crate::frame::CellRect;
use crate::syntax::{Defun, DefunKind, Defuns, Highlight, Highlights};
use crate::window::Screen;

const CODE: &str = "struct A {}\n#Preview(\"one\") { A() }\n#Preview { A() }\n";

/// An editor on a Swift buffer of [`CODE`] whose worker found its definitions.
fn editor() -> Editor {
    let mut buffer = Buffer::from_text("A.swift", CODE);
    buffer.set_mode(Mode::Swift);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(CODE.len())));
    let defun = |part: &str, name: std::ops::Range<usize>, kind| {
        let start = CODE.find(part).unwrap();
        Defun {
            range: start..start + part.len(),
            name: start + name.start..start + name.end,
            kind,
        }
    };
    let mut defuns = Defuns::new();
    defuns.replace(
        0..CODE.len(),
        vec![
            defun("struct A {}", 7..8, DefunKind::Type),
            defun("#Preview(\"one\") { A() }", 10..13, DefunKind::Preview),
            defun("#Preview { A() }", 0..0, DefunKind::Preview),
        ],
    );
    assert!(buffer.take_defuns(revision, defuns));
    Editor::with_buffer(buffer)
}

#[test]
fn the_previews_are_rows_with_their_names_and_lines() {
    let editor = editor();
    let previews = editor.named_previews(editor.window().buffer()).unwrap();
    let at = CODE.find("#Preview {").unwrap();
    assert_eq!(previews.len(), 2, "the type is none");
    assert_eq!((previews[0].name.as_str(), previews[0].line), ("one", 2));
    assert_eq!(
        previews[1],
        NamedPreview {
            name: String::new(),
            line: 3,
            start: at,
            end: at + "#Preview { A() }".len(),
            definition: at..at + "#Preview { A() }".len(),
            function: String::new(),
            named: false,
        }
    );
}

/// Each `@Preview` of a function is a row, by its own name or else the function's. One whose function
/// is no preview for a moment is not the next one's.
#[test]
fn a_functions_marks_are_rows_of_their_own() {
    const KOTLIN: &str =
        "@P(\"a\")\n@P(\"b\")\nfun F() {}\n@P\nfun G() {}\n@P(\"lost\")\nfun H() {}\nfun I() {}\n";
    let mut buffer = Buffer::from_text("A.kt", KOTLIN);
    buffer.set_mode(Mode::Kotlin);
    let revision = buffer.revision();
    let find = |part: &str| {
        let start = KOTLIN.find(part).unwrap();
        start..start + part.len()
    };
    let one = |whole: &str, name: &str, kind| Defun {
        range: find(whole),
        name: match name {
            "" => find(whole).start..find(whole).start,
            name => find(name),
        },
        kind,
    };
    let mut defuns = Defuns::new();
    defuns.replace(
        0..KOTLIN.len(),
        vec![
            one("@P(\"a\")", "a", DefunKind::Mark),
            one("@P(\"b\")", "b", DefunKind::Mark),
            one("fun F() {}", "F", DefunKind::Preview),
            Defun {
                range: find("@P\n").start..find("@P\n").end - 1,
                ..one("@P\n", "", DefunKind::Mark)
            },
            one("fun G() {}", "G", DefunKind::Preview),
            one("@P(\"lost\")", "lost", DefunKind::Mark),
            one("fun H() {}", "H", DefunKind::Function),
            one("fun I() {}", "I", DefunKind::Preview),
        ],
    );
    assert!(buffer.take_highlights(revision, Highlights::new(KOTLIN.len())));
    assert!(buffer.take_defuns(revision, defuns));
    let editor = Editor::with_buffer(buffer);
    let rows = editor.named_previews(editor.window().buffer()).unwrap();
    let said: Vec<_> = (rows.iter())
        .map(|row| (row.name.as_str(), row.line))
        .collect();
    assert_eq!(said, [("a", 1), ("b", 2), ("G", 4), ("I", 8)]);
    assert_eq!(rows[1].start..rows[1].end, find("@P(\"b\")"));
    assert_eq!(rows[0].definition, find("fun F() {}"));
    assert_eq!(rows[1].definition, rows[0].definition);
    let of: Vec<_> = (rows.iter())
        .map(|row| (row.function.as_str(), row.named))
        .collect();
    assert_eq!(of, [("F", true), ("F", true), ("G", false), ("I", false)]);
}

#[test]
fn none_are_known_before_a_report_or_where_a_secret_may_be() {
    let mut editor = editor();
    let id = editor.window().buffer();
    assert!(editor.buffer_mut(id).unwrap().treat_as_secret());
    assert!(editor.named_previews(id).is_none());
    let plain = Editor::with_buffer(Buffer::from_text("A.swift", CODE));
    assert!(plain.named_previews(plain.window().buffer()).is_none());
}

#[test]
fn the_list_is_kept_from_agents_and_its_header_names_the_file() {
    let mut editor = editor();
    let id = editor.add_previews();
    let mut faces = Highlights::new(8);
    faces.replace(4..7, [(3, Some(Highlight::EnghiCurrent))]);
    editor.show(id);
    editor.set_previews(id, "A.swift", ("one\ntwo\n", faces), 1);
    let (window, buffer) = editor.current();
    assert!(buffer.withheld_from_agents() && buffer.read_only().is_some());
    assert_eq!(window.selections.primary().cursor, 4);
    let shown = buffer.highlights().unwrap();
    assert_eq!(shown.at(4), Some(Highlight::EnghiCurrent));
    let area = editor.frame().regions(editor.window().id()).unwrap().text;
    let mut screen = Screen::default();
    editor.screen_of(editor.window().id(), &mut screen);
    let mut cells = ReviewCells::default();
    editor.review_cells(editor.window().id(), &screen, &mut cells);
    let row = CellRect {
        row: area.row + 1,
        rows: 1,
        ..area
    };
    assert_eq!(cells.chosen, [row], "the whole row is filled");
    let mut status = Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert_eq!(status.name_parts(), ("--", "preview  A.swift"));
    assert_eq!(status.state, "");
    editor.kill_by_person(id, false).unwrap();
    assert!(editor.buffer(id).is_none());
}

#[test]
fn requests_are_taken_once_and_going_to_one_sets_the_mark() {
    let mut editor = editor();
    editor.request_preview(PreviewRequest::Open);
    assert_eq!(editor.take_preview_requests(), [PreviewRequest::Open]);
    assert!(editor.take_preview_requests().is_empty());
    let at = CODE.find("#Preview {").unwrap();
    editor.go_to_preview(at);
    let primary = editor.window().selections.primary();
    assert_eq!((primary.cursor, primary.mark), (at, Some(0)));
}

#[test]
fn c_g_asks_for_an_end_only_while_one_is_drawn() {
    let mut editor = editor();
    editor.stop_preview();
    assert!(editor.take_preview_requests().is_empty());
    editor.set_preview_drawing(true);
    editor.stop_preview();
    assert_eq!(editor.take_preview_requests(), [PreviewRequest::Stop]);
}
