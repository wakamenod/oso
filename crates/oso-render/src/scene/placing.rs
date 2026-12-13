//! Where a pane's cells are on the surface (ADR 0298, "Pixel gaps"): on the one grid from the
//! frame's margin, or under cards a tiled pane's on the grid of the window or echo area its first
//! cell is in, as `FrameLayout::origin_at` has it, and a float's on the grid of the window it is
//! about; and whether two panes' cells meet.
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::{Cards, CellRect};

use crate::pane::Layer;

/// Where the frame's cells are on the surface under cards, given beside the panes (ADR 0298).
/// Not read without cards.
#[derive(Clone, Copy, Debug, Default)]
pub struct Origins<'a> {
    /// Each window's cells and the echo area's, and where the frame's cell `(0, 0)` is on their
    /// grid, in physical pixels, as `FrameLayout::origins` gives them.
    pub cells: &'a [(CellRect, [u32; 2])],
    /// The same for every float: that of the window they are about, as `Editor::float_origin`
    /// gives it (ADR 0315).
    pub floats: [u32; 2],
}

/// The host's cards and [`Origins`] for the frame being built, and the origin of the pane being
/// drawn.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placing {
    cards: Option<Cards>,
    origins: Vec<(CellRect, [u32; 2])>,
    floats: [u32; 2],
    /// The origin of the pane being drawn, none on the one grid.
    current: Option<[u32; 2]>,
}

impl Placing {
    /// Takes the host's `cards` and `origins` for the frames to come, reusing its room.
    pub(super) fn set(&mut self, cards: Option<Cards>, origins: Origins<'_>) {
        self.cards = cards;
        self.origins.clear();
        if cards.is_some() {
            self.origins.extend_from_slice(origins.cells);
        }
        self.floats = origins.floats;
    }

    /// Takes the origin a pane in `layer` over `region` is drawn at: under cards, a float's
    /// [`Origins::floats`], and a tiled pane's that of the window or echo area its first cell is
    /// in, or the frame's gap from its top left in none of them; none on the one grid.
    pub(super) fn enter(&mut self, layer: Layer, region: CellRect) {
        self.current = self.cards.map(|cards| {
            if layer >= Layer::FLOAT {
                return self.floats;
            }
            let base = [cards.gap, cards.gap];
            let (row, column) = (region.row, region.column);
            (self.origins.iter())
                .find(|(cells, _)| contains(*cells, row, column))
                .map_or(base, |(_, origin)| *origin)
        });
    }

    /// The origin of the pane being drawn, none on the one grid.
    pub(super) fn origin(&self) -> Option<[u32; 2]> {
        self.current
    }

    /// How far a card's edge is outside its cells, in pixels: its padding, none without cards.
    pub(super) fn padding(&self) -> f32 {
        self.cards.map_or(0.0, |cards| cards.padding as f32)
    }
}

impl super::Scene {
    /// Places the next frames' panes under `cards` at `origins`; on the one grid for none
    /// (ADR 0298).
    pub(crate) fn place(&mut self, cards: Option<Cards>, origins: Origins<'_>) {
        self.draws.placing.set(cards, origins);
    }
}

/// Whether the cell at `row` and `column` is in `cells`.
fn contains(cells: CellRect, row: usize, column: usize) -> bool {
    (cells.row..cells.row + cells.rows).contains(&row)
        && (cells.column..cells.column + cells.columns).contains(&column)
}

/// Whether two regions share a cell. An empty region shares none.
pub(super) fn overlap(a: CellRect, b: CellRect) -> bool {
    let along = |start_a: usize, len_a: usize, start_b: usize, len_b: usize| {
        len_a > 0
            && len_b > 0
            && start_a < start_b.saturating_add(len_b)
            && start_b < start_a.saturating_add(len_a)
    };
    along(a.row, a.rows, b.row, b.rows) && along(a.column, a.columns, b.column, b.columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn cells(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
        CellRect {
            row,
            column,
            rows,
            columns,
        }
    }

    const CARDS: Cards = Cards {
        gap: 12,
        padding: 8,
    };

    /// Two windows side by side and the echo area under them, each on a grid of its own.
    const ORIGINS: [(CellRect, [u32; 2]); 3] = [
        (cells(0, 0, 10, 20), [20, 20]),
        (cells(0, 20, 10, 20), [48, 20]),
        (cells(10, 0, 1, 40), [12, 32]),
    ];

    fn placed(cards: Option<Cards>) -> Placing {
        let mut placing = Placing::default();
        let origins = Origins {
            cells: &ORIGINS,
            floats: [48, 20],
        };
        placing.set(cards, origins);
        placing
    }

    #[test]
    fn a_tiled_pane_is_on_the_grid_of_the_cells_it_starts_in() {
        let mut placing = placed(Some(CARDS));
        let at = |placing: &mut Placing, layer, region| {
            placing.enter(layer, region);
            placing.origin()
        };
        assert_eq!(
            at(&mut placing, Layer::TILED, cells(3, 0, 1, 20)),
            Some([20, 20])
        );
        assert_eq!(
            at(&mut placing, Layer::EDGE, cells(0, 20, 10, 20)),
            Some([48, 20])
        );
        assert_eq!(
            at(&mut placing, Layer::TILED, cells(10, 0, 1, 40)),
            Some([12, 32])
        );
        assert_eq!(
            at(&mut placing, Layer::TILED, cells(11, 0, 1, 1)),
            Some([12, 12]),
            "in no window: the frame's gap"
        );
        assert_eq!(
            at(&mut placing, Layer::FLOAT, cells(2, 2, 4, 30)),
            Some([48, 20]),
            "a float: the window it is about"
        );
        assert_eq!(
            at(&mut placing, Layer::FLOAT_CONTENT, cells(3, 3, 1, 1)),
            Some([48, 20])
        );
        assert_eq!(placing.padding(), 8.0);
    }

    #[test]
    fn without_cards_every_pane_is_on_the_one_grid() {
        let mut placing = placed(None);
        for layer in [Layer::TILED, Layer::EDGE, Layer::FLOAT] {
            placing.enter(layer, cells(0, 20, 1, 1));
            assert_eq!(placing.origin(), None);
        }
        assert_eq!(placing.padding(), 0.0);
    }
}
