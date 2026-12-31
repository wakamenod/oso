//! The panes of the completion popup at point (ADR 0138, Completion in the buffer, step 9): its
//! panel under or over the word's row, and its rows, each the item's label with what matched,
//! then its kind and detail as the annotation column, as a completion's float draws its rows; and
//! on a row under them what `TAB` does while a snippet is filled in, and the key that puts in the
//! selected one's name alone (ADR 0379).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatRegions};
use oso_core::minibuffer::cells_of;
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
const KEY: PaneId = PaneId(POPUP_PANES + 2);

/// The popup's rows' spans, built once a frame, and where it goes.
pub(in crate::app::draw) struct PopupSpans<'a> {
    regions: FloatRegions,
    selected: Option<usize>,
    rows: Vec<Vec<Span<'a>>>,
    /// The keys on its last row, and its cells.
    key: Option<(Vec<Span<'a>>, CellRect)>,
}

impl<'a> PopupSpans<'a> {
    /// The open popup's rows, placed over the selected window as `screen` shows it, the frame's
    /// own rows of that window, if it has room, with `keys` and what they do on a row of their own
    /// where they fit.
    pub(in crate::app::draw) fn of(
        editor: &'a Editor,
        screen: &Screen,
        keys: [Option<(&'a str, &'static str)>; 2],
    ) -> Option<Self> {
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
            key: key_row(keys, &regions),
        })
    }

    /// The rows as the pane takes them, then the key's.
    pub(in crate::app::draw) fn lines(&'a self) -> Vec<&'a [Span<'a>]> {
        (self.rows.iter().map(|row| &row[..]))
            .chain(self.key.iter().map(|(words, _)| &words[..]))
            .collect()
    }

    /// Adds the popup's panes to `list`: its panel, on a surface's fill, and its rows.
    pub(in crate::app::draw) fn panes(
        &self,
        editor: &'a Editor,
        lines: &'a [&'a [Span<'a>]],
        list: &mut Vec<Pane<'a>>,
    ) {
        let (outer, inner) = (self.regions.outer, self.regions.inner);
        let (rows, key) = lines.split_at(self.rows.len().min(lines.len()));
        // At the cursor's row's pixel edge, off the grid where the row is (ADR 0246).
        let shifted = PaneRows::Shifted(self.regions.shift);
        // Across the panel, as a completion's band is, which keeps it inside the edges.
        let selected = self.selected.map(|index| CellRect {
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
            content: PaneContent::Lines(rows),
            dim: 0.0,
            lift: Lift::NONE,
        });
        if let Some((_, cells)) = self.key {
            list.push(Pane {
                id: KEY,
                region: cells,
                layer: Layer::FLOAT_CONTENT,
                origin: None,
                background: None,
                panel: None,
                bands: Bands::NONE,
                rules: Rules::NONE,
                rows: shifted,
                content: PaneContent::Lines(key),
                dim: 0.0,
                lift: Lift::NONE,
            });
        }
    }
}

/// `keys` and what they do on the row under the items of a popup at `regions`, if it has one: those
/// that fit, the first ones first.
fn key_row<'a>(
    keys: [Option<(&'a str, &'static str)>; 2],
    regions: &FloatRegions,
) -> Option<(Vec<Span<'a>>, CellRect)> {
    let row = regions.keys_row()?;
    let cells = CellRect {
        row,
        rows: 1,
        ..regions.inner
    };
    let mut words: Vec<Span<'a>> = Vec::new();
    let mut left = cells.columns;
    for (key, does) in keys.into_iter().flatten() {
        let gap = if words.is_empty() { "" } else { "  " };
        let needs = [gap, key, " ", does].map(cells_of).iter().sum::<usize>();
        if needs > left {
            break;
        }
        left -= needs;
        let of = [
            (gap, Face::Prompt),
            (key, Face::Key),
            (" ", Face::Prompt),
            (does, Face::Prompt),
        ];
        words.extend(of.map(|(text, face)| Span { text, face }));
    }
    (!words.is_empty()).then_some((words, cells))
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{CompletionPopupAnswer, CompletionPopupItem};
    use oso_core::frame::FrameSize;
    use oso_core::selection::SelectionSet;

    use super::*;

    /// The key's row is under the items' and shares none of their cells, which one layer's panes
    /// must not (ADR 0379).
    #[test]
    fn the_key_for_a_name_alone_is_on_a_row_under_the_items() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t.cpp", "a"));
        editor.set_frame_size(FrameSize {
            rows: 20,
            columns: 80,
        });
        editor.current_mut().0.selections = SelectionSet::new(1);
        let item = |text: &str| CompletionPopupItem {
            label: "add".into(),
            text: text.into(),
            stops: Box::new([std::iter::once(text.len()..text.len()).collect()]),
            choices: Box::default(),
            ..Default::default()
        };
        let at = editor.ask_at();
        let answer = CompletionPopupAnswer {
            serial: 1,
            incomplete: false,
            invoked: false,
            at,
            revision: at.revision,
            items: vec![item("add()"), item("add")],
        };
        editor.open_completion_popup(answer).unwrap();
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        // It is 15 columns wide, for the name's key alone.
        let name = Some(("M-RET", "name only"));
        let long = Some(("C-c C-c C-c n", "name only"));
        let next = Some(("TAB", "next"));
        for (key, panes, says) in [
            ([None, name], 3, "M-RET name only"),
            ([None, long], 2, ""),
            ([None, None], 2, ""),
            ([next, None], 3, "TAB next"),
            ([next, name], 3, "TAB next"),
            ([Some(("TAB", "insert")), name], 3, "TAB insert"),
            ([long, name], 2, ""),
        ] {
            let popup = PopupSpans::of(&editor, &screen, key).unwrap();
            let lines = popup.lines();
            let mut list = Vec::new();
            popup.panes(&editor, &lines, &mut list);
            assert_eq!(list.len(), panes, "{key:?}");
            let rows = list[1].region;
            assert_eq!(rows.rows, 2);
            if let Some(key) = list.get(2) {
                assert_eq!(key.region.row, rows.row + rows.rows);
                let PaneContent::Lines([words]) = key.content else {
                    panic!("one row of words");
                };
                let words: String = words.iter().map(|word| word.text).collect();
                assert_eq!(words, says);
            }
        }
    }
}
