//! Tests of a file's named previews as rows, and of the buffer that lists them (ADR 0360).
//!
//! Must not depend on: `command` or `keymap`.

use crate::buffer::{Buffer, Mode};
use crate::editor::{Editor, NamedPreview, OwnPreviews, PreviewRequest, ReviewCells, Status};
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
    let previews = editor
        .named_previews(editor.window().buffer(), &OwnPreviews::new())
        .unwrap();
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
            own: None,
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
    let rows = editor
        .named_previews(editor.window().buffer(), &OwnPreviews::new())
        .unwrap();
    let said: Vec<_> = (rows.iter())
        .map(|row| (row.name.as_str(), row.line))
        .collect();
    assert_eq!(said, [("a", 1), ("b", 2), ("G", 4), ("I", 8)]);
    assert_eq!(rows[1].start..rows[1].end, find("@P(\"b\")"));
    assert_eq!(rows[0].definition, find("fun F() {}"));
    assert_eq!(rows[1].definition, rows[0].definition);
    let of: Vec<_> = (rows.iter())
        .map(|row| (row.function.as_str(), row.own.as_deref()))
        .collect();
    let named = [("F", Some("a")), ("F", Some("b")), ("G", None), ("I", None)];
    assert_eq!(of, named);
}

/// An annotation of Google's has a row for each preview it stands for, by its function's name and its
/// own, all on the annotation's line. One whose name only starts the same has one row.
#[test]
fn googles_annotations_are_a_row_for_each_of_their_previews() {
    let rows_of = |annotation: &str| {
        let text = format!("{annotation}\nfun F() {{}}\n");
        let mut buffer = Buffer::from_text("A.kt", &text);
        buffer.set_mode(Mode::Kotlin);
        let mark = Defun {
            range: 0..annotation.len(),
            name: 0..0,
            kind: DefunKind::Mark,
        };
        let start = annotation.len() + 1;
        let function = Defun {
            range: start..start + "fun F() {}".len(),
            name: start + 4..start + 5,
            kind: DefunKind::Preview,
        };
        let mut defuns = Defuns::new();
        defuns.replace(0..text.len(), vec![mark, function]);
        let revision = buffer.revision();
        assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
        assert!(buffer.take_defuns(revision, defuns));
        let editor = Editor::with_buffer(buffer);
        editor
            .named_previews(editor.window().buffer(), &OwnPreviews::new())
            .unwrap()
    };
    for annotation in [
        "@PreviewLightDark",
        "@a.b.PreviewLightDark",
        "@PreviewLightDark()",
    ] {
        let rows = rows_of(annotation);
        let said: Vec<_> = (rows.iter())
            .map(|row| (row.name.as_str(), row.own.as_deref(), row.line))
            .collect();
        let both = [
            ("F · Light", Some("Light"), 1),
            ("F · Dark", Some("Dark"), 1),
        ];
        assert_eq!(said, both, "{annotation}");
        assert!((rows.iter()).all(|row| (row.start..row.end) == (0..annotation.len())));
    }
    for (annotation, count) in [
        ("@PreviewDynamicColors", 4),
        ("@PreviewScreenSizes", 5),
        ("@PreviewFontScale", 7),
        ("@Preview", 1),
        ("@PreviewLightDarkMine", 1),
        ("@PreviewLightDark.Other", 1),
    ] {
        assert_eq!(rows_of(annotation).len(), count, "{annotation}");
    }
}

#[test]
fn none_are_known_before_a_report_or_where_a_secret_may_be() {
    let mut editor = editor();
    let id = editor.window().buffer();
    assert!(editor.buffer_mut(id).unwrap().treat_as_secret());
    assert!(editor.named_previews(id, &OwnPreviews::new()).is_none());
    let plain = Editor::with_buffer(Buffer::from_text("A.swift", CODE));
    assert!(
        plain
            .named_previews(plain.window().buffer(), &OwnPreviews::new())
            .is_none()
    );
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

/// A function with one of the project's own annotations has a row for each preview that stands for,
/// also where that has Google's name. With none known, it has no row, and Google's its own.
#[test]
fn a_projects_own_annotations_have_a_row_for_each_of_their_previews() {
    const KOTLIN: &str = "@Cards\nfun F() {}\n@PreviewLightDark\nfun G() {}\n@Kept\nclass C\n";
    let mut buffer = Buffer::from_text("A.kt", KOTLIN);
    buffer.set_mode(Mode::Kotlin);
    let one = |whole: &str, name: &str, kind| {
        let start = KOTLIN.find(whole).unwrap();
        let named = start + whole.find(name).unwrap();
        Defun {
            range: start..start + whole.len(),
            name: named..named + name.len(),
            kind,
        }
    };
    let mut defuns = Defuns::new();
    let found = vec![
        one("@Cards", "", DefunKind::Annotation),
        one("fun F() {}", "F", DefunKind::Function),
        one("@PreviewLightDark", "", DefunKind::Mark),
        one("fun G() {}", "G", DefunKind::Preview),
        one("@Kept", "", DefunKind::Annotation),
        one("class C", "C", DefunKind::Type),
    ];
    defuns.replace(0..KOTLIN.len(), found);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(KOTLIN.len())));
    assert!(buffer.take_defuns(revision, defuns));
    let editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    let rows = |own: &OwnPreviews| -> Vec<(String, usize)> {
        (editor.named_previews(id, own).unwrap().into_iter())
            .map(|row| (row.name, row.line))
            .collect()
    };
    let is = |rows: &[(&str, usize)]| -> Vec<(String, usize)> {
        (rows.iter())
            .map(|(name, line)| ((*name).to_owned(), *line))
            .collect()
    };
    assert_eq!(
        rows(&OwnPreviews::new()),
        is(&[("G · Light", 3), ("G · Dark", 3)])
    );
    let own = OwnPreviews::from([
        ("Cards".to_owned(), vec![Some("Small".to_owned()), None]),
        ("PreviewLightDark".to_owned(), vec![Some("Day".to_owned())]),
    ]);
    assert_eq!(
        rows(&own),
        is(&[("F · Small", 1), ("F", 1), ("G · Day", 3)])
    );
    let names: Vec<_> = editor.function_annotations(id).into_iter().collect();
    assert_eq!(names, ["Cards", "PreviewLightDark"]);
}
