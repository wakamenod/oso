//! A sample frame of the words on floats' edges in each theme (ADR 0315): a request's question
//! with its source on the top edge and the frame in the request's accent, a buffer's float with
//! its title, and a list with its keys on the bottom edge.
//!
//! Must not depend on: `capture` or the control socket.

use std::path::Path;

use oso_core::buffer::Buffer;
use oso_core::frame::CellRect;

use super::{TEXT, cells, draw, lines, sample_screen, span, text_pane, write};
use crate::pane::{Edge, EdgeChip, Face, FloatFill, Layer, Pane, PaneRows, Panel, Span};
use crate::theme::Theme;

/// A float's panel pane over `region`, which holds its shadow and the words on its edges.
fn panel(id: u32, region: CellRect, panel: Panel<'_>) -> Pane<'_> {
    Pane {
        panel: Some(panel),
        ..lines(id, region, Layer::FLOAT, &[])
    }
}

/// Words on an edge, over `cells`.
fn on_edge<'a>(id: u32, cells: CellRect, edge: Edge, words: &'a [&'a [Span<'a>]]) -> Pane<'a> {
    Pane {
        rows: PaneRows::OnEdge(edge),
        ..lines(id, cells, Layer::FLOAT_CONTENT, words)
    }
}

/// The frame.
#[expect(
    clippy::too_many_lines,
    reason = "the sample's panes, each listed in full"
)]
fn frame(theme: Theme) -> Option<(u32, u32, Vec<u8>)> {
    let buffer = Buffer::from_text("sample.rs", TEXT);
    let screen = sample_screen(&buffer);
    let id = oso_core::editor::Editor::default().window().buffer();
    // A request: an agent's question, at rows 2 to 6.
    let source: [&[Span<'_>]; 1] = [&[span("◆ Agent worker-3", Face::SessionAlertLit)]];
    let label: [&[Span<'_>]; 1] = [&[span("Save over notes.md?", Face::Question)]];
    let keys: [&[Span<'_>]; 1] = [&[
        span(" y ", Face::Key),
        span(" save  ", Face::Prompt),
        span(" n ", Face::Key),
        span(" keep", Face::Prompt),
    ]];
    let request_keys: [&[Span<'_>]; 1] = [&[
        span("?", Face::Key),
        span(" details  ", Face::Prompt),
        span("C-g", Face::Key),
        span(" refuse", Face::Prompt),
    ]];
    let question_chips = [
        (cells(4, 6, 1, 3), Face::Key),
        (cells(4, 16, 1, 3), Face::Key),
    ];
    let request_edges = [
        EdgeChip {
            cells: cells(2, 22, 1, 16),
            edge: Edge::Top,
            pill: Some(Face::SessionAlertLit),
        },
        EdgeChip {
            cells: cells(6, 6, 1, 21),
            edge: Edge::Bottom,
            pill: None,
        },
    ];
    // A view: a buffer's float, at rows 2 to 9, right.
    let title: [&[Span<'_>]; 1] = [&[span("*usage*", Face::Modeline)]];
    let usage: [&[Span<'_>]; 3] = [
        &[span("Shell  1 open, 0 waiting", Face::Text)],
        &[span("Tokens 12k in, 3k out", Face::Text)],
        &[span("Since  10:02", Face::Text)],
    ];
    let view_keys: [&[Span<'_>]; 1] = [&[span("q", Face::Key), span(" close", Face::Prompt)]];
    let view_edges = [
        EdgeChip {
            cells: cells(2, 46, 1, 7),
            edge: Edge::Top,
            pill: Some(Face::Modeline),
        },
        EdgeChip {
            cells: cells(9, 46, 1, 7),
            edge: Edge::Bottom,
            pill: None,
        },
    ];
    // An ask with a list, at rows 12 to 19.
    let answer: [&[Span<'_>]; 1] = [&[
        span("2/12 ", Face::CompletionPrompt),
        span("M-x ", Face::CompletionPrompt),
        span("the", Face::Text),
    ]];
    let candidates: [&[Span<'_>]; 3] = [
        &[span("load-theme", Face::Text)],
        &[span("toggle-theme", Face::Text)],
        &[span("describe-theme", Face::Text)],
    ];
    let list_keys: [&[Span<'_>]; 1] = [&[
        span("RET", Face::Key),
        span(" choose  ", Face::Prompt),
        span("TAB", Face::Key),
        span(" insert  ", Face::Prompt),
        span("C-g", Face::Key),
        span(" leave", Face::Prompt),
    ]];
    let list_edges = [EdgeChip {
        cells: cells(19, 12, 1, 33),
        edge: Edge::Bottom,
        pill: None,
    }];
    let panes = [
        text_pane((&buffer, &screen), id, (0, &[]), &[], None),
        panel(
            3,
            cells(1, 2, 7, 40),
            Panel {
                cells: cells(2, 4, 5, 36),
                field: None,
                field_room: cells(3, 6, 1, 0),
                keys: &question_chips,
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::SessionAlert,
                chips: &request_edges,
                inside: crate::pane::Inside::NONE,
            },
        ),
        on_edge(4, cells(2, 22, 1, 16), Edge::Top, &source),
        lines(5, cells(3, 6, 1, 32), Layer::FLOAT_CONTENT, &label),
        lines(6, cells(4, 6, 1, 32), Layer::FLOAT_CONTENT, &keys),
        on_edge(7, cells(6, 6, 1, 21), Edge::Bottom, &request_keys),
        panel(
            8,
            cells(1, 42, 10, 36),
            Panel {
                cells: cells(2, 44, 8, 32),
                field: None,
                field_room: cells(3, 46, 1, 0),
                keys: &[],
                marked: None,
                selected: None,
                fill: FloatFill::Content,
                edge: Face::FloatEdge,
                chips: &view_edges,
                inside: crate::pane::Inside::NONE,
            },
        ),
        on_edge(9, cells(2, 46, 1, 7), Edge::Top, &title),
        lines(10, cells(4, 46, 3, 28), Layer::FLOAT_CONTENT, &usage),
        on_edge(11, cells(9, 46, 1, 7), Edge::Bottom, &view_keys),
        panel(
            12,
            cells(11, 8, 10, 64),
            Panel {
                cells: cells(12, 10, 8, 60),
                field: None,
                field_room: cells(13, 12, 1, 0),
                keys: &[],
                marked: None,
                selected: Some(cells(16, 11, 1, 58)),
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &list_edges,
                inside: crate::pane::Inside::NONE,
            },
        ),
        lines(13, cells(13, 12, 1, 56), Layer::FLOAT_CONTENT, &answer),
        lines(14, cells(15, 12, 3, 56), Layer::FLOAT_CONTENT, &candidates),
        on_edge(15, cells(19, 12, 1, 33), Edge::Bottom, &list_keys),
    ];
    draw(&panes, theme)
}

/// Writes the frame for `theme` into `dir`, if the OS has a text backend.
pub(super) fn write_sample(dir: &Path, theme: Theme) {
    if let Some(frame) = frame(theme) {
        write(dir, &format!("{}-edges", theme.name()), frame);
    }
}
