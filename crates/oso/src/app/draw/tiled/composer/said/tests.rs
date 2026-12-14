//! Tests of what a floating composer says (ADR 0305, ADR 0308): what its send key does on its
//! bottom edge, the mark on its first row, its edge's colour and its placeholder's first part.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize};
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Edge, EdgeChip, Face, PaneContent, PaneRows};

use crate::app::draw::tiled::{Part, pane_id, statuses_into};
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::footer::{Footer, Said};
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// An editor `columns` wide on a session's transcript with a composer holding `text`: the
/// editor, the transcript, the composer's buffer and its window.
fn composing(columns: usize, text: &str) -> (Editor, BufferId, BufferId, WindowId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 30, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let composer = editor.add_internal_buffer("*compose: s*", Mode::Composer);
    editor.set_internal_text(composer, text);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let window = editor.dock_window(host, DockSlot::Composer).unwrap();
    (editor, host, composer, window)
}

fn footer(mode: &str) -> Footer {
    let said = Said {
        runs: true,
        mode: Some(mode),
        ..Said::default()
    };
    Footer::of(said, "Opus 5.5")
}

/// A pane's text, by span, and each span's face.
type Spans = Vec<(String, Face)>;

/// What a frame draws of composer `window`: its words' region, rows and spans, if it has any;
/// its panel's chips and edge; its gutter's first row that says something; and its
/// placeholder's text.
struct Drawn {
    said: Option<(CellRect, PaneRows<'static>, Spans)>,
    chips: Vec<EdgeChip>,
    edge: Face,
    mark: Spans,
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

fn drawn(editor: &Editor, natives: &NativeSessions, window: WindowId) -> Drawn {
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let shown = (editor, &terminals, &bands, Some(natives));
    with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
        let pane = |part| panes.iter().find(|pane| pane.id == pane_id(window, part));
        let said = pane(Part::Said).map(|pane| {
            let rows = match pane.rows {
                PaneRows::OnEdge(edge) => PaneRows::OnEdge(edge),
                _ => PaneRows::Grid,
            };
            (pane.region, rows, spans(&pane.content).concat())
        });
        let panel = pane(Part::Float)
            .and_then(|pane| pane.panel.as_ref())
            .unwrap();
        let mark = (spans(&pane(Part::Gutter).unwrap().content).into_iter())
            .find(|row| row.iter().any(|(text, _)| !text.trim().is_empty()))
            .unwrap_or_default();
        let placeholder = (pane(Part::Placeholder).map(|pane| spans(&pane.content).concat()))
            .map(|spans| spans.into_iter().map(|(text, _)| text).collect())
            .unwrap_or_default();
        Drawn {
            said,
            chips: panel.chips.to_vec(),
            edge: panel.edge,
            mark,
            placeholder,
        }
    })
}

fn text(spans: &Spans) -> String {
    spans.iter().map(|(text, _)| text.as_str()).collect()
}

/// The words sit on the float's bottom edge, two cells in from its right corner, on a chip of
/// its own fill, the keys in the key face and the words dim.
#[test]
fn a_floating_composer_says_what_its_send_key_does_on_its_bottom_edge_at_the_right() {
    let (editor, host, composer, window) = composing(80, "hi");
    let natives = NativeSessions::sending((host, composer), Outcome::Sends, None);
    let float = editor.frame().floated(window).unwrap();
    let drawn = drawn(&editor, &natives, window);
    let (region, rows, spans) = drawn.said.expect("its words");
    assert_eq!(text(&spans), "C-c C-c sends");
    assert_eq!(
        spans,
        [
            ("C-c C-c".to_owned(), Face::Key),
            (" sends".to_owned(), Face::Prompt)
        ]
    );
    let bottom = CellRect {
        row: float.row + float.rows - 1,
        column: float.column + float.columns - 2 - 13,
        rows: 1,
        columns: 13,
    };
    assert_eq!(region, bottom);
    assert!(matches!(rows, PaneRows::OnEdge(Edge::Bottom)));
    assert_eq!(
        drawn.chips,
        [EdgeChip {
            cells: bottom,
            edge: Edge::Bottom,
            pill: None
        }]
    );
}

/// Narrower, the parts after the first drop; with no room for the first, nothing is said and the
/// edge runs whole.
#[test]
fn the_parts_after_the_first_drop_where_the_float_is_narrow() {
    for (columns, says) in [
        (
            80,
            "C-c C-c queues for the turn's end · C-u C-c C-c interrupts",
        ),
        (50, "C-c C-c queues for the turn's end"),
        (30, ""),
    ] {
        let (editor, host, composer, window) = composing(columns, "hi");
        let natives = NativeSessions::sending((host, composer), Outcome::QueuesForTurn(0), None);
        let drawn = drawn(&editor, &natives, window);
        let said = drawn.said.map(|(_, _, spans)| text(&spans));
        assert_eq!(said.unwrap_or_default(), says, "{columns}");
        assert_eq!(
            drawn.chips.len(),
            usize::from(!says.is_empty()),
            "{columns}"
        );
    }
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

/// The edge is in the mode's colour, as the footer says it, but the quiet mode's, which keeps
/// the float's own; with no footer, it keeps it too.
#[test]
fn the_edge_takes_the_modes_colour_but_a_quiet_ones() {
    for (mode, face) in [
        (Some("default"), Face::FloatEdge),
        (Some("acceptEdits"), Face::SessionCode),
        (Some("plan"), Face::DiagnosticInfo),
        (Some("auto"), Face::Warning),
        (Some("bypassPermissions"), Face::DiagnosticError),
        (None, Face::FloatEdge),
    ] {
        let (editor, host, composer, window) = composing(80, "hi");
        let natives = NativeSessions::sending((host, composer), Outcome::Sends, mode.map(footer));
        assert_eq!(drawn(&editor, &natives, window).edge, face, "{mode:?}");
    }
}

/// An empty composer's placeholder begins with what the send key does now.
#[test]
fn the_placeholder_begins_with_what_the_send_key_does() {
    let (editor, host, composer, window) = composing(100, "");
    let natives = NativeSessions::sending((host, composer), Outcome::QueuesUntilRuns, None);
    assert_eq!(
        drawn(&editor, &natives, window).placeholder,
        "Write to Claude · C-c C-c queues until it runs again · C-c C-o transcript"
    );
}
