//! The window on a side of another under cards (ADR 0298), whose rows and columns are on a grid
//! each: which windows touch is the tree's to say, and which of them is beside the cursor, the
//! screen's pixels.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::super::Editor;
use crate::frame::{Side, WindowRegions};
use crate::window::WindowId;

impl Editor {
    /// The window next to window `id` on `side`, as a list under a window looks for it, by the
    /// physical pixel `at`, where its cursor is: among a session's docks as they are stacked
    /// (ADR 0170), else the card nearest to `at` of those that touch it there, or its host for a
    /// docked one. None only where no window touches it on that side.
    pub(super) fn card_toward(&self, id: WindowId, side: Side, at: [i64; 2]) -> Option<WindowId> {
        let host = self.dock_host(id).unwrap_or(id);
        // The cell is for the tree's windows, which this leaves out.
        let near = self.frame.neighbour(id, side, 0);
        let docks = near.filter(|&near| near == host || self.dock_host(near) == Some(host));
        docks.or_else(|| self.card_past(host, side, at))
    }

    /// The card nearest to the physical pixel `at` of those that touch `host`, a window of the tree or
    /// the area, on `side`.
    pub(super) fn card_past(&self, host: WindowId, side: Side, at: [i64; 2]) -> Option<WindowId> {
        self.frame
            .nearest_card(host, &self.touching(host, side), side, at)
    }

    /// The windows with cells that touch window `id` on `side`: of the tree or of the browser
    /// area by its own splits, and past their edges those of the side window, the tree and the
    /// area, which are side by side from the left (ADR 0121, ADR 0234).
    fn touching(&self, id: WindowId, side: Side) -> Vec<WindowId> {
        let shown = |id| (self.frame.regions(id)).is_some_and(WindowRegions::has_cells);
        let (tree, area) = (&self.splits, self.area.columns().map(|area| area.splits));
        let area_edge = || area.map_or_else(Vec::new, |area| area.at_edge(Side::Left, &shown));
        let side_window = || Vec::from_iter(self.side_window().filter(|&id| shown(id)));
        let or = |first: Vec<WindowId>, next: &dyn Fn() -> Vec<WindowId>| {
            if first.is_empty() { next() } else { first }
        };
        if let Some(area) = area.filter(|area| area.contains(id)) {
            let inside = area.toward(id, side, &shown);
            return match side {
                Side::Left => or(inside, &|| {
                    or(tree.at_edge(Side::Right, &shown), &side_window)
                }),
                _ => inside,
            };
        }
        if self.side_window() == Some(id) {
            return match side {
                Side::Right => or(tree.at_edge(Side::Left, &shown), &area_edge),
                _ => Vec::new(),
            };
        }
        let inside = tree.toward(id, side, &shown);
        match side {
            Side::Left => or(inside, &side_window),
            Side::Right => or(inside, &area_edge),
            Side::Up | Side::Down => inside,
        }
    }

    /// The physical pixel in the middle of the selected window's cursor, or of its text area's
    /// first cell while the cursor is out of view, held inside the text area.
    pub(super) fn cursor_pixel(&self, regions: &WindowRegions) -> [i64; 2] {
        let (window, buffer) = self.tiled();
        let (display, heights) = (buffer.drawn(), self.row_heights());
        let column = window.cursor_point(&display).column;
        let place = window.cursor_px((&display, heights), None);
        let [width, height] = [heights.cell_width(false), heights.base()].map(i64::from);
        let [mut x, mut y] = [width / 2, height / 2];
        if let Some(place) = place {
            let cell = i64::from(heights.cell_width(place.scaled));
            let columns = place.lead + column.saturating_sub(place.origin);
            x = pixels(columns, cell) + cell / 2;
            y = place.top + i64::from(place.height) / 2;
        }
        let text = regions.text;
        let held = |at: i64, count: usize, cell: i64| at.clamp(0, (pixels(count, cell) - 1).max(0));
        let [left, top] = self.text_pixel(regions);
        [
            left + held(x, text.columns, width),
            top + held(y, text.rows, height),
        ]
    }

    /// The physical pixel at the top left of the text area of `regions`.
    pub(super) fn text_pixel(&self, regions: &WindowRegions) -> [i64; 2] {
        let ([left, top], text) = (regions.origin(), regions.text);
        let heights = self.row_heights();
        [
            i64::from(left) + pixels(text.column, i64::from(heights.cell_width(false))),
            i64::from(top) + pixels(text.row, i64::from(heights.base())),
        ]
    }
}

/// `count` cells of `cell` pixels.
fn pixels(count: usize, cell: i64) -> i64 {
    i64::try_from(count)
        .unwrap_or(i64::MAX)
        .saturating_mul(cell)
}
