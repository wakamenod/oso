//! The ids of a tiled window's panes, which keep each window's shaped rows from frame to frame.
//!
//! Must not depend on: what a pane shows.

use oso_core::window::WindowId;
use oso_render::PaneId;

/// The first pane id of the windows': the echo area's and the floats' are below it.
const FIRST: u32 = 16;
/// The panes a window may draw: those of [`Part`].
const PER_WINDOW: u32 = 32;

/// Which of a window's panes.
#[derive(Clone, Copy)]
pub(in crate::app::draw) enum Part {
    Text = 0,
    Gutter = 1,
    Modeline = 2,
    Divider = 3,
    Signs = 4,
    /// An empty composer's, or a transcript's row of what its session does (ADR 0327).
    Placeholder = 5,
    /// A composer's float, its panel around its text (ADR 0308).
    Float = 6,
    /// What its send key does, in its float under its text (ADR 0305, ADR 0308).
    Said = 7,
    /// A session's footer, under its docks or in its composer's float, and under the docks the model
    /// at its right edge.
    Footer = 8,
    Model = 9,
    /// The line over a web page's dimmed snapshot (ADR 0206, B3d).
    PageLine = 10,
    /// Its card's edge (ADR 0298).
    Edge = 11,
    /// Its header's pill, and the hairline beside it (ADR 0300).
    Pill = 12,
    Hairline = 13,
    /// Its header's name, in the scaled font (ADR 0300, as amended).
    Name = 14,
    /// The ground of its header's chip of what waits (ADR 0315, as amended).
    Chip = 15,
    /// What goes with a composer's draft, in its float above its footer (ADR 0373).
    Attached = 16,
    /// The names of a table's columns, which stay over its text, and their line's number (ADR 0384).
    Names = 17,
    NamesNumber = 18,
    /// A table's field that is shown whole, and the lines between the columns beside it (ADR 0384).
    Field = 19,
    FieldLeft = 20,
    FieldRight = 21,
}

/// The id of a window's pane, from the window's id, so that a window keeps its shaped rows
/// when another is split or deleted (ADR 0112). Ids come round again only after 134 million
/// windows have been made, as `WindowId`s are never reused; two shown together would have to
/// be that far apart to share one, which no session reaches.
pub(in crate::app::draw) fn pane_id(window: WindowId, part: Part) -> PaneId {
    let slots = (u32::MAX - FIRST) / PER_WINDOW;
    let slot = u32::try_from(window.get() % u64::from(slots)).unwrap_or(0);
    PaneId(FIRST + slot * PER_WINDOW + part as u32)
}
