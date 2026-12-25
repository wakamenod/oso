//! Where a pane's rows are drawn, in pixels, besides the cells they are laid out in (ADR 0246).
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU, as the rest of the pane's types.

use oso_core::frame::PixelRect;
use oso_core::window::Screen;

use super::{Edge, InFloat};

/// Where a pane's rows are in pixels (ADR 0246).
#[derive(Clone, Copy, Debug, Default)]
pub enum PaneRows<'a> {
    /// On the frame's grid: each row in its cells.
    #[default]
    Grid,
    /// All of the pane, its panel, its clip and its content, this many physical pixels below its
    /// cells, above if negative: a float at point whose row is off the grid
    /// ([`FloatRegions::shift`](oso_core::frame::FloatRegions::shift)).
    Shifted(i32),
    /// Its one row centred on its cells' top or bottom edge, half a row up or down, as the words
    /// on a float's edge are (ADR 0315). On the frame's top row, where a float hangs from the
    /// surface's edge, it stays on its cells.
    OnEdge(Edge),
    /// Its rows a fifth of a row below their cells, apart from the text above them, as the row
    /// under a composer's text is (ADR 0308, as amended).
    Lowered,
    /// A part of a float, a few points below its cells (ADR 0299, as amended).
    InFloat(InFloat),
    /// In this box, in physical pixels from the frame's cell `(0, 0)` on the pane's grid, off its
    /// cells: the pane's panel is the box, and its lines are in the scaled font, from the box's
    /// top left and cut to it. A message's toast (ADR 0301, as amended), and a header's name, whose
    /// pill, and whose card's edge, are the box (ADR 0300, as amended).
    Boxed(PixelRect),
    /// Its one row on the baseline of a row of the scaled font whose top is this many physical
    /// pixels above the pane's cells: the rest of a header beside its name (ADR 0300, as amended).
    OnBaseline(u32),
    /// Each row at the top and the height of this screen's row of the same index, as a
    /// window's text is drawn: its gutter's numbers and signs ([`PaneContent::Lines`] and
    /// [`PaneContent::Signs`]). A row past the screen's is a row of text's height below it.
    Screen(&'a Screen),
}

impl<'a> PaneRows<'a> {
    /// The screen that places its rows, if one does.
    pub(crate) fn screen(self) -> Option<&'a Screen> {
        match self {
            Self::Screen(screen) => Some(screen),
            Self::Grid
            | Self::Shifted(_)
            | Self::OnEdge(_)
            | Self::Lowered
            | Self::InFloat(_)
            | Self::Boxed(_)
            | Self::OnBaseline(_) => None,
        }
    }

    /// The box it is in, if it is off its cells in one.
    pub(crate) fn boxed(self) -> Option<PixelRect> {
        match self {
            Self::Boxed(rect) => Some(rect),
            _ => None,
        }
    }

    /// How far below its cells, the first on `row`, it is drawn, in physical pixels, for cells
    /// `cell_height` pixels high and points of `pt` pixels. A row on a baseline is placed by the
    /// two fonts' ascents, which the scene knows.
    pub(crate) fn down(self, row: usize, (cell_height, pt): (f32, f32)) -> f32 {
        match self {
            Self::Shifted(down) => down as f32,
            Self::OnEdge(Edge::Top) if row > 0 => -(cell_height / 2.0).round(),
            Self::OnEdge(Edge::Bottom) => (cell_height / 2.0).round(),
            Self::Lowered => (cell_height / 5.0).round(),
            Self::InFloat(part) => (part.points() * pt).round(),
            Self::OnEdge(_)
            | Self::Grid
            | Self::Boxed(_)
            | Self::OnBaseline(_)
            | Self::Screen(_) => 0.0,
        }
    }
}
