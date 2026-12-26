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
    /// Cells drawn as key chips, each in its face's background: a question's in [`Face::MenuKey`],
    /// reaching a little past their cells, which hold only the key, and in another face inside
    /// them.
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
    /// The room inside it, in points, that its cells do not say.
    pub inside: Inside,
}

/// The room a float's panel keeps around what it shows, in points, where whole cells would be too
/// much or too little (ADR 0299, as amended). The panel is drawn inside the cells reserved for it,
/// or a few points past them, so that its text stays on whole cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inside {
    /// The columns of padding at each side of its text, which the panel makes up to the room text
    /// has there; 0 leaves its sides on its cells.
    pub sides: usize,
    /// The first row it shows, which the panel starts a little above.
    pub first: Option<usize>,
    /// The row a thin line is drawn under, across the panel: a list's input row.
    pub line: Option<usize>,
    /// The row of its keys, its last, and where that is drawn.
    pub keys: Option<(usize, InFloat)>,
    /// The bar down its left edge, inside it, in this face's foreground: a float of what waits for
    /// the person has one, in attention's (ADR 0353).
    pub bar: Option<Face>,
    /// Whether its selected row has a bar at its left, in [`Face::SessionPointBar`] as the row at
    /// point in *Spaces* has: a list's has one, a date's day has none (ADR 0076).
    pub selected_bar: bool,
}

impl Inside {
    /// The panel on its cells.
    pub const NONE: Self = Self {
        sides: 0,
        first: None,
        line: None,
        keys: None,
        bar: None,
        selected_bar: false,
    };
}

/// A part of a float drawn a few points below its cells, for the room above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InFloat {
    /// The rows of a list, below the line under its input row.
    List,
    /// The keys' row under a list or an answer.
    Keys,
    /// The keys' row right under a buffer's rows, or a key list's.
    ViewKeys,
    /// A question's answers, on its last row and on their cells.
    Answers,
}

impl InFloat {
    /// The points it is below its cells.
    pub(crate) fn points(self) -> f32 {
        match self {
            Self::List => ABOVE + LINE_ROOM + BELOW_LINE,
            Self::Keys => ABOVE + LINE_ROOM + BELOW_LINE + ABOVE_KEYS,
            Self::ViewKeys => ABOVE_VIEW_KEYS,
            Self::Answers => 0.0,
        }
    }

    /// The points the panel goes on below it, where it is the last row.
    pub(crate) fn below(self) -> f32 {
        match self {
            // As much as above the label.
            Self::Answers => ABOVE,
            Self::List | Self::Keys | Self::ViewKeys => BELOW_KEYS,
        }
    }
}

/// The room above and below an input row, in points; a line's below that; and the rest of what a
/// float with keys and a list keeps, a row of 16 points in all.
pub(crate) const ABOVE: f32 = 6.0;
const LINE_ROOM: f32 = 1.0;
const BELOW_LINE: f32 = 3.0;
const ABOVE_KEYS: f32 = 2.0;
const ABOVE_VIEW_KEYS: f32 = 3.0;
/// The room under the keys' row, in points.
const BELOW_KEYS: f32 = 4.0;
/// The room beside a float's text, in points.
pub(crate) const BESIDE: f32 = 10.0;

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
