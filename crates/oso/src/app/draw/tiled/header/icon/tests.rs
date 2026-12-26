//! Tests of the icon before a header's name (ADR 0355): which it is, where it is in the row, and that
//! a narrow row keeps it; and which spans of a row are images.
//!
//! Must not depend on: a picture's shape or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, Mode};
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, Status};
use oso_core::frame::{FrameSize, WindowLine};
use oso_core::minibuffer::cells_of;
use oso_render::PaneContent;

use super::super::{AT_NAME, StatusRow, header};
use super::*;
use crate::app::draw::tiled::modeline::statuses_into;
use crate::app::draw::{Cells, with_panes};

const RUST: Shown = (Icon::Rust, Face::IconOrange);

fn editor(buffer: Buffer) -> Editor {
    let mut editor = Editor::with_buffer(buffer);
    editor.set_window_line(WindowLine::Header);
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    editor
}

fn status_of(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    status
}

fn shown(editor: &Editor) -> Option<Shown> {
    of(editor, editor.window().id())
}

#[test]
fn a_window_has_the_icon_that_the_lists_have() {
    let file = editor(Buffer::from_text("tide.rs", "fn main() {}"));
    assert_eq!(shown(&file), Some(RUST));
    let mut session = Editor::default();
    let host = session.add_native_session_buffer("*claude: s*");
    session.show(host);
    assert_eq!(shown(&session), Some((Icon::Session, Face::IconSky)));
    for (mode, icon) in [
        (Mode::GitStatus, Icon::Branch),
        (Mode::Sessions, Icon::Session),
        (Mode::Page, Icon::WebPage),
    ] {
        let mut editor = Editor::default();
        let list = editor.add_internal_buffer("*list*".to_owned(), mode);
        editor.show(list);
        assert_eq!(shown(&editor).unwrap().0, icon, "{mode:?}");
    }
}

#[test]
fn the_icon_is_between_the_mark_and_the_name_and_none_with_marks_as_text() {
    let editor = editor(Buffer::from_text("tide.rs", "fn main() {}"));
    let status = &status_of(&editor);
    let window = &editor.frame().windows()[0];
    for (as_images, lead) in [(true, 3), (false, 0)] {
        let place = Place::of(&editor, window, as_images);
        let row = StatusRow::of(status, (None, false, None), None, &place);
        let StatusRow::Header(header) = row else {
            panic!("a header");
        };
        let text: String = header.spans.iter().map(|span| span.text).collect();
        assert_eq!(cells_of(&text), 80);
        let before: usize = header.spans[AT_ICON..AT_NAME]
            .iter()
            .map(|span| cells_of(span.text))
            .sum();
        assert_eq!(before, lead);
    }
}

/// The name is cut and the icon is not, however narrow the row is.
#[test]
fn a_narrow_row_keeps_the_icon() {
    let editor = editor(Buffer::from_text("a_long_name_of_a_file.rs", "x"));
    let status = &status_of(&editor);
    for columns in 8..80 {
        let laid = header(status, (None, false, None), (columns, None, Some(RUST)));
        let text: String = laid.spans.iter().map(|span| span.text).collect();
        assert_eq!(laid.spans[AT_ICON].text, Icon::Rust.text(), "{columns}");
        assert_eq!(laid.spans[AT_ICON_GAP].text, AFTER, "{columns}");
        assert_eq!(cells_of(&text), columns, "{text:?}");
    }
}

/// The selected window's pill is lighter than a list, and an orange is too faint on it.
#[test]
fn an_orange_icon_is_lighter_on_the_selected_pill_alone() {
    assert_eq!(on_pill_of(Face::IconOrange, true), Face::HeaderIconOrange);
    assert_eq!(on_pill_of(Face::IconOrange, false), Face::IconOrange);
    assert_eq!(on_pill_of(Face::IconBlue, true), Face::IconBlue);
}

#[test]
fn a_mark_and_an_icon_are_images_where_the_row_has_them() {
    assert_eq!(
        marks((false, false), false),
        [(0, AT_WAITING), (0, AT_DONE)]
    );
    assert_eq!(marks((true, false), false)[0], (0, AT_MARK));
    assert_eq!(marks((false, true), false)[0], (0, AT_ICON));
    assert_eq!(marks((true, true), false).len(), 4);
    for shown in [(false, false), (true, false), (false, true), (true, true)] {
        let (still, turns) = (marks(shown, false), marks(shown, true));
        assert_eq!(turns.split_last(), Some((&(0, AT_UPDATE), still)));
    }
}

/// While `C-x b` previews another buffer behind its float (ADR 0232), the header has that buffer's
/// name, and so its icon.
#[test]
fn a_buffer_shown_behind_the_prompt_has_its_own_icon() {
    let mut editor = editor(Buffer::from_text("notes.md", "# Tides"));
    editor.add_buffer(Buffer::from_text("tide.rs", "fn main() {}"));
    let before = shown(&editor);
    let rows = vec![Candidate::new("tide.rs", "", "")];
    let style = CompletionStyle {
        given_order: true,
        behind: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Switch to buffer:", "buffer", rows.into(), style)
        .unwrap();
    editor.follow_cursor();
    let id = editor.tiled().0.id();
    assert_ne!(before, Some(RUST));
    assert_eq!(of(&editor, id), Some(RUST));
}

/// A read-only buffer's pill marks its `%`, which draws as a lock (ADR 0231); a buffer that is
/// not read-only marks its icon and the sessions' marks, and with marks as text nothing is marked.
#[test]
fn a_read_only_buffer_s_pill_marks_its_lock() {
    let marks = |buffer: Buffer, as_text: bool| {
        let editor = editor(buffer);
        let mut statuses = Vec::new();
        statuses_into(&editor, &mut statuses);
        let mut cells = Cells::default();
        cells.looks.marks_as_text = as_text;
        with_panes(&editor, &statuses, &mut cells, |panes| {
            (panes.iter()).find_map(|pane| match &pane.content {
                PaneContent::MarkedLines(marked) if pane.region.row == 0 => {
                    Some(marked.marks.to_vec())
                }
                _ => None,
            })
        })
    };
    let locked = || Buffer::from_bytes("bad.txt", b"a\xff\n");
    let status = status_of(&editor(locked()));
    let laid = header(&status, (None, false, None), (80, None, None));
    assert_eq!(laid.spans[AT_MARK].text, "% ");
    assert_eq!(
        marks(locked(), false),
        Some(vec![
            (0, AT_MARK),
            (0, AT_ICON),
            (0, AT_WAITING),
            (0, AT_DONE)
        ])
    );
    let plain = || Buffer::from_text("main.txt", "text\n");
    assert_eq!(
        marks(plain(), false),
        Some(vec![(0, AT_ICON), (0, AT_WAITING), (0, AT_DONE)])
    );
    assert_eq!(marks(locked(), true), Some(vec![]));
}
