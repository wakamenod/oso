//! A drag in a gap or on a divider (ADR 0298): the edge after a tiled window, moved by whole
//! cells, in the tree or among the browser area's windows.
//!
//! Must not depend on: pixels or the mouse; the host turns a drag into cells.

use crate::editor::Editor;
use crate::frame::{PixelGrid, PixelRect, Way};
use crate::window::WindowId;

impl Editor {
    /// Moves the edge after the tiled window `id` along `way` by `cells`, later when positive,
    /// as a drag in the gap after it or on its divider does (ADR 0298): between it and the
    /// window after it, in the tree or among the browser area's windows, no other edge moving,
    /// each keeping what a split leaves. The frame is laid out again. Returns how many cells
    /// it moved, negative for earlier; 0 where no edge follows it, as after the last window,
    /// or for the side window or a docked one.
    pub fn move_split(&mut self, id: WindowId, way: Way, cells: isize) -> isize {
        let moved = if self.splits.contains(id) {
            self.set_split_gutter();
            self.splits.move_edge(id, way, cells, &self.frame)
        } else {
            self.move_area_edge(id, way, cells)
        };
        if moved != 0 {
            self.lay_out(self.frame.size());
        }
        moved
    }

    /// The pixels on the host's `grid` from which a drag moves an edge, with the way it moves
    /// it (ADR 0298): under cards, the gap after each tiled window that an edge follows, in the
    /// tree or among the browser area's windows; without them, such a window's divider. The
    /// host shows the resize pointer over them.
    pub fn edge_areas(&self, grid: PixelGrid) -> Vec<(PixelRect, Way)> {
        let mut areas = Vec::new();
        for window in self.windows() {
            let id = window.id();
            for way in [Way::Across, Way::Down] {
                let edge = if self.splits.contains(id) {
                    self.splits.has_edge(id, way)
                } else {
                    self.area_has_edge(id, way)
                };
                if let Some(area) = edge.then(|| self.frame.edge_area(grid, id, way)).flatten() {
                    areas.push((area, way));
                }
            }
        }
        areas
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::windows::tests::{editor, lines};
    use crate::frame::{Cards, PixelGrid, PixelRect, Way};
    use crate::window::WindowId;

    #[test]
    fn a_drag_moves_the_edge_after_a_window_and_lays_the_frame_out() {
        let mut editor = editor(&lines(5), (30, 100));
        let left = editor.window().id();
        let right = editor.split_window(Way::Across, true).unwrap();
        let columns = |editor: &crate::editor::Editor, id| {
            editor.frame().regions(id).unwrap().outer().columns
        };
        let (l, r) = (columns(&editor, left), columns(&editor, right));
        assert_eq!(editor.move_split(left, Way::Across, 6), 6);
        assert_eq!(
            (columns(&editor, left), columns(&editor, right)),
            (l + 6, r - 6)
        );
        assert_eq!(
            editor.move_split(right, Way::Across, 3),
            0,
            "no edge after it"
        );
        assert_eq!(editor.window().id(), right, "the selection stays");
    }

    /// Under cards, a cell more for one window is a cell less for the other: the gap and the
    /// paddings stay as they were (ADR 0298).
    #[test]
    fn under_cards_an_edge_moves_by_whole_cells() {
        let mut editor = editor(&lines(5), (30, 100));
        editor.set_surface(1000, 640);
        editor.set_cards(Some(Cards {
            gap: 12,
            padding: 8,
            sides: 8,
        }));
        let left = editor.window().id();
        let right = editor.split_window(Way::Across, false).unwrap();
        let outer =
            |editor: &crate::editor::Editor, id| editor.frame().regions(id).unwrap().outer();
        let (l, r) = (outer(&editor, left), outer(&editor, right));
        assert_eq!(editor.move_split(left, Way::Across, -4), -4);
        assert_eq!(outer(&editor, left).columns, l.columns - 4);
        assert_eq!(outer(&editor, right).columns, r.columns + 4);
        assert_eq!(outer(&editor, right).column, r.column - 4);
    }

    /// Whether a drag from the middle of `area` moves the edge after `window` along `way`.
    fn drags_from(editor: &crate::editor::Editor, area: PixelRect, edge: (WindowId, Way)) -> bool {
        let grid = PixelGrid::new(1.0, 1.0);
        let (x, y) = (area.x + area.width / 2.0, area.y + area.height / 2.0);
        editor.frame().gap_at(grid, f64::from(x), f64::from(y)) == Some(edge)
    }

    /// Under cards, the pointer's areas are the gaps after windows an edge follows, and a drag
    /// from each moves that edge (ADR 0298).
    #[test]
    fn under_cards_each_gap_an_edge_follows_is_an_area() {
        let mut editor = editor(&lines(5), (30, 100));
        editor.set_surface(1000, 640);
        editor.set_cards(Some(Cards {
            gap: 12,
            padding: 8,
            sides: 8,
        }));
        let left = editor.window().id();
        editor.split_window(Way::Across, false).unwrap();
        let grid = PixelGrid::new(1.0, 1.0);
        let areas = editor.edge_areas(grid);
        assert_eq!(areas.len(), 1, "{areas:?}");
        let (area, way) = areas[0];
        assert_eq!((way, area.width), (Way::Across, 12.0));
        assert!(drags_from(&editor, area, (left, Way::Across)));
        // The left one stacked: a gap under its upper window too, and both its windows end at
        // the edge beside the right one.
        let lower = editor.split_window(Way::Down, false).unwrap();
        let areas = editor.edge_areas(grid);
        let down: Vec<_> = areas.iter().filter(|(_, way)| *way == Way::Down).collect();
        assert_eq!(down.len(), 1, "{areas:?}");
        assert!(drags_from(&editor, down[0].0, (left, Way::Down)));
        let across = areas.iter().filter(|(_, way)| *way == Way::Across).count();
        assert_eq!(across, 2, "{areas:?}");
        assert!(areas.iter().all(|(area, _)| {
            [(left, Way::Across), (lower, Way::Across), (left, Way::Down)]
                .into_iter()
                .any(|edge| drags_from(&editor, *area, edge))
        }));
    }

    /// Without cards, the pointer's areas are the dividers an edge follows.
    #[test]
    fn without_cards_a_divider_is_an_area() {
        let mut editor = editor(&lines(5), (30, 100));
        let left = editor.window().id();
        editor.split_window(Way::Across, false).unwrap();
        let areas = editor.edge_areas(PixelGrid::new(1.0, 1.0));
        let divider = editor.frame().regions(left).unwrap().divider.unwrap();
        assert_eq!(areas.len(), 1, "{areas:?}");
        assert_eq!(areas[0].1, Way::Across);
        assert_eq!(areas[0].0, PixelGrid::new(1.0, 1.0).rect(divider));
        assert!(drags_from(&editor, areas[0].0, (left, Way::Across)));
        assert!(editor.split_window(Way::Down, false).is_ok());
        let areas = editor.edge_areas(PixelGrid::new(1.0, 1.0));
        assert!(
            areas.iter().all(|(_, way)| *way == Way::Across),
            "no stacked edge: {areas:?}"
        );
    }
}
