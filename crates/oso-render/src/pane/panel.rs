//! A float's panel, what fills it, and the words on its edges (ADR 0075, ADR 0299, ADR 0315).
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU.

use oso_core::frame::CellRect;

use super::Face;

/// A float's panel (ADR 0075, ADR 0299): drawn in pixels around cells, its corners rounded, a
/// one-pixel edge and a soft shadow, cut to its pane's region. On the frame's top row it also
/// covers the margin above, where its corners stay square.
pub struct Panel<'a> {
    /// The cells it covers, in the fill of its role.
    pub cells: CellRect,
    /// Cells drawn as an input field, a little larger than they are, in [`Face::Field`]: its
    /// fill in the background and its outline in the foreground.
    pub field: Option<CellRect>,
    /// The cells the field may reach into past its own, such as the padding around them. Its
    /// box, outline included, is cut to them.
    pub field_room: CellRect,
    /// Cells drawn as key chips, each in its face's background: ` y ` and ` n ` in
    /// [`Face::Key`], inside their cells, and a menu's keys in [`Face::MenuKey`],
    /// [`Face::MenuKeyStay`] or [`Face::MenuKeySwitch`], reaching a little past theirs, as their
    /// cells hold only the key (ADR 0117).
    pub keys: &'a [(CellRect, Face)],
    /// A row drawn as the selected candidate's rounded band in [`Face::CompletionSelected`],
    /// inside the fill; beside a preview it ends at the dividing column (ADR 0088, ADR 0299).
    pub selected: Option<CellRect>,
    /// A row of cells marked as a menu's default head, the one `RET` runs: a box a little wider
    /// than they are, in [`Face::CompletionSelected`], never stretched across the panel
    /// (ADR 0117).
    pub marked: Option<CellRect>,
    /// What it is filled with, by the float's role.
    pub fill: FloatFill,
    /// Its edge's colour, in the face's foreground: [`Face::FloatEdge`], or a request's accent,
    /// [`Face::SessionAlert`] (ADR 0315).
    pub edge: Face,
    /// What sits on its edges behind words drawn there (ADR 0315).
    pub chips: &'a [EdgeChip],
}

/// What a float's panel is filled with, by its role (ADR 0299).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatFill {
    /// A prompt's or a question's: lit apart from the text (ADR 0241).
    Prompt,
    /// A list's, a menu's, a popup's or a hover's: a step above the text's background.
    Surface,
    /// A buffer's or a terminal's float: the text's background, as its rows are a buffer's.
    Content,
    /// A session's composer: the text's background too, its box drawn a third of a row inside
    /// its cells at the top and the bottom, so that it is even around its text (ADR 0308, as
    /// amended).
    Composer,
}

/// The top or the bottom edge of a float's panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

/// What goes behind words on a float's edge (ADR 0315), a view's title, a request's source or
/// the keys: a box the row high, centred on the edge as the words are
/// ([`PaneRows::OnEdge`](super::PaneRows::OnEdge)), reaching a few points past them across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeChip {
    /// The words' cells: one row, the panel's first for the top edge, its last for the bottom.
    pub cells: CellRect,
    pub edge: Edge,
    /// A pill in this face's background, or with none the panel's own fill, so that the edge
    /// stops for the words.
    pub pill: Option<Face>,
}
