//! Tests of a window's header (ADR 0300, ADR 0314): its pill, its right group and its hairline,
//! a region's size, what a narrow row drops and in which order, what a window not selected keeps, and its panes.
//!
//! Must not depend on: the window or the renderer; a status's layout and a frame's panes are read.

use oso_core::buffer::{Buffer, Mode, Replacement};
use oso_core::editor::{Editor, ServerFace, Status};
use oso_core::frame::{FrameSize, Way, WindowLine};
use oso_core::project::{Found, RootIdentity};
use oso_core::selection::{MarkActive, Selection, SelectionSet};
use oso_render::{Face, Layer, PaneContent};

use super::{AT_DONE, AT_MARK, AT_WAITING, Header};
use crate::app::draw::tiled::modeline::statuses_into;
use crate::app::draw::{Cells, with_panes};

fn editor(buffer: Buffer, columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize { rows: 10, columns });
    editor
}

fn status_of(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    status
}

/// `status`'s header in `columns` cells, with no review's key.
fn header(status: &Status, columns: usize) -> Header<'_> {
    super::header(status, (None, false, None), (columns, None))
}

/// As [`header`], where a done word may show (ADR 0301, as amended).
fn header_saying(status: &Status, columns: usize) -> Header<'_> {
    super::header(status, (None, true, None), (columns, None))
}

/// The header's text, and its spans' that are not blank, with their faces.
fn text(header: &Header<'_>) -> String {
    header.spans.iter().map(|span| span.text).collect()
}

fn faces<'a>(header: &Header<'a>) -> Vec<(&'a str, Face)> {
    (header.spans.iter())
        .filter(|span| !span.text.trim().is_empty())
        .map(|span| (span.text, span.face))
        .collect()
}

#[test]
fn the_right_group_ends_the_row_however_wide_it_is() {
    for columns in [400, 1_000] {
        let editor = editor(Buffer::from_text("main.txt", "text\n"), columns);
        let status = status_of(&editor);
        let laid = header(&status, columns);
        let text = text(&laid);
        assert_eq!(text.len(), columns, "{text:?}");
        assert!(text.ends_with("   1:0 "), "{text:?}");
        let (start, cells) = laid.hairline.unwrap();
        assert_eq!(start + cells, columns - " 1:0 ".len());
    }
}

/// A session's buffer, selected, whose note says its usage.
fn session(columns: usize) -> Editor {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 10, columns });
    let id = editor.add_native_session_buffer("*claude: s*");
    editor.show(id);
    editor.set_mode_note(id, "ctx 3% · 7d 93% · resets 16:30".to_owned());
    editor
}

#[test]
fn the_pill_is_at_the_left_the_rest_at_the_right_and_a_hairline_between() {
    let editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    let status = status_of(&editor);
    let laid = header(&status, 80);
    let text = text(&laid);
    assert_eq!(text.chars().count(), 80, "{text:?}");
    assert!(text.starts_with(" main.txt  Fundamental   "), "{text:?}");
    assert!(
        text.ends_with("   1:0 "),
        "no UTF-8 LF, which goes without saying: {text:?}"
    );
    assert_eq!(laid.pill, (1, "main.txt  Fundamental".len()));
    assert_eq!(laid.pill_face, Face::Modeline);
    // A blank from each group either side of it.
    let start = 1 + laid.pill.1 + 2;
    assert_eq!(laid.hairline, Some((start, 80 - start - "1:0 ".len() - 1)));
    assert_eq!(
        faces(&laid),
        [
            ("main.txt", Face::HeaderName),
            ("Fundamental", Face::Prompt),
            ("1:0", Face::HeaderFaint),
        ]
    );
}

#[test]
fn an_encoding_other_than_utf_8_lf_is_said() {
    let editor = editor(Buffer::from_bytes("dos.txt", b"a\r\nb\r\n"), 80);
    let status = status_of(&editor);
    let laid = header(&status, 80);
    assert!(
        text(&laid).ends_with("   1:0  UTF-8 CRLF "),
        "{:?}",
        text(&laid)
    );
}

#[test]
fn a_modified_buffer_has_its_mark_in_the_pill() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    let id = editor.window().buffer();
    let edit = Replacement {
        range: 0..0,
        text: "a",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    let status = status_of(&editor);
    let laid = header(&status, 80);
    assert!(
        text(&laid).starts_with(" ● main.txt  Fundamental "),
        "{:?}",
        text(&laid)
    );
    assert_eq!(laid.pill, (1, "● main.txt  Fundamental".chars().count()));
    // Only the name is bold (ADR 0354), cut in its middle too.
    assert_eq!(laid.spans[AT_MARK].face, Face::Modeline);
    let cut = header(&status, 12);
    let bold: String = (cut.spans.iter())
        .filter(|span| span.face == Face::HeaderName)
        .map(|span| span.text)
        .collect();
    assert_eq!(bold, "ma….txt", "{:?}", text(&cut));
}

/// A page's text has the page's site in its name, which the pill shows whole or not at all, as a
/// part of it can read as another site (ADR 0313, "A site is never cut, as amended").
#[test]
fn the_pill_of_a_page_s_text_names_its_site_whole_or_not_at_all() {
    const SITE: &str = "bank.example.evil.example";
    let mut without = 0;
    for columns in 12..80 {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 10, columns });
        let id = editor.add_page_text_buffer(&format!("*Page: {SITE}*"));
        editor.show(id);
        let status = status_of(&editor);
        let said = text(&header(&status, columns));
        assert!(
            said.contains(SITE) || !said.contains("example"),
            "{columns}: {said:?}"
        );
        without += usize::from(said.contains("*Page: …*"));
    }
    assert!(without > 0, "a narrow row says a page's text is there");
}

/// The right group's parts go first, then the mode, then the position; the name never.
#[test]
fn a_narrow_row_drops_the_mode_then_the_position_and_keeps_the_name() {
    let editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    let status = status_of(&editor);
    let shown = |columns| {
        let laid = header(&status, columns);
        let text = text(&laid);
        assert!(
            text.chars().count() <= columns.max(6),
            "{columns}: {text:?}"
        );
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(28), ["main.txt", "Fundamental", "1:0"]);
    assert_eq!(shown(27), ["main.txt", "1:0"], "the mode first");
    assert_eq!(shown(15), ["main.txt", "1:0"]);
    assert_eq!(shown(14), ["main.txt"], "then the position");
    assert_eq!(shown(11), ["main.txt"], "the name never");
    assert_eq!(
        shown(10),
        ["ma….txt"],
        "then it is cut in its middle, its extension kept"
    );
    assert_eq!(shown(2), ["…xt"], "to three cells at least");
}

/// A region's size follows the position, and a narrow row drops it after the mode and before
/// the position (ADR 0300, Q5), as a part of one group with it (ADR 0326).
#[test]
fn a_region_s_size_follows_the_position_and_drops_before_it() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\nmore\n"), 80);
    let region = Selection {
        mark: Some(0),
        ..Selection::at(7)
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![region], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    let status = status_of(&editor);
    let shown = |columns| {
        let text = text(&header(&status, columns));
        assert!(text.chars().count() <= columns, "{columns}: {text:?}");
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let region = ["2:2", "\u{b7}", "2L", "7c"];
    assert_eq!(
        shown(36),
        [&["main.txt", "Fundamental"], &region[..]].concat()
    );
    assert_eq!(
        shown(35),
        [&["main.txt"], &region[..]].concat(),
        "the mode first"
    );
    assert_eq!(shown(22), ["main.txt", "2:2"], "then the region's size");
    assert_eq!(shown(14), ["main.txt"], "then the position");
}

/// A note is cut at its end before the mode drops (ADR 0314).
#[test]
fn a_session_s_note_is_cut_at_its_end_before_the_mode_drops() {
    let editor = session(100);
    let status = status_of(&editor);
    let full = text(&header(&status, 100));
    assert!(
        full.ends_with("   ctx 3% · 7d 93% · resets 16:30  1:0 "),
        "{full:?}"
    );
    let cut = text(&header(&status, 45));
    assert!(cut.ends_with("Session  ctx 3% · 7d 9…  1:0 "), "{cut:?}");
    assert_eq!(cut.chars().count(), 45);
    let narrow = text(&header(&status, 25));
    assert!(
        !narrow.contains("Session") && !narrow.contains("ctx"),
        "{narrow:?}"
    );
    assert!(
        narrow.contains("*claude: s*") && narrow.ends_with("1:0 "),
        "{narrow:?}"
    );
}

/// The right group is the state, the position, then where the window belongs, two blanks between
/// them and a dot between the parts of one; a project and a space of one name are said once (ADR
/// 0326).
#[test]
fn the_right_group_is_in_groups_and_says_one_name_once() {
    let editor = editor(Buffer::from_text("main.txt", "text\n"), 120);
    let mut status = status_of(&editor);
    status.lsp = "rust-analyzer  ".to_owned();
    status.lsp_face = ServerFace::Plain;
    status.waits = "waits: server  ".to_owned();
    status.project = "oso  ".to_owned();
    status.restricted = "restricted  ";
    status.space = "colours  ".to_owned();
    let full = text(&header(&status, 120));
    assert!(
        full.ends_with("   rust-analyzer · waits: server  1:0  oso · restricted · colours "),
        "{full:?}"
    );
    status.space = "oso  ".to_owned();
    let once = text(&header(&status, 120));
    // The state is quiet; what is looked up, and the dot in it, faint (ADR 0354).
    let laid = header(&status, 120);
    let right = (faces(&laid).into_iter())
        .skip_while(|(text, _)| *text != "rust-analyzer")
        .collect::<Vec<_>>();
    assert_eq!(
        right,
        [
            ("rust-analyzer", Face::Prompt),
            (" \u{b7} ", Face::Prompt),
            ("waits: server", Face::Prompt),
            ("1:0", Face::HeaderFaint),
            ("oso", Face::HeaderFaint),
            (" \u{b7} ", Face::HeaderFaint),
            ("restricted", Face::HeaderFaint),
        ]
    );
    assert!(once.ends_with("  1:0  oso · restricted "), "{once:?}");
    assert_eq!(once.chars().count(), 120);
    // The state of a narrow row drops as before, and what parted it goes with it.
    let narrow = text(&header(&status, 45));
    assert!(narrow.chars().count() <= 45, "{narrow:?}");
    assert!(
        !narrow.contains("waits") && narrow.ends_with(' '),
        "{narrow:?}"
    );
}

/// A session's toned usage keeps its severity's face in the note.
#[test]
fn a_session_s_toned_usage_keeps_its_face() {
    let mut editor = session(100);
    let id = editor.window().buffer();
    let back = " · resets 16:30".len().."7d 93% · resets 16:30".len();
    editor.set_mode_note_tone(id, Some((back, oso_core::diagnostic::Severity::Error)));
    let status = status_of(&editor);
    let laid = header(&status, 100);
    assert!(
        faces(&laid).contains(&("7d 93%", Face::DiagnosticError)),
        "{:?}",
        faces(&laid)
    );
}

/// A window not selected keeps its pill, the mode in it, its warnings and its error and warning
/// counts only (ADR 0314), all of it quiet, on the float's fill (ADR 0326).
#[test]
fn a_window_not_selected_keeps_its_pill_and_drops_its_position() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    let first = editor.window().id();
    editor.split_window(Way::Across, false).unwrap();
    let mut status = Status::default();
    editor.select_window(editor.frame().windows()[1].0);
    editor.drawn_status_into(first, &mut status);
    assert!(!status.selected);
    let laid = header(&status, 40);
    assert_eq!(laid.pill_face, Face::Float);
    assert_eq!(
        faces(&laid),
        [("main.txt", Face::Prompt), ("Fundamental", Face::Prompt)],
        "no position: {:?}",
        text(&laid)
    );
}

/// `*Spaces*` in the side window has no name of its own: its note's first part is its pill, and
/// the keys are at the right, selected or not, as they say how to enter it and how to leave it
/// (ADR 0140, "A calm pane, as amended").
#[test]
fn the_spaces_pane_s_pill_is_its_note_s_first_part() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 120);
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 44);
    let mut laid = |note: &str, selected: bool| {
        editor.set_mode_note(list, note.to_owned());
        if selected {
            editor.select_window(side);
        }
        let mut status = Status::default();
        editor.drawn_status_into(side, &mut status);
        assert_eq!(status.selected, selected);
        let laid = header(&status, 44);
        let faces = faces(&laid)
            .into_iter()
            .map(|(text, face)| (text.to_owned(), face));
        (faces.collect::<Vec<_>>(), laid.pill_face)
    };
    let pill = |name: &str, face| (name.to_owned(), face);
    assert_eq!(
        laid("Spaces by state · C-c a C-u s to enter", false),
        (
            vec![
                pill("Spaces by state", Face::Prompt),
                pill("C-c a C-u s to enter", Face::Prompt)
            ],
            Face::Float
        )
    );
    assert_eq!(
        laid("Spaces · q back · TAB fold · ? keys", true),
        (
            vec![
                pill("Spaces", Face::HeaderName),
                pill("q back · TAB fold · ? keys", Face::Prompt)
            ],
            Face::Modeline
        )
    );
}

/// The header's panes: the pill and the hairline in the tiled layer, under its text, which has
/// no background of its own (ADR 0300).
#[test]
fn a_header_draws_its_pill_and_hairline_under_its_text() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    editor.set_window_line(WindowLine::Header);
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let row = editor.frame().regions(editor.window().id()).unwrap().header;
    assert_eq!(row.row, 0);
    let drawn = with_panes(&editor, &statuses, &mut Cells::default(), |panes| {
        (panes.iter())
            .filter(|pane| pane.region.row == row.row && pane.region.rows == 1)
            .map(|pane| {
                let what = match pane.content {
                    PaneContent::Pill(face) => format!("pill {face:?}"),
                    PaneContent::Rule { ink, above, below } => {
                        format!("rule {ink:?} {above:?} {below:?}")
                    }
                    PaneContent::MarkedLines(_) => "text".to_owned(),
                    _ => "other".to_owned(),
                };
                (what, pane.layer, pane.region.column, pane.background)
            })
            .collect::<Vec<_>>()
    });
    let start = 1 + "main.txt  Fundamental".len() + 2;
    assert_eq!(
        drawn,
        [
            ("pill Modeline".to_owned(), Layer::TILED, 1, None),
            (
                "rule Divider Text Text".to_owned(),
                Layer::TILED,
                start,
                None
            ),
            ("text".to_owned(), Layer(Layer::TILED.0 + 1), 0, None),
        ]
    );
}

/// A read-only buffer's pill marks its `%`, which draws as a lock (ADR 0231); a buffer that is
/// not read-only marks only the sessions' marks, and with marks as text nothing is marked.
#[test]
fn a_read_only_buffer_s_pill_marks_its_lock() {
    let marks = |buffer: Buffer, as_text: bool| {
        let mut editor = editor(buffer, 80);
        editor.set_window_line(WindowLine::Header);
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
    let status = status_of(&editor(locked(), 80));
    assert_eq!(header(&status, 80).spans[AT_MARK].text, "% ");
    assert_eq!(
        marks(locked(), false),
        Some(vec![(0, AT_MARK), (0, AT_WAITING), (0, AT_DONE)])
    );
    let plain = || Buffer::from_text("main.txt", "text\n");
    assert_eq!(
        marks(plain(), false),
        Some(vec![(0, AT_WAITING), (0, AT_DONE)])
    );
    assert_eq!(marks(locked(), true), Some(vec![]));
}

/// Shows a review of a project of `editor`'s in its window.
fn show_review(editor: &mut Editor) {
    let path = std::path::PathBuf::from("/home/me/src/p");
    let project = editor.add_project(Found {
        root: RootIdentity {
            path,
            identity: None,
        },
        worktree_of: None,
        checked_main: None,
    });
    let (_, buffer) = editor.add_review(project, "*review: staged p*".into());
    editor.show(buffer);
}

/// A review's key for its keys is last, goes first, and only a selected review has it.
#[test]
fn a_reviews_header_names_the_key_that_lists_its_keys() {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    show_review(&mut editor);
    let status = status_of(&editor);
    let keys = (Some("?"), false, None);
    let shown = |columns| text(&super::header(&status, keys, (columns, None)));
    assert!(shown(80).ends_with("  ? keys "), "{:?}", shown(80));
    let laid = super::header(&status, keys, (80, None));
    let key = (faces(&laid).into_iter()).find(|(text, _)| *text == "?");
    assert_eq!(key, Some(("?", Face::MenuKeyStay)));
    let narrow = shown(30);
    assert!(!narrow.contains("keys"), "{narrow:?}");
    assert!(narrow.contains("*review: staged p*"), "{narrow:?}");
    assert!(!text(&header(&status, 80)).contains("keys"));
    let mut quiet = status_of(&editor);
    quiet.selected = false;
    assert!(!text(&super::header(&quiet, keys, (80, None))).contains("keys"));
}

#[test]
fn the_key_is_the_one_bound_where_the_person_types() {
    use crate::app::draw::edges::EdgeKeys;
    let dispatcher = crate::dispatch::Dispatcher::new();
    let mut keys = EdgeKeys::default();
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), 80);
    keys.update(&editor, &dispatcher, None);
    assert_eq!(keys.help(), None, "no review");
    show_review(&mut editor);
    keys.update(&editor, &dispatcher, None);
    assert_eq!(keys.help(), Some("?"));
}

/// A status whose echo line is the done word `Mark set`, with a project and a space.
fn done_status(columns: usize) -> Status {
    let mut editor = editor(Buffer::from_text("main.txt", "text\n"), columns);
    editor.done("Mark set");
    let mut status = status_of(&editor);
    assert!(status.echo_is_done());
    status.project = "oso  ".to_owned();
    status.space = "colours  ".to_owned();
    status
}

#[test]
fn a_done_word_shows_dim_left_of_the_right_group() {
    let status = done_status(117);
    let laid = header_saying(&status, 117);
    let shown = text(&laid);
    assert!(laid.says_done);
    assert_eq!(shown.chars().count(), 117, "{shown:?}");
    assert!(
        shown.ends_with(" Mark set  1:0  oso · colours "),
        "{shown:?}"
    );
    assert!(faces(&laid).contains(&("Mark set", Face::Prompt)), "dim");
    let (start, cells) = laid.hairline.unwrap();
    assert_eq!(
        start + cells + 1,
        shown.find("Mark set").unwrap(),
        "the hairline ends a blank before it"
    );
    // Not where it may not show, nor as a message.
    assert!(!text(&header(&status, 117)).contains("Mark set"));
    let mut said = editor(Buffer::from_text("main.txt", "text\n"), 117);
    said.message("Mark set");
    let plain = status_of(&said);
    assert!(!text(&header_saying(&plain, 117)).contains("Mark set"));
}

#[test]
fn a_done_word_with_no_room_between_takes_the_project_s_place_or_none() {
    let status = done_status(60);
    let wide = text(&header_saying(&status, 60));
    assert!(wide.ends_with(" Mark set  1:0  oso · colours "), "{wide:?}");
    let tight = header_saying(&status, 40);
    let shown = text(&tight);
    assert!(tight.says_done);
    assert!(shown.chars().count() <= 40, "{shown:?}");
    assert!(shown.ends_with("1:0  Mark set "), "{shown:?}");
    assert!(!shown.contains("oso"), "in their place: {shown:?}");
    let none = header_saying(&status, 24);
    let shown = text(&none);
    assert!(!none.says_done, "{shown:?}");
    assert!(shown.contains("1:0"), "the position stays: {shown:?}");
}

#[test]
fn a_window_not_selected_says_no_done_word() {
    let mut status = done_status(117);
    status.selected = false;
    let laid = header_saying(&status, 117);
    assert!(!laid.says_done);
    assert!(!text(&laid).contains("Mark set"));
}

/// A transcript whose text is centred has its header over the text's columns, from its first to
/// its wrap's mark; at the left, or for another buffer, it spans the window (ADR 0327, "The
/// text's place, as amended").
#[test]
fn a_centred_transcripts_header_is_over_its_text() {
    let mut editor = Editor::default();
    editor.set_session_text_width(Some(60));
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.set_wraps(host, true);
    editor.show(host);
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 200,
    });
    let id = editor.window().id();
    let drawn = |editor: &Editor| {
        let regions = *editor.regions(id).unwrap();
        (regions, super::over_text(editor, id, &regions))
    };
    let (regions, over) = drawn(&editor);
    assert_eq!(over, regions);
    editor.set_session_text_centred(true);
    let (regions, over) = drawn(&editor);
    assert_eq!(regions.text.column, 69);
    assert_eq!((over.header.column, over.header.columns), (69, 61));
    assert_eq!((over.text, over.gutter), (regions.text, regions.gutter));
    let file = editor.add_buffer(Buffer::from_text("a.txt", "a\n"));
    editor.show(file);
    let (regions, over) = drawn(&editor);
    assert_eq!(over, regions);
}
