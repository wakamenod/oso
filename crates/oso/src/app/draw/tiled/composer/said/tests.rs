//! Tests of what a floating composer says (ADR 0305, ADR 0308, as amended): its session's footer and
//! what its send key does in the row under its text, the mark on its first row, and its edge.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize};
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Face, PaneContent, PaneRows};

use super::super::OVER_TEXT;
use crate::app::draw::tiled::{Part, pane_id, statuses_into};
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::footer::{Footer, Said};
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// An editor `columns` wide on a session's transcript with a composer holding `text`: the
/// editor, the transcript, the composer's buffer and its window.
pub(in super::super) fn composing(
    columns: usize,
    text: &str,
) -> (Editor, BufferId, BufferId, WindowId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 30, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let composer = editor.add_internal_buffer("*compose: s*", Mode::Composer);
    editor.set_internal_text(composer, text);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    editor.set_footer(host, Some(String::new()));
    let window = editor.dock_window(host, DockSlot::Composer).unwrap();
    (editor, host, composer, window)
}

pub(in super::super) fn footer(mode: &str) -> Footer {
    let said = Said {
        runs: true,
        mode: Some(mode),
        ..Said::default()
    };
    Footer::of(said, "Opus 5.5")
}

/// A pane's text, by span, and each span's face.
pub(in super::super) type Spans = Vec<(String, Face)>;

/// What a frame draws of composer `window`: the cells and spans of its row's left and right, those
/// that say nothing left out; its panel's edge; its gutter's first row that says something; and
/// its placeholder's text.
pub(in super::super) struct Drawn {
    pub(in super::super) left: Option<(CellRect, Spans)>,
    pub(in super::super) right: Option<(CellRect, Spans)>,
    pub(in super::super) edge: Face,
    pub(in super::super) mark: Spans,
    placeholder: String,
}

fn spans(content: &PaneContent<'_>) -> Vec<Spans> {
    let PaneContent::Lines(lines) = content else {
        return Vec::new();
    };
    (lines.iter())
        .map(|line| {
            (line.iter())
                .map(|span| (span.text.to_owned(), span.face))
                .collect()
        })
        .collect()
}

pub(in super::super) fn drawn(
    editor: &Editor,
    natives: &NativeSessions,
    window: WindowId,
) -> Drawn {
    drawn_in(editor, natives, window, true)
}

pub(in super::super) fn drawn_in(
    editor: &Editor,
    natives: &NativeSessions,
    window: WindowId,
    focused: bool,
) -> Drawn {
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let shown = (editor, &terminals, &bands, Some(natives));
    let mut cells = Cells::default();
    cells.looks.focused = focused;
    with_frame(shown, None, &statuses, &mut cells, |panes| {
        let pane = |part| panes.iter().find(|pane| pane.id == pane_id(window, part));
        let side = |part| {
            pane(part).map(|pane| {
                assert!(matches!(pane.rows, PaneRows::Lowered));
                assert_eq!((pane.layer, pane.background), (OVER_TEXT, None));
                let mut spans = spans(&pane.content).concat();
                spans.retain(|(text, _)| !text.is_empty());
                (pane.region, spans)
            })
        };
        let panel = pane(Part::Float)
            .and_then(|pane| pane.panel.as_ref())
            .unwrap();
        assert!(panel.chips.is_empty(), "no words on its edge");
        let mark = (spans(&pane(Part::Gutter).unwrap().content).into_iter())
            .find(|row| row.iter().any(|(text, _)| !text.trim().is_empty()))
            .unwrap_or_default();
        let placeholder = (pane(Part::Placeholder).map(|pane| spans(&pane.content).concat()))
            .map(|spans| spans.into_iter().map(|(text, _)| text).collect())
            .unwrap_or_default();
        Drawn {
            left: side(Part::Footer),
            right: side(Part::Said),
            edge: panel.edge,
            mark,
            placeholder,
        }
    })
}

pub(in super::super) fn text(spans: &Spans) -> String {
    spans.iter().map(|(text, _)| text.as_str()).collect()
}

/// The row is inside the float, under its text: the footer in line with the text, the mode in its
/// face and the model after it; and at the right what the send key does, its keys in the key face,
/// a column in from the text's end.
#[test]
fn a_floating_composer_says_its_footer_and_its_send_key_under_its_text() {
    let (editor, host, composer, window) = composing(100, "one\ntwo");
    let natives = NativeSessions::sending(
        (host, composer),
        Outcome::Sends,
        Some(footer("acceptEdits")),
    );
    let float = editor.frame().floated(window).unwrap();
    let written = editor.regions(window).unwrap().text;
    let drawn = drawn(&editor, &natives, window);
    let faint = |text: &str| (text.to_owned(), Face::SessionFaint);
    let (left, spans) = drawn.left.expect("the footer");
    let mode = ("▶▶ accept edits on".to_owned(), Face::SessionCode);
    let key = faint(" (S-TAB to cycle)");
    assert_eq!(
        spans,
        [faint("  "), mode, key, faint(" · "), faint("Opus 5.5")]
    );
    let (right, spans) = drawn.right.expect("the send key");
    assert_eq!(spans, [("C-c C-c".to_owned(), Face::Key), faint(" sends")]);
    let row = written.row + written.rows;
    assert_eq!(
        (left.row, left.rows, right.row, right.rows),
        (row, 1, row, 1)
    );
    assert!(row < float.row + float.rows - 1, "above the bottom edge");
    assert_eq!(left.column + 2, written.column, "in line with the text");
    assert_eq!(left.column + left.columns, right.column, "side by side");
    assert_eq!(
        right.column + right.columns + 1,
        written.column + written.columns
    );
}

/// At no width are the two sides over each other, or out of the float; and what each says is whole.
#[test]
fn the_rows_two_sides_never_meet_at_any_width() {
    let keys = "C-c C-c queues for the turn's end · C-u C-c C-c stops and sends";
    for columns in 12..140 {
        let (editor, host, composer, window) = composing(columns, "hi");
        let footer = footer("auto");
        let natives =
            NativeSessions::sending((host, composer), Outcome::QueuesForTurn(0), Some(footer));
        let float = editor.frame().floated(window).unwrap();
        let drawn = drawn(&editor, &natives, window);
        let (left, says) = drawn.left.unwrap();
        assert!(text(&says).contains("▶▶ auto mode on"), "{columns}");
        assert!(left.column > float.column, "{columns}");
        let end = float.column + float.columns;
        let Some((right, says)) = drawn.right else {
            assert!(left.column + left.columns < end, "{columns}");
            continue;
        };
        assert!(left.column + left.columns <= right.column, "{columns}");
        assert!(right.column + right.columns < end, "{columns}");
        assert!(keys.starts_with(&text(&says)), "{columns}: {says:?}");
    }
}

/// Without room for the row the float shows with none, and says nothing over its text.
#[test]
fn a_short_hosts_float_has_no_row() {
    let (mut editor, host, composer, window) = composing(80, "hi");
    let natives =
        NativeSessions::sending((host, composer), Outcome::Sends, Some(footer("default")));
    let mut seen = Vec::new();
    for rows in (6..14).rev() {
        editor.set_frame_size(FrameSize { rows, columns: 80 });
        if editor.frame().floated(window).is_some() {
            seen.push(drawn(&editor, &natives, window).left.is_some());
        }
    }
    seen.dedup();
    assert_eq!(seen, [true, false]);
}

/// The mark on the composer's first row is the outcome's, in the face of its kind.
#[test]
fn the_mark_says_what_the_send_key_does() {
    for (outcome, mark, face) in [
        (Outcome::QueuesUntilRuns, "⏸", Face::Prompt),
        (Outcome::PutsBack, "✎", Face::DiagnosticInfo),
        (Outcome::Sends, "›", Face::Float),
    ] {
        let (editor, host, composer, window) = composing(80, "hi");
        let natives = NativeSessions::sending((host, composer), outcome, None);
        let drawn = drawn(&editor, &natives, window);
        assert_eq!(drawn.mark[0].0, mark, "{outcome:?}");
        assert_eq!(drawn.mark[0].1, face, "{outcome:?}");
        assert_eq!(text(&drawn.mark), format!("{mark} "));
    }
}

/// The edge is lit while the keys go to the composer, whatever the mode: not while they go to the
/// transcript or to a prompt, nor while oso has not the focus.
#[test]
fn the_edge_says_whether_the_keys_go_to_the_composer() {
    for mode in ["default", "acceptEdits", "bypassPermissions"] {
        let (mut editor, host, composer, window) = composing(80, "hi");
        let natives = NativeSessions::sending((host, composer), Outcome::Sends, Some(footer(mode)));
        let edge = |editor: &Editor, focus| drawn_in(editor, &natives, window, focus).edge;
        assert_eq!(edge(&editor, true), Face::PaneEdge, "the transcript's");
        editor.select_window(window);
        assert_eq!(edge(&editor, true), Face::PaneEdgeFocused);
        assert_eq!(edge(&editor, false), Face::PaneEdge, "another app's");
        editor.ask("Exit?", "keyboard-quit").unwrap();
        assert_eq!(edge(&editor, true), Face::PaneEdge, "the prompt's");
    }
}

/// An empty composer says only what it is for: its keys are in the row under it.
#[test]
fn the_placeholder_names_no_key() {
    let (editor, host, composer, window) = composing(100, "");
    let natives = NativeSessions::sending((host, composer), Outcome::QueuesUntilRuns, None);
    let drawn = drawn(&editor, &natives, window);
    assert_eq!(drawn.placeholder, "Write to Claude");
}

/// A name with nothing behind it stops every send: the keys that send are faint then, and bright again
/// once it is gone. The key that leaves an edit as it was still works, and stays bright.
#[test]
fn the_keys_that_send_are_faint_while_a_name_stops_every_send() {
    let keys = |outcome, stopped: bool| -> Vec<Face> {
        let (mut editor, host, composer, window) = composing(120, "why @region");
        editor.set_attached(host, true);
        let mut natives = NativeSessions::sending((host, composer), outcome, Some(footer("")));
        if stopped {
            natives = natives.stopped("No region is active");
        }
        let (_, spans) = drawn(&editor, &natives, window).right.expect("the keys");
        (spans.iter().filter(|(text, _)| text.contains("C-")))
            .map(|&(_, face)| face)
            .collect()
    };
    let (key, faint) = (Face::Key, Face::SessionFaint);
    assert_eq!(keys(Outcome::Sends, false), [key]);
    assert_eq!(keys(Outcome::Sends, true), [faint]);
    assert_eq!(keys(Outcome::QueuesForTurn(0), true), [faint, faint]);
    assert_eq!(keys(Outcome::PutsBack, false), [key, key]);
    assert_eq!(keys(Outcome::PutsBack, true), [faint, key]);
}
