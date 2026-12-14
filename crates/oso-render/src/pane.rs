//! What a frame is made of: the list of panes the caller hands the renderer,
//! and the faces they draw with (ADR 0061).
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU. These are plain data, and everything else in this crate reads them.

use std::ops::Range;

use oso_core::buffer::BufferId;
use oso_core::display_map::{DisplayPoint, DisplaySnapshot, Preedit};
use oso_core::frame::CellRect;
use oso_core::syntax::Highlights;
use oso_core::window::Screen;

use crate::sprite::Sprites;

pub use face::Face;
pub(crate) use look::Look;

mod face;
mod highlights;
mod look;

/// Names a pane across frames, so that it keeps its own shaped rows. Each pane
/// in a list needs its own. A pane missing from a frame's list loses them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneId(pub u32);

/// How far forward a pane is. A higher layer hides what is under it. Panes in
/// one layer must not overlap: they are drawn together, all their rectangles,
/// then all their rounded boxes, then all their text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Layer(pub u8);

impl Layer {
    /// The regions of the frame's layout, which never overlap (ADR 0057).
    pub const TILED: Self = Self(0);
    /// The cards' edges, over the tiled windows they surround and under the floats (ADR 0298).
    pub const EDGE: Self = Self(2);
    /// A float's panel, over the tiled regions (ADR 0072, ADR 0075).
    pub const FLOAT: Self = Self(16);
    /// What a float shows, over its panel.
    pub const FLOAT_CONTENT: Self = Self(17);
}

/// The bands of ADR 0052 a pane's glyphs keep past its region: above its first row and below
/// its last. Only into cells nothing else draws on, such as a float's padding, so that a
/// glyph never draws over another pane or outside its float (ADR 0072).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bands {
    pub above: bool,
    pub below: bool,
}

impl Bands {
    /// None: a glyph stays in its pane, but for the rules of the frame's top row and of the
    /// modeline and the echo row (ADR 0061, ADR 0063).
    pub const NONE: Self = Self {
        above: false,
        below: false,
    };
}

/// Lines drawn inside a pane's region, each from its left edge to its right, a thin line's width
/// along it, in a face's foreground: along the top of its first row and the bottom of its last
/// (ADR 0170). They take no cell. They are over the background and a view's fills up to its current
/// line's band, and under the fills after it, its flash and its cursor. The pane's text, its boxes
/// and what an input method composes are cut to between them, and keep no band past them, so none
/// of it is drawn where a line is. A jump's labels, a server's marks, a grid, a divider and signs
/// are not cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub above: Option<Face>,
    pub below: Option<Face>,
}

impl Rules {
    /// None.
    pub const NONE: Self = Self {
        above: None,
        below: None,
    };
}

/// How a view's cursor is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorStyle {
    /// A filled box, with the glyphs on it in its color: the selected window's.
    #[default]
    Box,
    /// The box's outline, over glyphs as they are: a window that is not selected, such as
    /// the one beneath a prompt (ADR 0072).
    Hollow,
    /// No cursor at all: a list that marks the row at point with a band instead, as
    /// `*Spaces*` in the side window (ADR 0131).
    None,
}

/// A window's view of a buffer.
pub struct TextView<'a> {
    /// The buffer's display model.
    pub display: DisplaySnapshot,
    /// The buffer, so that cached shaping of another one is not reused.
    pub buffer: BufferId,
    /// The buffer's revision: while it holds, cached rows are reused
    /// without looking at the buffer.
    pub revision: u64,
    /// The rows it shows from its top, as `Editor::screen` gives them: each part of a
    /// logical line, wrapped or not, with the mark on those that continue (ADR 0104).
    pub screen: &'a Screen,
    /// The primary cursor. The box goes here, or where `preedit` puts it.
    pub cursor: DisplayPoint,
    /// How the cursor is drawn.
    pub cursor_style: CursorStyle,
    /// The frame's cells of the other cursors' boxes, drawn as outlines in
    /// [`Face::SecondaryCursor`] over the text (ADR 0091), as `Editor::other_cursor_cells`
    /// gives them.
    pub others: &'a [CellRect],
    /// What an input method is composing, spliced into the cursor's row at the
    /// cursor and pushing the rest of it (ADR 0069).
    pub preedit: Option<&'a Preedit>,
    /// The frame's cells filled behind the text and its boxes, each list in its face's
    /// background, back to front: isearch's matches (ADR 0082), then the regions between
    /// marks and cursors (ADR 0071), as `Editor::isearch_cells` and `frame::region_cells`
    /// give them. A ruled pane's lines are just over the current line's band among them, or under
    /// them all with none ([`Rules`]).
    pub fills: &'a [(Face, &'a [CellRect])],
    /// Text drawn over the frame's cells after the text, as a jump's labels (ADR 0116): each
    /// its cells, one row and one cell a character, and its text and face, the face's
    /// background filling the cells. The text's glyphs under them are not drawn. The caller sorts
    /// them by row, then column, which drawing relies on: a row finds its own with a search.
    pub labels: &'a [(CellRect, Span<'a>)],
    /// Whether whitespace is marked (ADR 0097). A change shapes the rows in view again.
    pub whitespace: bool,
    /// The cursor flash, filled over the fills and under the text (ADR 0097).
    pub flash: Option<FlashFill>,
    /// What the buffer's text is, as highlighting last said, or `None` to draw it plain
    /// (ADR 0111). It must cover the buffer at `revision`. On the fills but the current line's
    /// band, and under the flash, text keeps [`Face::Text`]'s colour, which meets its floor
    /// there.
    pub highlights: Option<&'a Highlights>,
    /// Whether its highlights give its text bold, italic and underlines too: a native session's
    /// transcript (ADR 0165). No other view has any, and none looks for them.
    pub styled: bool,
    /// A terminal's copy's looks (ADR 0268, step 2): runs of the frame's cells, one row each,
    /// sorted by row and then column and not overlapping, each drawn as a terminal's cell of
    /// that look is but its `ch`, which is not looked at. The theme's fills draw over their
    /// backgrounds, and the text on those fills keeps the theme's colours. Empty for any other
    /// buffer.
    pub looks: &'a [(CellRect, GridCell)],
    /// What a language server says of the text it shows (ADR 0138).
    pub marks: TextMarks<'a>,
    /// Which of its marks are drawn as images (ADR 0231). A change shapes the rows in view
    /// again.
    pub sprites: Sprites<'a>,
    /// The pictures over its blocks' rows (ADR 0250), as a native session's transcript shows
    /// a picture a message brought (ADR 0231, step 8). A block's row holds no text, so nothing
    /// else draws there.
    pub pictures: &'a [RowPicture<'a>],
    /// Whether the buffer may hold secrets (ADR 0028): its shaped rows then never go to the
    /// store of rows shown before, which outlives the buffer (ADR 0274).
    pub secret: bool,
}

/// A picture over the row of a block below a line (ADR 0250), as tall as the block
/// (ADR 0246): at a cell column, at its own size to scale, cut at the pane's edges and to its
/// row, so that a block the view's top cuts, by a `vscroll`, shows its bottom and one the
/// pane's bottom cuts shows its top.
#[derive(Clone, Copy)]
pub struct RowPicture<'a> {
    /// The row of the view it is over, from the view's top.
    pub row: usize,
    /// The cell column it starts at, from the view's left edge.
    pub column: usize,
    pub image: &'a PaneImage,
    /// The size it shows at in pixels, after it is turned.
    pub width: u32,
    pub height: u32,
    /// Quarter turns clockwise, then mirrored, as [`Shown`] turns and flips a picture.
    pub turns: u8,
    pub flipped: bool,
}

/// What is drawn on a view's text for a language server's diagnostics (ADR 0138), each in the
/// frame's cells, as `Editor::diagnostic_cells` gives them. Hints are in none of them.
#[derive(Clone, Copy, Default)]
pub struct TextMarks<'a> {
    /// Cells with a wavy line under them, each list in its face's foreground: over the fills and
    /// under the glyphs, but in the cursor's cells. The lists should not meet, the most severe
    /// first, as it keeps its room if a frame runs out of it.
    pub underlines: &'a [(Face, &'a [CellRect])],
    /// Cells whose text is faded toward the background, its syntax colours kept: code the server
    /// says is unnecessary. On a fill other than the current line's band, and under the flash,
    /// the cursor box and a label, text is drawn as it is, which meets its floor there.
    pub faded: &'a [CellRect],
    /// Cells with a line through them, in the text's colour: code the server says is
    /// deprecated.
    pub struck: &'a [CellRect],
}

impl TextMarks<'_> {
    /// Nothing: a buffer no server follows.
    pub const NONE: Self = Self {
        underlines: &[],
        faded: &[],
        struck: &[],
    };
}

/// The cursor flash in a frame: its cells, as `Editor::flash_cells` gives them, filled in
/// [`Face::Flash`]'s background at `strength`, from 1 down to 0 (ADR 0097).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlashFill {
    pub cells: CellRect,
    pub strength: f32,
}

/// Text in one face's foreground, in cells after the span before it. Its
/// clusters come from the display model, so control and invisible characters
/// in it are escapes, and line breaks and tabs too (`text_clusters`). It is shaped
/// on its own, so no mark, ligature or join forms with the span before or after.
pub struct Span<'a> {
    pub text: &'a str,
    pub face: Face,
}

/// What a pane shows.
#[expect(
    clippy::large_enum_variant,
    reason = "a frame builds one a pane and moves it once; boxing the text view would allocate \
              each frame"
)]
pub enum PaneContent<'a> {
    /// Rows of a buffer.
    Text(TextView<'a>),
    /// Rows that are no buffer's, from the pane's top row, each a list of spans
    /// from its first column. Each shown row is read and compared with what
    /// was shaped every frame, so they carry no revision. Large and long-lived
    /// text belongs in a buffer.
    Lines(&'a [&'a [Span<'a>]]),
    /// Rows as [`PaneContent::Lines`] shows them, some of whose marks are drawn as images
    /// (ADR 0231): a session switch's rows, a modeline's sessions' counts.
    MarkedLines(MarkedLines<'a>),
    /// One row that stands for typed text without showing it, such as one `*` per
    /// character of a passphrase (ADR 0072), with a cursor box.
    Masked(Masked<'a>),
    /// The line between side by side windows: one pixel wide down the middle of the pane's
    /// column, in [`Face::Divider`] (ADR 0112).
    Divider,
    /// A card's edge around the pane's cells (ADR 0298): a rounded outline one device pixel
    /// wide, just outside them, in the face's foreground, with no fill. Its pane goes in
    /// [`Layer::EDGE`], over the windows it surrounds.
    Edge(Face),
    /// A header's pill (ADR 0300): a rounded box the pane's row high, filled with the face's
    /// background, reaching a few points past the pane's cells across, with no outline. Its
    /// pane goes in [`Layer::TILED`], under the header's text in a layer over it.
    Pill(Face),
    /// A terminal's cell grid (ADR 0120).
    Grid(GridView<'a>),
    /// A column of signs, one a row from the pane's top: a bar in the face's foreground, a third
    /// of a cell wide at its left and the row's full height, or nothing (ADR 0138). A row past
    /// the list has none.
    Signs(&'a [Option<Face>]),
    /// A thin line along the pane's middle, on whole pixels, in `ink`'s foreground, from its left edge
    /// to its right, with `above`'s background over it and `below`'s under it: one of a composer's,
    /// half a row from its text (ADR 0170). It has no text. A pane of one row of lines below it may keep
    /// its band on its last pixels (ADR 0063).
    Rule { ink: Face, above: Face, below: Face },
    /// A picture from the pane's top left, placed as its [`ImageView::placement`] says and cut
    /// at the pane's edges; what it leaves of the pane shows the background (ADR 0206, B3c;
    /// ADR 0231).
    Image(ImageView<'a>),
    /// A column of small pictures, one a row from the pane's top, such as the open web pages'
    /// icons (ADR 0206): each as large as fits a row's height and the pane's width, to scale,
    /// centred there. A row with none, or past the list, shows nothing.
    Icons(&'a [Option<PaneImage>]),
}

/// What [`PaneContent::MarkedLines`] shows: rows of spans, and the marks among them drawn as
/// images (ADR 0231).
pub struct MarkedLines<'a> {
    /// The rows, as [`PaneContent::Lines`] takes them.
    pub lines: &'a [&'a [Span<'a>]],
    /// The spans that begin with a mark their producer placed, each its row and its index in
    /// the row, in order: the first character of each is drawn as an image if
    /// [`Sprite::of`](crate::Sprite::of) has one for it. The same character anywhere else, as
    /// in a name, stays text, so a mark that is drawn is one the producer placed.
    pub marks: &'a [(usize, usize)],
}

/// What [`PaneContent::Image`] shows.
pub struct ImageView<'a> {
    pub image: &'a PaneImage,
    /// Drawn half way to the text's background, as what shows only where it no longer is.
    pub dim: bool,
    pub placement: Placement,
    /// Parts of the picture drawn again over it, their ink and paper in a face's foreground and
    /// background: a PDF search's matches (ADR 0231, step 6b). Drawn with
    /// [`Placement::Shown`] only.
    pub marks: &'a [ImageMark],
    /// How a PDF's page is coloured again, as pdf-tools' midnight or themed mode colours it
    /// (ADR 0231, step 5e-2); `None` for its own colours.
    pub recolour: Option<oso_core::editor::Recolour>,
}

/// A part of a picture drawn over it in a face's colours, as isearch colours a match: its dark
/// parts in the face's foreground and its light parts in its background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageMark {
    /// Its left, top, right and bottom, as fractions of the picture's width and height, as its
    /// pixels are, before the view turns or flips it.
    pub area: [f32; 4],
    /// Whose colours it takes, such as [`Face::SearchCurrent`] or [`Face::SearchMatch`].
    pub face: Face,
}

/// How a [`PaneContent::Image`]'s picture is sized in its pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// As wide as the pane, its height to scale and cut at the bottom: a web page's snapshot
    /// (ADR 0206).
    Width,
    /// Turned, flipped, scaled to a size and scrolled, from the pane's top left and cut at its
    /// edges: image-mode's view (ADR 0231).
    Shown(Shown),
}

/// How [`Placement::Shown`] shows a picture. It is turned first, then flipped, as Emacs's
/// `image-rotate` and `image-flip-horizontally` do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The size it shows at in pixels, after it is turned.
    pub width: u32,
    pub height: u32,
    /// How far it is scrolled, in pixels: the point of it at the pane's top left.
    pub scroll: (u32, u32),
    /// Quarter turns clockwise, 0 to 3; more go round.
    pub turns: u8,
    /// Mirrored left to right.
    pub flipped: bool,
    /// How far from the pane's top left it starts, in pixels: a PDF's page narrower than its
    /// window is centred across it (ADR 0231, step 5b); a picture's is none.
    pub inset: (u32, u32),
}

/// A picture a pane shows: `width` x `height` pixels, RGBA, 8 bits each, sRGB, premultiplied,
/// row by row from the top. The renderer keeps it on the GPU by its `id` and `version` while
/// panes show it, and uploads it again when its `version` changes. No `Debug`: it holds a site's
/// pixels.
#[derive(Clone)]
pub struct PaneImage {
    pub id: u64,
    pub version: u64,
    /// Its texture may stay on the GPU after no pane shows it, within the renderer's budget for
    /// those, so that showing it again uploads nothing (ADR 0231, step 4d). Off, it goes after
    /// the first frame that does not show it, as a site's pixels must (ADR 0206).
    pub keep: bool,
    pub width: u32,
    pub height: u32,
    pub pixels: std::sync::Arc<[u8]>,
}

/// What [`PaneContent::Grid`] shows: a terminal's visible rows, from the pane's top row, each
/// cell at its own column (ADR 0120). Rows past the pane and cells past its width are not
/// drawn, and what the rows leave of the pane shows the text's background.
pub struct GridView<'a> {
    /// Which grid it is, so that shaped rows of another are not reused.
    pub id: u64,
    pub rows: &'a [GridRow<'a>],
    /// The cursor, or `None` while the program hides it.
    pub cursor: Option<GridCursor>,
    /// What an input method is composing, drawn over the cells from `preedit_at` on, which it
    /// covers and does not push (ADR 0069).
    pub preedit: Option<&'a Preedit>,
    /// The row and column the preedit starts at: the program's cursor cell, also while the
    /// program hides the cursor, as a TUI's input box does (ADR 0120).
    pub preedit_at: (u16, u16),
}

/// One row of a [`GridView`]. No `Debug`: it holds what a program printed (ADR 0028).
pub struct GridRow<'a> {
    /// Changes whenever the row's cells do. While it holds, the row is not read again.
    pub generation: u64,
    /// From the row's first column, one a column.
    pub cells: &'a [GridCell],
    /// The text of each cell of more than one code point, one after another.
    pub text: &'a str,
    /// Each such cell's column and its bytes in `text`, sorted by column.
    pub graphemes: &'a [(u16, Range<u32>)],
}

/// One cell of a [`GridRow`]. A cell of [`GridStyle::GRAPHEME`] takes its text from the row's
/// `graphemes`, and any other `ch`. `' '` and `'\0'` draw no glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub ch: char,
    pub fg: GridColor,
    pub bg: GridColor,
    pub underline_color: GridColor,
    pub style: GridStyle,
}

/// A cell's colour, resolved when it is drawn, so a switch of theme needs no new rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridColor {
    /// [`Face::Text`]'s foreground for a cell's text, its background for the cell's
    /// background, and the cell's text's colour for its underline.
    Default,
    /// The face's foreground, for the text or the background alike: the terminal faces are
    /// single colours.
    Face(Face),
    /// sRGB, drawn as given.
    Rgb([u8; 3]),
}

/// How a cell is drawn, as flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GridStyle(u16);

impl GridStyle {
    /// Kept, and drawn regular (ADR 0120).
    pub const BOLD: Self = Self(1);
    /// Kept, and drawn regular.
    pub const ITALIC: Self = Self(1 << 1);
    /// The text's colour halfway to the background's.
    pub const DIM: Self = Self(1 << 2);
    /// The text's and the background's colours swapped.
    pub const INVERSE: Self = Self(1 << 3);
    /// No glyph, only the background.
    pub const HIDDEN: Self = Self(1 << 4);
    /// A line through the cell.
    pub const STRIKE: Self = Self(1 << 5);
    /// A line under the cell, in its underline colour.
    pub const UNDERLINE: Self = Self(1 << 6);
    /// Two lines under the cell.
    pub const DOUBLE_UNDERLINE: Self = Self(1 << 7);
    /// A glyph two columns wide, over this cell and the spacer after it.
    pub const WIDE: Self = Self(1 << 8);
    /// The second column of a wide cell: only its background is drawn.
    pub const WIDE_SPACER: Self = Self(1 << 9);
    /// The cell's text is more than one code point, in the row's `graphemes`.
    pub const GRAPHEME: Self = Self(1 << 10);
    /// Selected with the mouse: drawn in [`Face::Region`]'s colours, whatever the cell's
    /// own (ADR 0120, step 4b-2).
    pub const SELECTED: Self = Self(1 << 11);

    /// Whether every flag of `other` is set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The flags of both.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The flags of this one but `other`'s.
    pub(crate) const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

/// A terminal's cursor, in its grid's cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridCursor {
    pub row: u16,
    pub column: u16,
    pub shape: GridCursorShape,
    /// Drawn as the outline of its cell, whatever its shape, as a window that is not
    /// selected draws its cursor.
    pub hollow: bool,
}

/// How a program asks its cursor to look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridCursorShape {
    /// The cursor face's box, with the glyph on it in the box's own colour.
    Block,
    /// A thin bar at the cell's left.
    Bar,
    /// A line at the cell's bottom.
    Underline,
}

/// What [`PaneContent::Masked`] shows.
pub struct Masked<'a> {
    /// What is drawn from the pane's first column, in its place.
    pub text: &'a str,
    /// The column of the cursor box, from the pane's first.
    pub cursor: usize,
}

/// A float's panel (ADR 0075, ADR 0299): drawn in pixels around cells, its corners rounded, a
/// one-pixel edge in [`Face::FloatEdge`] and a soft shadow, cut to its pane's region. On the
/// frame's top row it also covers the margin above, where its corners stay square.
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
}

/// A region of the frame and what it shows. Nothing of it is drawn outside the
/// region, and nothing of what is under it shows through its background. The
/// exceptions are the frame's top row, whose glyphs keep the band above their row
/// in the top margin (ADR 0052), and a tiled pane of one row of [`PaneContent::Lines`], whose
/// glyphs keep it on the row above, over what that row shows (ADR 0063). A pane in
/// front on the top row does not cover the margin (ADR 0061), but for a float's
/// [`Panel`], which covers it up to the surface's edge (ADR 0075).
///
/// A frame's list needs no order between layers. Inside a layer, later panes come
/// first if a frame runs out of room for glyphs or rectangles, so what must always
/// show, such as a modeline, goes after a window's text.
pub struct Pane<'a> {
    pub id: PaneId,
    /// The frame's cells it is drawn in. It may be empty.
    pub region: CellRect,
    pub layer: Layer,
    /// Filled in behind the content, in this face's background. `None` leaves
    /// what is under the pane, so a pane above others needs one to hide them.
    pub background: Option<Face>,
    /// A float's panel, drawn over the background and under the content (ADR 0075).
    pub panel: Option<Panel<'a>>,
    /// The bands its glyphs keep past its region, but past a line of its `rules`.
    pub bands: Bands,
    /// The lines along its edges.
    pub rules: Rules,
    /// Where its rows are in pixels (ADR 0246). A [`PaneContent::Text`]'s are always where its
    /// view's screen places them.
    pub rows: PaneRows<'a>,
    pub content: PaneContent<'a>,
    /// How far its glyphs and pictures go toward their paper, from 0 for none: a tiled window's
    /// that is not in use (ADR 0298). Each face goes no further than keeps it at its contrast
    /// tier on its background, and an unfocused frame's dim (ADR 0260) adds to it.
    pub dim: f32,
}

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
            Self::Grid | Self::Shifted(_) => None,
        }
    }

    /// How far below its cells it is drawn, in physical pixels.
    pub(crate) fn down(self) -> f32 {
        match self {
            Self::Shifted(down) => down as f32,
            Self::Grid | Self::Screen(_) => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_order_from_the_back() {
        assert!(Layer::TILED < Layer(1));
        assert!(Layer::TILED < Layer::FLOAT && Layer::FLOAT < Layer::FLOAT_CONTENT);
    }
}
