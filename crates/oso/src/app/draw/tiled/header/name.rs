//! A header's name in the scaled font (ADR 0300, as amended): the cells of the row it takes, and
//! where it, its pill and the rest of the row go in the room the header has over its row.
//!
//! Must not depend on: a status; it knows cells, pixels and spans.
//!
//! - The row holds blanks where the name goes, so what fits and cuts the row counts its own cells.
//! - Without cards there is no such room, and the name is one of the row's spans.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, PixelRect, WindowRegions};
use oso_core::minibuffer::cells_of;
use oso_render::{PaneRows, Span};

use super::{
    AT_ICON, AT_ICON_GAP, AT_MODE, AT_MODE_GAP, AT_NAME, BLANKS, HEADER_SPANS, again, blank,
    regular,
};

/// How far the name's row is above the header's, and the pill past it above and below, in
/// hundredths of the font's own line; and the pill's reach at its sides, in points.
const UP: u32 = 65;
const REACH: u32 = 29;
const BESIDE: u32 = 2;

/// A name in the scaled font: its icon and the blanks after it, its text before its cut, the cut and
/// the text after, its first column from the row's left edge, and how many of the scaled font's cells
/// it takes.
pub(in crate::app::draw::tiled) struct Name<'a> {
    pub(super) spans: [Span<'a>; 5],
    pub(super) column: usize,
    pub(super) cells: usize,
}

/// Where a [`Name`]'s text is among its spans, after its icon and the blanks.
pub(super) const TEXT: usize = 2;

impl Name<'_> {
    /// The spans of its line that begin with an image: its icon.
    pub(super) fn marks(&self) -> &'static [(usize, usize)] {
        if self.spans[0].text.is_empty() {
            &[]
        } else {
            &[(0, 0)]
        }
    }
}

/// What the name of a header with room over its row is measured by, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app::draw::tiled) struct Larger {
    cell: [u32; 2],
    scaled: [u32; 2],
    /// How far the name's row is above the header's.
    up: u32,
    reach: u32,
    beside: u32,
}

impl Larger {
    /// That of the window laid out in `regions`, if its header has such room.
    pub(in crate::app::draw::tiled) fn of(
        editor: &Editor,
        regions: &WindowRegions,
    ) -> Option<Self> {
        let frame = editor.frame();
        let (cell, scaled) = frame.cell_sizes()?;
        // A line is 16 of the points oso draws in.
        let line = frame.points(16);
        let part = |hundredths: u32| (line * hundredths + 50) / 100;
        (frame.header_room(regions) > 0).then(|| Self {
            cell,
            scaled,
            up: part(UP) + scaled[1].saturating_sub(cell[1]),
            reach: part(REACH),
            beside: frame.points(BESIDE),
        })
    }

    /// The row's cells that `cells` of the scaled font take.
    fn row_cells(self, cells: usize) -> usize {
        (cells * self.scaled[0] as usize).div_ceil(self.cell[0].max(1) as usize)
    }

    /// The scaled font's cells that `cells` of the row hold.
    fn held(self, cells: usize) -> usize {
        cells * self.cell[0] as usize / self.scaled[0].max(1) as usize
    }

    /// `cells` of the header in `region`, from its `column`, as a box from the frame's cell
    /// `(0, 0)`: `width` pixels wide and `high` high, its top `up` pixels above the row's.
    fn boxed(
        self,
        (region, column): (CellRect, usize),
        (width, high): (u32, u32),
        up: u32,
    ) -> PixelRect {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a surface's pixels are far below f32's whole numbers"
        )]
        let px = |cells: usize, cell: u32| cells as f32 * cell as f32;
        PixelRect {
            x: px(region.column + column, self.cell[0]),
            y: px(region.row, self.cell[1]) - up as f32,
            width: width as f32,
            height: high as f32,
        }
    }

    /// Where the name goes in the header in `region`.
    pub(super) fn name(self, region: CellRect, name: &Name<'_>) -> PaneRows<'static> {
        let width = self.scaled[0] * u32::try_from(name.cells).unwrap_or(0);
        let size = (width, self.scaled[1]);
        PaneRows::Boxed(self.boxed((region, name.column), size, self.up))
    }

    /// The pixels `name` leaves of the row's cells it takes, where it ends a pill of `pill`'s first
    /// column and cells; none where the pill says more after it.
    fn spare(self, name: &Name<'_>, pill: (usize, usize)) -> u32 {
        let taken = self.row_cells(name.cells);
        if name.column + taken != pill.0 + pill.1 {
            return 0;
        }
        let px = |cells: usize, cell: u32| cell * u32::try_from(cells).unwrap_or(0);
        px(taken, self.cell[0]).saturating_sub(px(name.cells, self.scaled[0]))
    }

    /// Where the pill of the header in `region` goes, over `pill`'s first column and cells and on
    /// the header's row. It ends as far past a `name` it ends with as it starts before its text.
    pub(super) fn pill(
        self,
        region: CellRect,
        pill: (usize, usize),
        name: &Name<'_>,
    ) -> PaneRows<'static> {
        let cells = self.cell[0] * u32::try_from(pill.1).unwrap_or(0);
        let width = cells.saturating_sub(self.spare(name, pill)) + 2 * self.beside;
        let size = (width, self.scaled[1] + 2 * self.reach);
        let rect = self.boxed((region, pill.0), size, self.up + self.reach);
        PaneRows::Boxed(PixelRect {
            x: rect.x - self.beside as f32,
            ..rect
        })
    }

    /// Where the ground of the chip goes, over `chip`'s first column and cells: as high as the pill,
    /// and over its own cells alone, as it has blanks at its ends.
    pub(super) fn chip(self, region: CellRect, chip: (usize, usize)) -> PaneRows<'static> {
        let width = self.cell[0] * u32::try_from(chip.1).unwrap_or(0);
        let size = (width, self.scaled[1] + 2 * self.reach);
        PaneRows::Boxed(self.boxed((region, chip.0), size, self.up + self.reach))
    }

    /// Where the rest of the row goes: on the name's baseline.
    pub(super) fn row(self) -> PaneRows<'static> {
        PaneRows::OnBaseline(self.up)
    }
}

/// The row's cells that `cells` of a name take, in the scaled font if it is `larger`.
pub(super) fn cells_in(larger: Option<Larger>, cells: usize) -> usize {
    larger.map_or(cells, |larger| larger.row_cells(cells))
}

/// The cells of a name that `cells` of the row hold, in the scaled font if it is `larger`.
pub(super) fn held_in(larger: Option<Larger>, cells: usize) -> usize {
    larger.map_or(cells, |larger| larger.held(cells))
}

/// Takes the name out of its places in `spans`, with its icon, and its cut and its end where it is
/// `cut`, and leaves `taken` blanks: it goes over them in the scaled font, from the row's `column`.
pub(super) fn lift_name<'a>(
    spans: &mut [Span<'a>; HEADER_SPANS],
    column: usize,
    taken: usize,
    cut: bool,
) -> Name<'a> {
    let (face, text) = (spans[AT_NAME].face, spans[AT_NAME].text);
    let blanks = Span {
        text: &BLANKS[..taken.min(BLANKS.len())],
        face: regular(face),
    };
    let mut name = blank(face);
    name[TEXT] = Span { text, face };
    spans[AT_NAME] = blanks;
    let mut take = |to: usize, at: usize| {
        name[to] = again(&spans[at]);
        spans[at].text = "";
    };
    take(0, AT_ICON);
    take(1, AT_ICON_GAP);
    if cut {
        take(TEXT + 1, AT_MODE_GAP);
        take(TEXT + 2, AT_MODE);
    }
    let cells = name.iter().map(|span| cells_of(span.text)).sum();
    Name {
        spans: name,
        column,
        cells,
    }
}

#[cfg(test)]
pub(super) mod tests;
