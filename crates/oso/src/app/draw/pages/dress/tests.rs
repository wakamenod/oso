//! Tests of what is drawn over a web page's view (ADR 0313, as amended): the selected page's
//! chip, its page line after the frame's marks, a page not selected with its name pill and its
//! dim, oso's words on a page that is not secure, and nothing under the modeline layout.
//!
//! Must not depend on: the browser or the window layer; a frame only reads the editor's state.

use oso_core::buffer::{PageKeys, PageLine, PageSecurity};
use oso_core::editor::{AgentChannel, DictationMark, Editor};
use oso_core::frame::{CellRect, FrameSize, Way, WindowLine};
use oso_core::window::WindowId;
use oso_render::Face;

use super::super::super::tiled::statuses_into;
use super::{Corner, PageDress, page_dresses, selected_chip};

/// A frame of 160 columns under `line`, a file's window on the left and a page's on the right,
/// the page's selected if `page_selected`: the editor, and the page's window.
fn frame(line: WindowLine, page_selected: bool, security: PageSecurity) -> (Editor, WindowId) {
    let mut editor = Editor::default();
    editor.set_window_line(line);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 160,
    });
    let right = editor.split_window(Way::Across, page_selected).unwrap();
    let page = editor.add_page_buffer("*web: example.com*");
    let left = editor.window().id();
    if !page_selected {
        editor.select_window(right);
    }
    editor.show(page);
    if !page_selected {
        editor.select_window(left);
    }
    editor.set_page_line(
        page,
        PageLine {
            security,
            origin: "example.com".into(),
            path: "/a/b".into(),
            title: "A title".into(),
            keys: if page_selected {
                PageKeys::Page
            } else {
                PageKeys::Unsaid
            },
            zoom: Some(120),
            ..PageLine::default()
        },
    );
    (editor, right)
}

fn dresses(editor: &Editor, dim: f32) -> Vec<PageDress> {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let mut out = Vec::new();
    page_dresses(editor, &statuses, dim, &mut out);
    out
}

fn text(spans: &[(String, Face)]) -> String {
    spans.iter().map(|(text, _)| text.as_str()).collect()
}

#[test]
fn the_selected_page_s_chip_says_its_whole_line_at_its_top_right() {
    let (editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    assert_eq!(dresses.len(), 1, "the file's window has none");
    let dress = &dresses[0];
    assert_eq!(dress.window, page);
    assert!(!dress.dimmed, "in use");
    let (corner, spans) = dress.chip.as_ref().unwrap();
    assert_eq!(*corner, Corner::TopRight);
    assert_eq!(text(spans), "https  example.com/a/b  A title  page  120%");
    // The path and the title dim, as the modeline draws them.
    let face_of = |part: &str| {
        spans
            .iter()
            .find(|(text, _)| text.contains(part))
            .unwrap()
            .1
    };
    assert_eq!(face_of("example.com"), Face::Float);
    assert_eq!(face_of("/a/b"), Face::Prompt);
    assert_eq!(face_of("A title"), Face::Prompt);
    assert_eq!(face_of("https"), Face::Float);
}

#[test]
fn the_selected_page_s_chip_carries_the_frame_s_marks_first() {
    let (mut editor, _) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_agent_channel(AgentChannel::Connected);
    editor.set_dictation_mark(DictationMark::Recording);
    let dresses = dresses(&editor, 0.0);
    let (_, spans) = dresses[0].chip.as_ref().unwrap();
    let said = text(spans);
    assert!(
        said.starts_with("Agent  ● REC  https  example.com"),
        "{said:?}"
    );
    assert!(said.contains("● REC"), "{said:?}");
    assert!(said.ends_with("120%"), "{said:?}");
    let agent = spans
        .iter()
        .find(|(text, _)| text.contains("Agent"))
        .unwrap();
    assert_eq!(agent.1, Face::Warning, "bright while an agent is connected");
    let rec = spans.iter().find(|(text, _)| text.contains("REC")).unwrap();
    assert_eq!(rec.1, Face::Dictation);
}

#[test]
fn a_page_not_selected_has_its_name_pill_at_its_top_left_and_is_dimmed() {
    let (editor, page) = frame(WindowLine::Header, false, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    let dress = &dresses[0];
    assert_eq!(dress.window, page);
    assert!(dress.dimmed);
    let (corner, spans) = dress.chip.as_ref().unwrap();
    assert_eq!(*corner, Corner::TopLeft);
    assert_eq!(spans, &[("*web: example.com*".to_owned(), Face::Float)]);
    // `[ui] inactive_dim = 0` dims nothing.
    assert!(!self::dresses(&editor, 0.0)[0].dimmed);
}

#[test]
fn a_page_that_is_not_plain_https_says_so_in_the_warning_face() {
    for security in [
        PageSecurity::NotSecure,
        PageSecurity::CertificateRefused,
        PageSecurity::Failed,
        PageSecurity::Ended,
    ] {
        let (editor, _) = frame(WindowLine::Header, false, security);
        let (_, pill) = dresses(&editor, 0.12)[0].chip.clone().unwrap();
        assert_eq!(pill.len(), 2, "{security:?}");
        assert_eq!(pill[1].1, Face::Warning, "{security:?}");
        let (editor, _) = frame(WindowLine::Header, true, security);
        let (_, chip) = dresses(&editor, 0.12)[0].chip.clone().unwrap();
        assert_eq!(chip[0].1, Face::Warning, "{security:?}");
    }
}

#[test]
fn under_the_modeline_layout_a_page_has_no_chip_and_is_still_dimmed() {
    let (editor, _) = frame(WindowLine::Modeline, false, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    assert_eq!(dresses[0].chip, None);
    assert!(dresses[0].dimmed);
}

#[test]
fn one_window_is_never_dimmed() {
    let mut editor = Editor::default();
    editor.set_window_line(WindowLine::Header);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 160,
    });
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    let dresses = dresses(&editor, 0.3);
    assert!(!dresses[0].dimmed);
}

/// Under toasts, a message over the selected page is a toast's chip at the top right of its
/// text, below the status chip's row; an error has its edge and the text `✕`; a tell, as the
/// hint letters, is at the bottom left; and nothing under `"echo"` (ADR 0323).
#[test]
fn under_toasts_the_selected_pages_message_and_tell_are_a_toasts_chip() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    let area = editor.frame().regions(page).unwrap().text;
    editor.echo("Saved");
    assert_eq!(dresses(&editor, 0.0)[0].tell, None, "not under echo");
    editor.set_toasts(true);
    let tell = dresses(&editor, 0.0)[0].tell.clone().expect("a chip");
    let rows: Vec<String> = tell.rows.iter().map(|row| text(row)).collect();
    assert_eq!(rows, ["Saved"]);
    assert!(!tell.error);
    let at = tell.cells;
    assert_eq!(at.row, 1, "below the status chip's row");
    assert_eq!(
        at.column + at.columns,
        area.columns - 1,
        "a column in from the right"
    );
    assert_eq!((at.rows, at.columns), (1, "Saved".len() + 2));

    editor.echo_error("C-x C-z is undefined");
    let tell = dresses(&editor, 0.0)[0].tell.clone().unwrap();
    assert!(tell.error);
    assert_eq!(tell.rows[0][0], ("✕ ".to_owned(), Face::EchoError));

    editor.echo_as_tell("Hint: AB");
    let tell = dresses(&editor, 0.0)[0].tell.clone().unwrap();
    assert_eq!(
        tell.cells,
        CellRect {
            row: area.rows - 1,
            column: 1,
            rows: 1,
            columns: "Hint: AB".len() + 2,
        },
        "the bottom left"
    );
}

#[test]
fn under_toasts_the_selected_pages_chip_starts_with_the_warnings() {
    let mut status = oso_core::editor::Status::default();
    status.space = "main".into();
    let spans = selected_chip(&status, "⚠ docks hidden  ", false);
    assert_eq!(spans[0], ("⚠ docks hidden  ".to_owned(), Face::Warning));
    assert_eq!(text(&spans), "⚠ docks hidden  main");
}
