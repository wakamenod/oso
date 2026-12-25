//! Each tiled window's card edge (ADR 0298): a rounded outline just outside its cells, its
//! gutter, text, docks, footer and status row together, in [`Layer::EDGE`]. A docked window is
//! inside its host's card and has none of its own. Without cards, a window's divider instead,
//! while a window is to its right (ADR 0112).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - The card in use has the focused edge: the selected window's, or the one beneath the
//!   prompts and a buffer float, and its host's while a docked window is selected (ADR 0170).
//! - It is pushed first, as of a layer's shapes the renderer draws the first pane's last: it is
//!   wider than the others, and none of them cuts it (ADR 0326).
//! - With one window there is nothing to tell it from, so its edge is the inactive one, and so
//!   is every edge while oso's window is not focused.
//! - Once the frame is laid out on the surface's pixels, the renderer draws an edge at its
//!   window's origin, the cards' padding outside its cells, in the gap around them (ADR 0298,
//!   PR 3). Before, as in tests with no surface, it lies on the cells' boundary.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Layer, Lift, Pane, PaneContent, PaneRows, Rules};

use super::Looks;
use super::ids::{Part, pane_id};
use super::in_use::is_in_use;

/// Pushes the edge of every tiled window's card onto `list`, with `[ui] pane_cards` on.
pub(in crate::app::draw) fn push_edges(editor: &Editor, looks: Looks, list: &mut Vec<Pane<'_>>) {
    if !looks.pane_cards {
        return;
    }
    let undocked = || {
        (editor.frame().windows().iter())
            .filter(|(id, _)| (editor.window_by_id(*id)).is_some_and(|w| w.docked().is_none()))
    };
    let many = undocked().nth(1).is_some();
    let in_use = editor.tiled().0;
    let focused = |id| many && looks.focused && is_in_use(editor, in_use, id);
    for (id, regions) in undocked().filter(|(id, _)| focused(*id)) {
        list.extend(card(editor, (*id, regions), Face::PaneEdgeFocused));
    }
    for (id, regions) in undocked().filter(|(id, _)| !focused(*id)) {
        list.extend(card(editor, (*id, regions), Face::PaneEdge));
    }
}

/// The edge of window `id`'s card in `face`, if the window has any cells.
fn card<'a>(
    editor: &Editor,
    (id, regions): (WindowId, &WindowRegions),
    face: Face,
) -> Option<Pane<'a>> {
    let cells = outer(regions)?;
    let rows = (editor.frame().card_under_header(regions)).map_or(PaneRows::Grid, PaneRows::Boxed);
    Some(Pane {
        id: pane_id(id, Part::Edge),
        region: cells,
        layer: Layer::EDGE,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows,
        content: PaneContent::Edge(face),
        dim: 0.0,
        lift: Lift::NONE,
    })
}

/// The cells a window's card holds: its status row, gutter and text, and with them the docks
/// and footer under its text; its divider apart. `None` for a window with no cells.
fn outer(regions: &WindowRegions) -> Option<CellRect> {
    let outer = regions.outer();
    let divider = regions.divider.map_or(0, |divider| divider.columns);
    let card = CellRect {
        columns: outer.columns.saturating_sub(divider),
        ..outer
    };
    (card.rows > 0 && card.columns > 0).then_some(card)
}

/// A window's divider pane, while a window is to its right (ADR 0112).
pub(super) fn divider<'a>(id: WindowId, regions: &WindowRegions, list: &mut Vec<Pane<'a>>) {
    if let Some(region) = regions.divider {
        list.push(Pane {
            id: pane_id(id, Part::Divider),
            region,
            layer: Layer::TILED,
            origin: None,
            background: Some(Face::Text),
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Divider,
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use oso_core::frame::{FrameSize, Way};
    use oso_core::minibuffer::Kind;
    use oso_core::window::WindowId;
    use oso_render::{Face, Layer, Pane, PaneContent};

    use super::super::Looks;
    use super::super::ids::{Part, pane_id};
    use super::push_edges;

    fn editor(columns: usize) -> Editor {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 24, columns });
        editor
    }

    fn looks(focused: bool) -> Looks {
        Looks {
            pane_cards: true,
            focused,
            ..Looks::default()
        }
    }

    /// Each edge's window and face.
    fn edges(editor: &Editor, looks: Looks, windows: &[WindowId]) -> Vec<(WindowId, Face)> {
        let mut list: Vec<Pane<'_>> = Vec::new();
        push_edges(editor, looks, &mut list);
        assert!(list.iter().all(|pane| pane.layer == Layer::EDGE));
        (list.iter())
            .map(|pane| {
                let window = (windows.iter())
                    .find(|&&w| pane_id(w, Part::Edge) == pane.id)
                    .copied()
                    .unwrap();
                let PaneContent::Edge(face) = pane.content else {
                    panic!("not an edge");
                };
                (window, face)
            })
            .collect()
    }

    #[test]
    fn the_card_in_use_has_the_focused_edge_and_the_others_the_inactive_one() {
        let mut editor = editor(160);
        let left = editor.window().id();
        let right = editor.split_window(Way::Across, false).unwrap();
        let both = [left, right];
        let drawn = edges(&editor, looks(true), &both);
        assert_eq!(
            drawn,
            [(left, Face::PaneEdgeFocused), (right, Face::PaneEdge)]
        );
        editor.select_window(right);
        let drawn = edges(&editor, looks(true), &both);
        assert_eq!(
            drawn,
            [(right, Face::PaneEdgeFocused), (left, Face::PaneEdge)],
            "the one in use first, so that it is drawn over the other's"
        );
        // The window a prompt came from keeps it.
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        let drawn = edges(&editor, looks(true), &both);
        assert_eq!(
            drawn,
            [(right, Face::PaneEdgeFocused), (left, Face::PaneEdge)]
        );
    }

    #[test]
    fn every_edge_is_inactive_while_unfocused_or_with_one_window_and_none_without_cards() {
        let mut editor = editor(160);
        let left = editor.window().id();
        assert_eq!(
            edges(&editor, looks(true), &[left]),
            [(left, Face::PaneEdge)]
        );
        let right = editor.split_window(Way::Across, false).unwrap();
        let drawn = edges(&editor, looks(false), &[left, right]);
        assert_eq!(drawn, [(left, Face::PaneEdge), (right, Face::PaneEdge)]);
        assert!(edges(&editor, Looks::default(), &[left, right]).is_empty());
    }

    #[test]
    fn a_card_holds_its_window_s_gutter_text_and_status_row() {
        let editor = editor(80);
        let id = editor.window().id();
        let regions = *editor.frame().regions(id).unwrap();
        let mut list: Vec<Pane<'_>> = Vec::new();
        push_edges(&editor, looks(true), &mut list);
        let [edge] = &list[..] else {
            panic!("one edge");
        };
        let gutter = regions.gutter;
        assert_eq!(edge.region.row, regions.text.row);
        assert_eq!(edge.region.column, gutter.column.min(regions.text.column));
        assert_eq!(
            edge.region.row + edge.region.rows,
            regions.header.row + regions.header.rows
        );
        assert_eq!(
            edge.region.column + edge.region.columns,
            regions.text.column + regions.text.columns
        );
    }
}
