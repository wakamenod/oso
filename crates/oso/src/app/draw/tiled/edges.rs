//! Each tiled window's card edge (ADR 0298): a rounded outline just outside its cells, its
//! gutter, text, docks, footer and modeline together, in [`Layer::EDGE`]. A docked window is
//! inside its host's card and has none of its own.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - The card in use has the focused edge: the selected window's, or the one beneath the
//!   prompts and a buffer float, and its host's while a docked window is selected (ADR 0170).
//! - With one window there is nothing to tell it from, so its edge is the inactive one, and so
//!   is every edge while oso's window is not focused.
//! - Until the gaps are pixels of their own (ADR 0298, PR 3), an edge lies on today's cells:
//!   in the frame's margin, in the divider column, which draws no line with cards, and over the
//!   last pixel row of the window above.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, WindowRegions};
use oso_render::{Bands, Face, Layer, Pane, PaneContent, PaneRows, Rules};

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
    for (id, regions) in undocked() {
        let Some(region) = outer(regions) else {
            continue;
        };
        let focused = many && looks.focused && is_in_use(editor, in_use, *id);
        let face = if focused {
            Face::PaneEdgeFocused
        } else {
            Face::PaneEdge
        };
        list.push(Pane {
            id: pane_id(*id, Part::Edge),
            region,
            layer: Layer::EDGE,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Edge(face),
            dim: 0.0,
        });
    }
}

/// The cells a window's card holds: the smallest rectangle around its gutter, text and
/// modeline, and with them the docks and footer between. `None` for a window with no cells.
fn outer(regions: &WindowRegions) -> Option<CellRect> {
    let parts = [regions.gutter, regions.text, regions.modeline];
    let mut parts = parts.into_iter().filter(|r| r.rows > 0 && r.columns > 0);
    let first = parts.next()?;
    let edges = |r: CellRect| (r.row, r.column, r.row + r.rows, r.column + r.columns);
    let (top, left, bottom, right) = parts.fold(edges(first), |(t, l, b, r), part| {
        let (pt, pl, pb, pr) = edges(part);
        (t.min(pt), l.min(pl), b.max(pb), r.max(pr))
    });
    Some(CellRect {
        row: top,
        column: left,
        rows: bottom - top,
        columns: right - left,
    })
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
            [(left, Face::PaneEdge), (right, Face::PaneEdgeFocused)]
        );
        // The window a prompt came from keeps it.
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        let drawn = edges(&editor, looks(true), &both);
        assert_eq!(
            drawn,
            [(left, Face::PaneEdge), (right, Face::PaneEdgeFocused)]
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
    fn a_card_holds_its_window_s_gutter_text_and_modeline() {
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
            regions.modeline.row + regions.modeline.rows
        );
        assert_eq!(
            edge.region.column + edge.region.columns,
            regions.text.column + regions.text.columns
        );
    }
}
