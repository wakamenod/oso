//! A drag in a gap or on a divider (ADR 0298): the edge after a tiled window, moved by whole
//! cells, in the tree or among the browser area's windows.
//!
//! Must not depend on: pixels or the mouse; the host turns a drag into cells.

use crate::editor::Editor;
use crate::frame::Way;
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
}

#[cfg(test)]
mod tests {
    use crate::editor::windows::tests::{editor, lines};
    use crate::frame::{Cards, Way};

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
}
