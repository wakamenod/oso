//! The panes of the completion popup at point (ADR 0138, Completion in the buffer, step 9): its
//! panel under or over the word's row, and its rows, each the item's label with what matched,
//! then its kind and detail as the annotation column, as a completion's float draws its rows.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use oso_core::editor::Editor;
use oso_core::frame::FloatRegions;
use oso_core::window::Screen;
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use super::row::{Found, Named, annotation_column, candidate_spans, lead_of};

/// The popup's panes' ids, apart from the windows', the floats' and the menus' (`1 << 21`),
/// as the menus' are: its panel's and its rows'.
const POPUP_PANES: u32 = 1 << 22;
const PANEL: PaneId = PaneId(POPUP_PANES);
const ROWS: PaneId = PaneId(POPUP_PANES + 1);

/// The popup's rows' spans, built once a frame, and where it goes.
pub(in crate::app::draw) struct PopupSpans<'a> {
    regions: FloatRegions,
    selected: Option<usize>,
    rows: Vec<Vec<Span<'a>>>,
}

impl<'a> PopupSpans<'a> {
    /// The open popup's rows, placed over the selected window as `screen` shows it, the frame's
    /// own rows of that window, if it has room.
    pub(in crate::app::draw) fn of(editor: &'a Editor, screen: &Screen) -> Option<Self> {
        let popup = editor.completion_popup()?;
        let regions = editor.completion_popup_regions(screen)?;
        let text = regions.inner;
        let named = popup.rows().map(|(_, row)| (row.text(), row.binding()));
        // Its marks, if any, are text.
        let lead = lead_of(popup.rows().take(text.rows).map(|(_, row)| row), true);
        let column = annotation_column(named, text.columns, lead);
        let mut selected = None;
        let mut highlights: Vec<Range<usize>> = Vec::new();
        let rows = (popup.rows().take(text.rows).enumerate())
            .map(|(index, (chosen, row))| {
                if chosen {
                    selected = Some(index);
                }
                popup.highlights(row, &mut highlights);
                let found = Found {
                    text: &highlights,
                    ..Found::default()
                };
                candidate_spans(
                    row,
                    found,
                    (text.columns, column, lead),
                    (Named::of(chosen, false), false),
                    None,
                )
            })
            .collect();
        Some(Self {
            regions,
            selected,
            rows,
        })
    }

    /// The rows as the pane takes them.
    pub(in crate::app::draw) fn lines(&'a self) -> Vec<&'a [Span<'a>]> {
        self.rows.iter().map(|row| &row[..]).collect()
    }

    /// Adds the popup's panes to `list`: its panel, on a surface's fill, and its rows.
    pub(in crate::app::draw) fn panes(
        &self,
        editor: &'a Editor,
        lines: &'a [&'a [Span<'a>]],
        list: &mut Vec<Pane<'a>>,
    ) {
        let (outer, inner) = (self.regions.outer, self.regions.inner);
        // At the cursor's row's pixel edge, off the grid where the row is (ADR 0246).
        let shifted = PaneRows::Shifted(self.regions.shift);
        // Across the panel, as a completion's band is, which keeps it inside the edges.
        let selected = self.selected.map(|index| oso_core::frame::CellRect {
            row: inner.row + index,
            rows: 1,
            ..outer
        });
        list.push(Pane {
            id: PANEL,
            region: editor.frame().tiled(),
            layer: Layer::FLOAT,
            origin: None,
            background: None,
            panel: Some(Panel {
                cells: outer,
                field: None,
                field_room: outer,
                keys: &[],
                selected,
                marked: None,
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &[],
                inside: oso_render::Inside {
                    selected_bar: true,
                    ..oso_render::Inside::NONE
                },
            }),
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: shifted,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
            lift: Lift::NONE,
        });
        list.push(Pane {
            id: ROWS,
            region: inner,
            layer: Layer::FLOAT_CONTENT,
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: shifted,
            content: PaneContent::Lines(lines),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}
