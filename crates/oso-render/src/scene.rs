//! What a frame draws: a list of panes turned into rectangles and glyph quads,
//! layer by layer (ADR 0061). No GPU is touched here, so all of it is tested
//! with a fake text system and atlas.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - Each layer is one range of rectangles, one of wavy lines, one of rounded boxes and one of
//!   quads, drawn back to front in that order, so a frame costs one draw per layer per
//!   pipeline, however many panes and glyphs it has. A layer with no wavy line or rounded box
//!   draws none.
//! - Panes are built front to back, the reverse of how they are drawn. The caps
//!   on quads and rectangles and the budget of new glyphs then run out behind
//!   what is in front, so no amount of text in a pane can take the place of what
//!   is drawn over it or after it. A full atlas can leave the rebuild short of
//!   budget, which the next frame makes up, the front first again.
//! - A full atlas clears, which leaves the quads built so far pointing at glyphs
//!   that are gone, so every pane is built again.
//! - A jump's labels are drawn over everything in their cells (ADR 0116): what they draw is
//!   held back while their layer is built, and goes in a layer of its own just in front of it,
//!   so no glyph of another row, or of a pane beside them, paints over a label. They take their
//!   room under the caps as they are built, like the rest.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelRect};
use oso_platform::text::{CellMetrics, TextSystem};

use crate::atlas::AtlasGlyph;
use crate::cells::Decode;
use crate::image::ImageDraw;
use crate::pane::{CursorStyle, Face, Pane, PaneContent, Span};
use crate::rows::{Rows, ShapedRow, Store};
use crate::shape::{MAX_ROUNDED, Rect, Rounded, Wave};
use crate::sprite::GlyphRef;
use crate::text::{GlyphInstance, Layout, TextSystems};
use crate::theme::Theme;

mod bands;
mod bars;
mod boxes;
mod changes;
mod cut;
mod device;
mod fills;
mod grid_pane;
mod highlight;
mod image_pane;
mod inactive;
mod labels;
mod lift;
mod lines;
mod looks;
mod marks;
mod panel;
mod place;
mod placing;
mod recolour;
mod rules;
mod shaping;
mod text_pane;
mod tiles;

use boxes::{draw_shapes, fill_cursor, line_width, outline, pane_cursor};

use highlight::{CellRows, RowFaces};
use image_pane::draw_image;
use labels::{Covered, Keys, Over};
use lines::{draw_line_pane, draw_lines};
use marks::Fade;
use place::{down, in_box, layout_of};
pub use placing::Origins;
use placing::{Placing, overlap};

use rules::{between, draw_rules};
pub(crate) use shaping::RowWork;
use shaping::Shaping;
use text_pane::{draw_text_pane, preedit_lines};

/// Where a frame's glyphs come from, as an atlas gives them.
pub(crate) trait GlyphSource {
    /// A glyph's or a mark's place, rasterizing it if needed, or `None` if it has no
    /// bitmap or must wait for a later frame.
    fn get(&mut self, system: &mut dyn TextSystem, key: GlyphRef) -> Option<AtlasGlyph>;
    /// Whether a glyph did not fit since the last call.
    fn take_full(&mut self) -> bool;
    /// Drops every glyph.
    fn clear(&mut self);
}

/// The most a frame draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) rects: usize,
    pub(crate) quads: usize,
}

/// One layer's part of the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LayerDraw {
    pub(crate) rects: Range<u32>,
    pub(crate) rounded: Range<u32>,
    pub(crate) waves: Range<u32>,
    /// Pictures, over the rectangles and under the text (ADR 0206, B3c).
    pub(crate) images: Range<u32>,
    pub(crate) quads: Range<u32>,
}

/// What a frame has built so far.
struct Draws {
    limits: Limits,
    rects: Vec<Rect>,
    rounded: Vec<Rounded>,
    /// How many of `rounded` are parts of a change's bar (ADR 0355).
    change_parts: usize,
    /// Wavy lines under text, such as a diagnostic's (ADR 0138).
    waves: Vec<Wave>,
    /// Pictures panes show (ADR 0206, B3c).
    images: Vec<ImageDraw>,
    quads: Vec<GlyphInstance>,
    /// Rectangles held back for what is filled last, such as a cursor box.
    held: usize,
    /// What colours the faces take (ADR 0089). Switching it reshapes and rasterizes nothing.
    theme: Theme,
    /// Where a text pane's text keeps its plain colour, for the pane being drawn.
    plain: CellRows,
    /// Where its text is faded, as unnecessary code is (ADR 0138).
    faded: CellRows,
    /// The frame's cells of the cursor box of the text pane being drawn, while it is filled:
    /// glyphs there are in the box's colours, and never faded.
    cursor_box: Option<CellRect>,
    /// The glyphs of a jump's label keys (ADR 0116).
    keys: Keys,
    /// What the labels of the layer being built draw, held back to go over all of it.
    over: Over,
    /// sRGB bytes in linear light, for a terminal's cells of true colour (ADR 0120).
    decode: Decode,
    /// The alpha of the default background, the clear's: below 1 only while unfocused.
    default_alpha: f32,
    /// How far the pane being drawn is dimmed, a window's not in use (ADR 0298).
    dim: inactive::Dim,
    /// Where the panes' cells are, under cards on each window's own grid (ADR 0298).
    placing: Placing,
}

/// What a row's glyphs are drawn in besides their faces: its highlights, the labels over it,
/// where it is faded, and a terminal's copy's looks on it.
type RowLooks<'a> = (
    Option<RowFaces<'a>>,
    Covered<'a>,
    Option<Fade<'a>>,
    Option<looks::Tint<'a>>,
);

impl Draws {
    /// Whether one more rectangle fits, besides those held back.
    fn room_for_rect(&self) -> bool {
        self.rects.len() + self.over.rects.len() + self.held < self.limits.rects
    }

    /// Whether one more quad fits.
    fn room_for_quad(&self) -> bool {
        self.quads.len() + self.over.quads.len() < self.limits.quads
    }

    /// Adds what `row` shows, its plain text in what `faces` says, but the glyphs a label in
    /// `covered` covers even in part (ADR 0116). Returns false once there is no room for more.
    fn row<G: GlyphSource>(
        &mut self,
        (layout, row): (&Layout, usize),
        shaped: &ShapedRow,
        (mut faces, mut covered, mut fade, mut tint): RowLooks<'_>,
        system: &mut dyn TextSystem,
        glyphs: &mut G,
    ) -> bool {
        for (i, &(column, cells)) in shaped.boxes.iter().enumerate() {
            // A box followed by another ends a pixel short, so two never read as one
            // (ADR 0051, ADR 0089).
            let joined = shaped
                .boxes
                .get(i + 1)
                .is_some_and(|&(next, _)| next == column + cells);
            let rect = layout
                .display_cells(row, column, cells)
                .map(|rect| PixelRect {
                    width: rect.width - if joined { 1.0 } else { 0.0 },
                    ..rect
                });
            self.fill(rect.filter(|rect| rect.width > 0.0), Face::Boxed);
        }
        // Only glyphs in the pane's columns are looked up, so nothing out of
        // view is rasterized: a glyph paints only its own cells.
        let columns = layout.columns();
        let from = shaped
            .glyphs
            .partition_point(|g| g.column + (g.cells as usize) <= columns.start);
        for glyph in &shaped.glyphs[from..] {
            if glyph.column >= columns.end {
                break;
            }
            if !self.room_for_quad() {
                return false;
            }
            let [frame_row, column] = layout.frame_cell(row, glyph.column);
            let cells = column..column + i64::from(glyph.cells);
            // Hidden whole, and never looked up, under a label.
            if covered.any(&cells) {
                continue;
            }
            let mut glyph = *glyph;
            let text = glyph.face == Face::Text;
            if let Some(faces) = faces.as_mut().filter(|_| text) {
                glyph.face = faces.face(glyph.column, cells.clone());
            }
            // A mark in its own face, as in rows that are no buffer's, may spill too.
            if text || glyph.key.sprite().is_some() {
                self.spill(
                    &mut glyph,
                    (frame_row, &cells),
                    (&columns, shaped),
                    (&mut faces, &mut covered),
                );
            }
            let Some(entry) = glyphs.get(system, glyph.key) else {
                continue;
            };
            if let Some(mut quad) = layout.quad(row, &glyph, &entry, &self.theme) {
                // Only text, and not under the cursor box, which keeps its colours. As faint as
                // it may be, it is not dimmed further in a window not in use (ADR 0298).
                let faded = text && fade.as_mut().is_some_and(|fade| fade.covers(&cells));
                if faded {
                    let face = glyph.face;
                    quad = quad.inked(self.theme.faded(face), self.theme.background(face));
                }
                // A terminal's copy's look (ADR 0268), where the theme draws nothing over it.
                match tint
                    .as_mut()
                    .filter(|_| text)
                    .and_then(|t| t.ink(&cells, self))
                {
                    Some(Some(ink)) => quad = quad.inked(ink.fg, ink.paper(&self.theme)),
                    Some(None) => continue,
                    None => {}
                }
                if faded {
                    self.quads.push(quad);
                } else {
                    self.push_quad(quad, glyph.face);
                }
            }
        }
        true
    }
}

/// A frame's rectangles and quads, built from its panes, and each pane's shaped
/// rows. Everything is reused across frames.
pub(crate) struct Scene {
    /// Each pane's shaped rows, and the peeks'.
    shaping: Shaping,
    /// The panes of this frame from the back, as indices into its list.
    order: Vec<usize>,
    draws: Draws,
    /// This frame's layers, from the back.
    layers: Vec<LayerDraw>,
}

impl Scene {
    pub(crate) fn new(limits: Limits, theme: Theme) -> Self {
        Self {
            shaping: Shaping::default(),
            order: Vec::new(),
            draws: Draws {
                limits,
                rects: Vec::new(),
                rounded: Vec::new(),
                change_parts: 0,
                waves: Vec::new(),
                images: Vec::new(),
                quads: Vec::new(),
                held: 0,
                theme,
                plain: CellRows::default(),
                faded: CellRows::default(),
                cursor_box: None,
                keys: Keys::default(),
                over: Over::default(),
                decode: Decode::default(),
                default_alpha: 1.0,
                dim: inactive::Dim::default(),
                placing: Placing::default(),
            },
            layers: Vec::new(),
        }
    }

    /// Draws the next frame in `theme`'s colours. Nothing is shaped or rasterized again.
    pub(crate) fn set_theme(&mut self, theme: Theme) {
        self.draws.theme = theme;
    }

    /// Draws the next frame's default background at `alpha`, as the clear is (ADR 0257).
    pub(crate) fn set_default_alpha(&mut self, alpha: f32) {
        self.draws.default_alpha = alpha;
    }

    /// The default background's alpha the frame was built at, which the clear must take.
    pub(crate) fn default_alpha(&self) -> f32 {
        self.draws.default_alpha
    }

    pub(crate) fn theme(&self) -> &Theme {
        &self.draws.theme
    }

    /// Forgets every pane's shaping, for when the font changes.
    pub(crate) fn invalidate(&mut self) {
        self.shaping.invalidate();
        self.draws.keys.clear();
    }

    /// Swaps the window's shaped rows for the peeks', or back (ADR 0263): a peek builds with
    /// rows of its own, so the window's next frame shapes nothing a peek drew.
    pub(crate) fn swap_rows(&mut self) {
        self.shaping.swap();
    }

    /// Rows shaped so far by the panes still here, for tests.
    #[cfg(test)]
    pub(crate) fn shaped_count(&self) -> u64 {
        self.shaping.shaped_count()
    }

    /// The rows the last build shaped and reused.
    pub(crate) fn row_work(&self) -> RowWork {
        self.shaping.work()
    }

    pub(crate) fn rects(&self) -> &[Rect] {
        &self.draws.rects
    }

    pub(crate) fn rounded(&self) -> &[Rounded] {
        &self.draws.rounded
    }

    pub(crate) fn waves(&self) -> &[Wave] {
        &self.draws.waves
    }

    pub(crate) fn images(&self) -> &[ImageDraw] {
        &self.draws.images
    }

    pub(crate) fn quads(&self) -> &[GlyphInstance] {
        &self.draws.quads
    }

    /// The layers to draw, back to front.
    pub(crate) fn layers(&self) -> &[LayerDraw] {
        &self.layers
    }

    /// Builds the frame of `panes`, a scaled line's rows with the scaled text system
    /// (ADR 0246).
    pub(crate) fn build<G: GlyphSource>(
        &mut self,
        panes: &[Pane<'_>],
        systems: &mut TextSystems<'_>,
        glyphs: &mut G,
    ) {
        debug_assert!(
            panes
                .iter()
                .enumerate()
                .all(|(i, a)| panes[..i].iter().all(|b| a.id != b.id)),
            "panes in a list share a PaneId, and with it their shaped rows"
        );
        debug_assert!(
            panes.iter().enumerate().all(|(i, a)| {
                panes[..i]
                    .iter()
                    .all(|b| a.layer != b.layer || !overlap(a.region, b.region))
            }),
            "panes in one layer overlap, so one's rectangles would not hide the other's text"
        );
        // The sort keeps the list's order inside a layer.
        self.order.clear();
        self.order.extend(0..panes.len());
        self.order.sort_by_key(|&index| panes[index].layer);
        self.shaping.begin(panes);
        let metrics = systems.metrics();
        // A frame that fills the atlas clears it and is built once more, so a
        // full atlas never leaves glyphs invisible for good.
        for attempt in 0..2 {
            self.build_once(panes, metrics, systems, glyphs);
            if !glyphs.take_full() {
                break;
            }
            if attempt == 0 {
                log::debug!("glyph atlas is full; clearing it");
                glyphs.clear();
            }
        }
    }

    fn build_once<G: GlyphSource>(
        &mut self,
        panes: &[Pane<'_>],
        metrics: (CellMetrics, CellMetrics),
        systems: &mut TextSystems<'_>,
        glyphs: &mut G,
    ) {
        self.draws.rects.clear();
        self.draws.rounded.clear();
        self.draws.change_parts = 0;
        self.draws.waves.clear();
        self.draws.images.clear();
        self.draws.quads.clear();
        self.layers.clear();
        let mut current = None;
        for &index in self.order.iter().rev() {
            let pane = &panes[index];
            if current != Some(pane.layer) {
                current = Some(pane.layer);
                self.draws.end_layer(&mut self.layers);
                let rects = self.draws.rects.len() as u32;
                let rounded = self.draws.rounded.len() as u32;
                let waves = self.draws.waves.len() as u32;
                let images = self.draws.images.len() as u32;
                let quads = self.draws.quads.len() as u32;
                self.layers.push(LayerDraw {
                    rects: rects..rects,
                    rounded: rounded..rounded,
                    waves: waves..waves,
                    images: images..images,
                    quads: quads..quads,
                });
            }
            let draws = &mut self.draws;
            draws.placing.enter(pane.origin, pane.region);
            let pictures = draws.begin_dim(pane.dim);
            let start = draws.start();
            (self.shaping).draw(pane.id, |rows, store| {
                draw_pane(draws, pane, metrics, (rows, store), systems, glyphs);
            });
            self.draws.dim_pictures(pictures);
            self.draws.lift(&start, pane.lift, metrics.0.point());
            if let Some(layer) = self.layers.last_mut() {
                layer.rects.end = self.draws.rects.len() as u32;
                layer.rounded.end = self.draws.rounded.len() as u32;
                layer.waves.end = self.draws.waves.len() as u32;
                layer.images.end = self.draws.images.len() as u32;
                layer.quads.end = self.draws.quads.len() as u32;
            }
        }
        self.draws.end_layer(&mut self.layers);
        self.layers.reverse();
    }
}

/// Draws `pane` in the base cells `metrics`, a window's scaled lines in `scaled` (ADR 0246),
/// with its `rows`, which let go of a buffer's rows to `store` if it shows something else now.
fn draw_pane<G: GlyphSource>(
    draws: &mut Draws,
    pane: &Pane<'_>,
    (metrics, scaled): (CellMetrics, CellMetrics),
    (rows, store): (&mut Rows, &mut Store),
    systems: &mut TextSystems<'_>,
    glyphs: &mut G,
) {
    if !matches!(pane.content, PaneContent::Text(_)) {
        rows.spill(store);
    }
    let (unscrolled, boxed) = layout_of(pane, (metrics, scaled), draws.placing.origin());
    // A text pane's cursor box is filled last, over its background and boxes, and
    // none of them can take its place.
    let cursor = pane_cursor(pane);
    let hollow = matches!(&pane.content, PaneContent::Text(view) if view.cursor_style == CursorStyle::Hollow);
    let held = held_rects(pane, cursor, hollow);
    draws.held += held;
    draw_behind(draws, pane, &unscrolled, (metrics, scaled));
    match &pane.content {
        PaneContent::Text(view) => {
            // A window's rows and its gutter's know a scaled line's cells (ADR 0246).
            let placed = (&unscrolled.with_scaled(scaled), cursor, hollow, held);
            draw_text_pane(
                draws,
                (pane, view),
                placed,
                (metrics, (rows, store)),
                (systems, glyphs),
            );
        }
        // What is no buffer's is drawn in the base font (ADR 0246), but in a box of its own
        // (ADR 0301, as amended).
        PaneContent::Lines(lines) => {
            draw_line_pane(
                draws,
                (pane, &unscrolled.with_scaled(scaled), metrics),
                (*lines, &[][..]),
                (rows, (systems.of(boxed), boxed), glyphs),
            );
        }
        PaneContent::MarkedLines(marked) => {
            draw_line_pane(
                draws,
                (pane, &unscrolled.with_scaled(scaled), metrics),
                (marked.lines, marked.marks),
                (rows, (systems.of(boxed), boxed), glyphs),
            );
        }
        PaneContent::Divider
        | PaneContent::Edge(_)
        | PaneContent::Pill(_)
        | PaneContent::Signs(_)
        | PaneContent::Rule { .. }
        | PaneContent::Icons(_) => draw_shapes(draws, pane, &unscrolled, metrics),
        PaneContent::Image(view) => draw_image(draws, view, &unscrolled, pane.region),
        PaneContent::Device(view) => {
            let text = (rows, &mut *systems.base as &mut dyn TextSystem, glyphs);
            device::draw_device(draws, view, (&unscrolled, pane.region), text);
        }
        PaneContent::Grid(view) => {
            let layout = (&unscrolled, held, metrics);
            let text = (rows, &mut *systems.base as &mut dyn TextSystem, glyphs);
            grid_pane::draw_grid(draws, view, pane, layout, text);
        }
        PaneContent::Masked(masked) => {
            let layout = unscrolled.with_bands(pane.bands);
            let mut layout = between(layout, pane.rules, metrics);
            if let Some(cells) = cursor {
                layout = layout.with_cursor(cells);
            }
            let span = [Span {
                text: masked.text,
                face: Face::Float,
            }];
            let line: [&[Span<'_>]; 1] = [&span];
            draw_lines(
                draws,
                (&line, &[]),
                (&layout, None),
                pane.region.rows.min(1),
                rows,
                (&mut *systems.base, false),
                glyphs,
            );
            draws.held -= held;
            if let Some(cells) = cursor {
                fill_cursor(draws, (&unscrolled, None), cells, false, metrics);
            }
        }
    }
}

/// Draws what is behind `pane`'s content, in its unscrolled `layout`: its background, its panel and
/// its rules, but a view's, which its fills are drawn around.
fn draw_behind(
    draws: &mut Draws,
    pane: &Pane<'_>,
    layout: &Layout,
    (metrics, scaled): (CellMetrics, CellMetrics),
) {
    if let Some(face) = pane.background {
        draws.fill_unless_clear(layout.frame_cells(pane.region), face, pane.layer);
    }
    draw_panel(draws, pane, (metrics, scaled));
    if !matches!(&pane.content, PaneContent::Text(_)) {
        draw_rules(draws, pane, layout, metrics);
    }
}

/// Adds the rounded boxes of `pane`'s panel, if it has one, as many as there is room for.
fn draw_panel(draws: &mut Draws, pane: &Pane<'_>, (metrics, scaled): (CellMetrics, CellMetrics)) {
    if let Some(panel) = &pane.panel {
        let room = MAX_ROUNDED.saturating_sub(draws.rounded.len());
        let origin = draws.placing.origin();
        let at = (
            (pane.region, in_box(pane, metrics, origin)),
            down(pane, (metrics, scaled)),
            origin,
        );
        let boxes = panel::boxes(panel, at, metrics, &draws.theme);
        draws.rounded.extend(boxes.take(room));
    }
}

/// The rectangles `pane` holds back for what it fills last: a cursor box, or a hollow one's four
/// sides, a preedit's two underlines, and a grid's own (ADR 0120).
fn held_rects(pane: &Pane<'_>, cursor: Option<CellRect>, hollow: bool) -> usize {
    let grid = match &pane.content {
        PaneContent::Grid(view) => grid_pane::held(view, pane.region),
        _ => 0,
    };
    cursor.map_or(0, |_| if hollow { 4 } else { 1 }) + preedit_lines(pane) + grid
}

#[cfg(test)]
mod boxed_tests;
#[cfg(test)]
mod placed_tests;

#[cfg(test)]
mod peek_tests;

#[cfg(test)]
mod cut_tests;
#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod inactive_tests;
#[cfg(test)]
mod tall_tests;
#[cfg(test)]
mod translucent_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{
        Bands, FlashFill, FloatFill, Layer, Lift, Masked, PaneId, PaneRows, Panel, TextView,
    };
    use crate::rows::tests::Recorder;
    use oso_core::buffer::{Buffer, BufferId};
    use oso_core::display_map::{DisplayPoint, DisplaySnapshot};
    use oso_core::frame::FrameSize;
    use oso_core::window::{Screen, ViewSize, ViewTop};
    use oso_platform::text::GlyphFormat;

    pub(super) const LIMITS: Limits = Limits {
        rects: 1000,
        quads: 1000,
    };

    /// An atlas with a place for every glyph, 8 x 12 px on the baseline. Its
    /// first coordinate says which clearing the glyph is from, so a stale one
    /// shows, and it can run out of room or budget once.
    #[derive(Default)]
    pub(super) struct FakeAtlas {
        pub(super) generation: u32,
        pub(super) looked_up: Vec<GlyphRef>,
        /// Reports full once, after this many glyphs.
        pub(super) full_after: Option<usize>,
        full: bool,
        /// How many glyphs it has before the rest must wait.
        budget: Option<usize>,
        /// The bitmap's size, left and top, if not the usual one.
        pub(super) bitmap: Option<([u32; 2], i32, i32)>,
    }

    impl GlyphSource for FakeAtlas {
        fn get(&mut self, _system: &mut dyn TextSystem, key: GlyphRef) -> Option<AtlasGlyph> {
            self.looked_up.push(key);
            if self.full_after == Some(self.looked_up.len()) {
                self.full = true;
            }
            if let Some(budget) = &mut self.budget {
                *budget = budget.checked_sub(1)?;
            }
            let (size, left, top) = self.bitmap.unwrap_or(([8, 12], 1, 12));
            Some(AtlasGlyph {
                format: GlyphFormat::Coverage,
                uv: [self.generation, 0],
                size,
                left,
                top,
            })
        }

        fn take_full(&mut self) -> bool {
            std::mem::take(&mut self.full)
        }

        fn clear(&mut self) {
            self.generation += 1;
        }
    }

    pub(super) fn theme() -> Theme {
        crate::theme::themes()[0]
    }

    pub(super) fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
        CellRect {
            row,
            column,
            rows,
            columns,
        }
    }

    pub(super) fn id() -> BufferId {
        oso_core::editor::Editor::default().window().buffer()
    }

    /// The logical lines of `display` from `top`, as a large window shows them, kept for as
    /// long as the test runs.
    pub(super) fn screen_of(display: &DisplaySnapshot, top: ViewTop) -> &'static Screen {
        let mut screen = Screen::default();
        screen.show_lines(display, top, ViewSize::new(2048, 1024), 20);
        Box::leak(Box::new(screen))
    }

    pub(super) fn view(buffer: &Buffer) -> PaneContent<'static> {
        PaneContent::Text(text_view(buffer))
    }

    /// A plain view of `buffer` from its top, a cursor past its end.
    pub(super) fn text_view(buffer: &Buffer) -> TextView<'static> {
        TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        }
    }

    pub(super) fn pane<'a>(
        id: u32,
        region: CellRect,
        layer: u8,
        content: PaneContent<'a>,
    ) -> Pane<'a> {
        Pane {
            id: PaneId(id),
            region,
            layer: Layer(layer),
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: crate::pane::Rules::NONE,
            rows: PaneRows::Grid,
            content,
            dim: 0.0,
            lift: Lift::NONE,
        }
    }

    pub(super) fn build(scene: &mut Scene, panes: &[Pane<'_>], atlas: &mut FakeAtlas) -> Recorder {
        let mut system = Recorder::default();
        build_in(scene, panes, &mut system, atlas);
        system
    }

    /// Builds `panes` with `system` as the base text system, and no scaled row shaped.
    pub(super) fn build_in(
        scene: &mut Scene,
        panes: &[Pane<'_>],
        system: &mut dyn oso_platform::text::TextSystem,
        atlas: &mut FakeAtlas,
    ) {
        let systems = &mut TextSystems {
            base: system,
            scaled: &mut Recorder::default(),
        };
        scene.build(panes, systems, atlas);
    }

    /// The quads' top-left corners, as `(row, column)` of the 10 x 20 px grid
    /// with a margin of 8 px. The fake glyph sits 1 px in and 4 px down.
    pub(super) fn quad_cells(scene: &Scene, quads: Range<u32>) -> Vec<(i32, i32)> {
        scene.quads()[quads.start as usize..quads.end as usize]
            .iter()
            .map(|q| {
                let [x, y] = q.position();
                ((y as i32 - 12) / 20, (x as i32 - 9) / 10)
            })
            .collect()
    }

    /// A line of `text` in the text face.
    fn line(text: &str) -> [Span<'_>; 1] {
        [Span {
            text,
            face: Face::Text,
        }]
    }

    #[test]
    fn only_a_tiled_row_that_is_no_buffers_keeps_the_band_above_it() {
        // A bitmap reaching far above its row shows how far up a pane may draw.
        let top_of = |panes: &[Pane<'_>]| {
            let mut atlas = FakeAtlas {
                bitmap: Some(([8, 60], 1, 60)),
                ..FakeAtlas::default()
            };
            let mut scene = Scene::new(LIMITS, theme());
            build(&mut scene, panes, &mut atlas);
            scene.quads()[0].position()[1]
        };
        let spans = line("x");
        let lines: [&[Span<'_>]; 1] = [&spans];
        let buffer = Buffer::from_text("t", "x");
        // Row 2 starts at y 48, and the band is 4 px.
        let one_row = rect(2, 0, 1, 10);
        let tiled = pane(0, one_row, 0, PaneContent::Lines(&lines));
        assert_eq!(top_of(&[tiled]), 44.0);
        let taller = pane(0, rect(2, 0, 2, 10), 0, PaneContent::Lines(&lines));
        assert_eq!(top_of(&[taller]), 48.0);
        let in_front = pane(0, one_row, 1, PaneContent::Lines(&lines));
        assert_eq!(top_of(&[in_front]), 48.0);
        let text = pane(0, one_row, 0, view(&buffer));
        assert_eq!(top_of(&[text]), 48.0);
    }

    proptest::proptest! {
        /// Whatever the regions, the scroll position and the glyphs' bitmaps,
        /// everything a pane draws stays in its region, but for the band above
        /// the frame's top row or a tiled row that is no buffer's.
        #[test]
        fn prop_a_pane_draws_only_in_its_region(
            (row, column, rows, columns) in (0usize..6, 0usize..12, 0usize..6, 0usize..12),
            (top, left) in (0usize..8, 0usize..130),
            (bitmap_left, bitmap_top) in (-40i32..40, -40i32..40),
            (width, height) in (1u32..60, 1u32..60),
            lines in proptest::bool::ANY,
        ) {
            let region = rect(row, column, rows, columns);
            let text = "abcあd\u{202e}e\n".repeat(10);
            let buffer = Buffer::from_text("t", &text);
            let spans = line("ab\u{202e}あ");
            let spans: [&[Span<'_>]; 1] = [&spans];
            let content = if lines {
                PaneContent::Lines(&spans)
            } else {
                PaneContent::Text(TextView {
                    display: buffer.display(),
                    buffer: id(),
                    revision: 1,
                    screen: screen_of(&buffer.display(), ViewTop { row: top, left }),
                    cursor: DisplayPoint::new(top + 1, left + 1),
                    cursor_style: CursorStyle::Box,
                    others: &[],
                    preedit: None,
                    fills: &[],
                    labels: &[],
                    whitespace: false,
                    flash: None,
                    highlights: None,
                    marks: crate::pane::TextMarks::NONE,
                    styled: false,
                    bold: false,
                    sprites: Default::default(),
                    pictures: &[],
                    secret: false,
                    looks: &[],
                })
            };
            let mut panes = [pane(0, region, 0, content)];
            panes[0].background = Some(Face::Boxed);
            let mut atlas = FakeAtlas {
                bitmap: Some(([width, height], bitmap_left, bitmap_top)),
                ..FakeAtlas::default()
            };
            let mut scene = Scene::new(LIMITS, theme());
            build(&mut scene, &panes, &mut atlas);
            let (x0, y0) = (8.0 + column as f32 * 10.0, 8.0 + row as f32 * 20.0);
            let (x1, y1) = (x0 + columns as f32 * 10.0, y0 + rows as f32 * 20.0);
            let band = if row == 0 || (rows == 1 && lines) { 4.0 } else { 0.0 };
            for rect in scene.rects() {
                let ([x, y], [w, h]) = (rect.position, rect.size);
                proptest::prop_assert!(x >= x0 && y >= y0 && x + w <= x1 && y + h <= y1);
                proptest::prop_assert!(w > 0.0 && h > 0.0);
            }
            for quad in scene.quads() {
                let ([x, y], [w, h]) = (quad.position(), quad.size());
                proptest::prop_assert!(x >= x0 && y >= y0 - band && x + w <= x1 && y + h <= y1);
                proptest::prop_assert!(w > 0.0 && h > 0.0);
            }
        }
    }

    #[test]
    fn a_text_area_draws_exactly_its_rows() {
        let text = "x\n".repeat(2000);
        let buffer = Buffer::from_text("t", &text);
        for frame_rows in [0, 1, 2, 3, 40, 1000] {
            let size = FrameSize {
                rows: frame_rows,
                columns: 80,
            };
            let mut editor = oso_core::editor::Editor::default();
            // Rows as tall as the fake text system's cells (ADR 0246).
            editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
            editor.set_frame_size(size);
            let area = editor.tiled_regions().text;
            let mut scene = Scene::new(LIMITS, theme());
            let panes = [pane(0, area, 0, view(&buffer))];
            let system = build(&mut scene, &panes, &mut FakeAtlas::default());
            assert_eq!(system.shaped.len(), area.rows, "a frame of {frame_rows}");
            assert_eq!(scene.quads().len(), area.rows, "a frame of {frame_rows}");
        }
    }

    #[test]
    fn a_divider_is_one_pixel_down_the_middle_of_its_column_and_shapes_nothing() {
        let panes = [pane(0, rect(0, 5, 3, 1), 0, PaneContent::Divider)];
        let mut scene = Scene::new(LIMITS, theme());
        let system = build(&mut scene, &panes, &mut FakeAtlas::default());
        assert!(system.shaped.is_empty() && scene.quads().is_empty());
        let [line] = scene.rects() else {
            panic!("one line: {:?}", scene.rects().len());
        };
        // Column 5 of the 10 x 20 px grid, past its margin of 8 px, is x 58 to 68.
        assert_eq!(line.position, [63.0, 8.0], "the middle, on a whole pixel");
        assert_eq!(line.size, [1.0, 60.0], "its 3 rows");
        assert_eq!(line.color, theme().background(Face::Divider));
    }

    #[test]
    fn a_pane_draws_only_in_its_region() {
        let buffer = Buffer::from_text("t", &"abcdefgh\n".repeat(10));
        let panes = [pane(0, rect(2, 3, 2, 4), 0, view(&buffer))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let cells = quad_cells(&scene, 0..scene.quads().len() as u32);
        let mut expected = Vec::new();
        for row in 2..4 {
            for column in 3..7 {
                expected.push((row, column));
            }
        }
        assert_eq!(cells, expected);
    }

    #[test]
    fn scrolled_out_cells_are_not_drawn_or_looked_up() {
        let buffer = Buffer::from_text("t", &"abcdefgh\n".repeat(10));
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop { row: 3, left: 64 }),
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 2, 4), 0, content)];
        let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
        build(&mut scene, &panes, &mut atlas);
        // No text: only each row's `‹`, as all of its text is to the left (ADR 0104, as
        // amended), and only its glyph looked up.
        assert_eq!(quad_cells(&scene, 0..2), [(0, 0), (1, 0)]);
        assert_eq!(scene.quads().len(), 2);
        assert_eq!(atlas.looked_up.len(), 2);
        assert_eq!(atlas.looked_up[0], atlas.looked_up[1]);
    }

    /// A review's bands go across a gutter's row: a span in a band's face fills its cells,
    /// spaces too, and any other span draws on the pane's background (ADR 0201).
    #[test]
    fn a_band_spans_cells_fill_in_its_face_and_others_do_not() {
        let spans = [
            Span {
                text: " 12 ",
                face: Face::DiffChangedCurrent,
            },
            Span {
                text: "7 ",
                face: Face::LineNumber,
            },
        ];
        let lines: [&[Span<'_>]; 1] = [&spans];
        let panes = [pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&lines))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let filled: Vec<[f32; 4]> = scene.rects().iter().map(|rect| rect.color).collect();
        assert_eq!(filled, [theme().background(Face::DiffChangedCurrent)]);
        assert_eq!(scene.rects()[0].size[0], 4.0 * 10.0, "four cells of 10 px");
    }

    #[test]
    fn panes_in_one_layer_are_one_draw_and_each_layer_is_its_own() {
        let (a, b) = (line("aa"), line("bbb"));
        let (a, b): ([&[Span<'_>]; 1], [&[Span<'_>]; 1]) = ([&a], [&b]);
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&a)),
            pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&b)),
            pane(2, rect(0, 0, 1, 10), 3, PaneContent::Lines(&b)),
        ];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let layers = scene.layers();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].quads.len(), 5, "the tiled layer's two panes");
        assert_eq!(layers[1].quads.len(), 3, "the layer in front");
        assert_eq!(scene.quads().len(), 8);
    }

    #[test]
    fn layers_are_drawn_from_the_back_whatever_the_list_order() {
        let (back, front) = (line("b"), line("ff"));
        let (back, front): ([&[Span<'_>]; 1], [&[Span<'_>]; 1]) = ([&back], [&front]);
        let panes = [
            pane(0, rect(0, 0, 1, 10), 5, PaneContent::Lines(&front)),
            pane(1, rect(0, 0, 1, 10), 0, PaneContent::Lines(&back)),
        ];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(scene.layers()[0].quads.len(), 1);
        assert_eq!(scene.layers()[1].quads.len(), 2);
    }

    #[test]
    fn each_layer_holds_its_own_rectangles_and_text() {
        let text = line("x");
        let text: [&[Span<'_>]; 1] = [&text];
        let boxed = Buffer::from_text("t", "\u{202e}");
        let mut panes = [
            pane(0, rect(0, 0, 3, 10), 0, view(&boxed)),
            pane(1, rect(1, 2, 1, 4), 1, PaneContent::Lines(&text)),
        ];
        panes[1].background = Some(Face::Text);
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let (back, front) = (&scene.layers()[0], &scene.layers()[1]);
        let colors = |rects: &Range<u32>| -> Vec<[f32; 4]> {
            scene.rects()[rects.start as usize..rects.end as usize]
                .iter()
                .map(|r| r.color)
                .collect()
        };
        assert_eq!(colors(&back.rects), [theme().background(Face::Boxed)]);
        assert_eq!(colors(&front.rects), [theme().background(Face::Text)]);
        assert_eq!(quad_cells(&scene, front.quads.clone()), [(1, 2)]);
        // The opaque background is the whole region, in pixels.
        let filled = scene.rects()[front.rects.start as usize];
        assert_eq!(filled.position, [28.0, 28.0]);
        assert_eq!(filled.size, [40.0, 20.0]);
    }

    #[test]
    fn a_panel_is_rounded_boxes_cut_to_the_region_and_the_margin_above_it() {
        let keys = [(rect(3, 4, 1, 3), Face::Key), (rect(3, 8, 1, 3), Face::Key)];
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(0, 2, 4, 10),
                field: Some(rect(2, 4, 1, 6)),
                field_room: rect(1, 3, 3, 8),
                keys: &keys,
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 6, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert!(scene.rects().is_empty(), "no background, no border");
        let rounded = scene.rounded();
        assert_eq!(rounded.len(), 4, "the panel, its field and two keys");
        assert_eq!(scene.layers()[0].rounded, 0..4);
        // Cells are 10 x 20 px from (8, 8), and a point is 20 / 16 px. On the top row the
        // panel reaches the surface's edge, with its top corners square.
        let panel = rounded[0];
        // Its right edge is in its last cell, where the region ends.
        assert_eq!(panel.rect, [28.0, 0.0, 99.0, 88.0]);
        assert_eq!(panel.radii, [0.0, 0.0, 10.0, 10.0]);
        // Every quad is cut to the region, and to the margin above it on the top row.
        for r in rounded {
            let [x0, y0, x1, y1] = r.bounds;
            assert!(
                x0 >= 8.0 && y0 >= 0.0 && x1 <= 128.0 && y1 <= 128.0,
                "{r:?}"
            );
        }
        assert_eq!(panel.bounds[1], 0.0);
        assert!(panel.shadow[3] > 0.0 && panel.params[2] > 0.0);
        // The field reaches past its cells and its outline ends there.
        let field = rounded[1];
        assert_eq!(
            field.rect,
            [48.0 - 7.0, 48.0 - 4.0, 60.0 + 14.0, 20.0 + 8.0]
        );
        assert_eq!(field.fill, theme().background(Face::Field));
        assert_eq!(field.outline, theme().foreground(Face::Field));
        assert_eq!(rounded[2].fill, theme().background(Face::Key));
        // A prompt's panel has a fill of its own, apart from the text's (ADR 0241).
        assert_eq!(panel.fill, theme().panel().prompt);
        assert_ne!(panel.fill, theme().background(Face::Text));
    }

    #[test]
    fn a_panel_off_the_top_edge_has_all_four_corners_rounded_and_keeps_to_its_cells() {
        // Where a completion's float starts, below the top row (ADR 0241).
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(3, 2, 4, 10),
                field: Some(rect(5, 4, 1, 6)),
                field_room: rect(4, 3, 3, 8),
                keys: &[],
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 12, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let panel = scene.rounded()[0];
        // Cells are 10 x 20 px from (8, 8): row 3 starts at y 68, and 8 points are 10 px.
        // The region ends at its right side, whose edge is in its last cell.
        assert_eq!(panel.rect, [28.0, 68.0, 99.0, 80.0]);
        assert_eq!(panel.radii, [10.0; 4]);
        assert_eq!(panel.fill, theme().panel().prompt);
        assert!(panel.params[0] > 0.0, "a hairline all round");
        assert!(panel.shadow[3] > 0.0 && panel.params[2] > 0.0);
    }

    #[test]
    fn a_field_reaches_only_into_its_room_and_a_box_out_of_the_region_is_dropped() {
        let keys = [(rect(9, 4, 1, 3), Face::Key)];
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(0, 2, 2, 10),
                // No gap and no padding: the field keeps to its row.
                field: Some(rect(1, 4, 1, 6)),
                field_room: rect(1, 4, 1, 6),
                keys: &keys,
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 2, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rounded = scene.rounded();
        assert_eq!(rounded.len(), 2, "the key below the region is dropped");
        // The row's cells are x 48..108 and y 28..48, the outline 1 px inside them.
        assert_eq!(rounded[1].rect, [49.0, 29.0, 58.0, 18.0]);
        // The shadow stops at the region's bottom, y 48.
        assert_eq!(rounded[0].bounds[3], 48.0);
    }

    #[test]
    fn the_selected_candidate_is_a_band_on_its_row_inside_the_panel() {
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(0, 1, 6, 10),
                field: None,
                field_room: rect(0, 0, 0, 0),
                keys: &[],
                marked: None,
                selected: Some(rect(4, 2, 1, 8)),
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 8, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rounded = scene.rounded();
        assert_eq!(rounded.len(), 2);
        let [panel, row] = [rounded[0], rounded[1]];
        assert_eq!(row.fill, theme().background(Face::CompletionSelected));
        // The row's cells are x 28..108, more than 6 points inside the panel: the band keeps
        // to them (ADR 0299).
        let [x, y, width, height] = row.rect;
        let [px, _, pwidth, _] = panel.rect;
        assert_eq!((x, width), (28.0, 80.0));
        assert!(x >= px + 8.0 && x + width <= px + pwidth - 8.0);
        assert_eq!((y, height), (8.0 + 4.0 * 20.0, 20.0));
    }

    #[test]
    fn a_menus_chips_reach_past_their_keys_and_its_default_head_is_marked_in_its_column() {
        let keys = [(rect(2, 3, 1, 1), Face::MenuKeyStay)];
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(0, 1, 6, 30),
                field: None,
                field_room: rect(0, 0, 0, 0),
                keys: &keys,
                marked: Some(rect(3, 3, 1, 8)),
                selected: None,
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 8, 40), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rounded = scene.rounded();
        let chip = rounded.last().unwrap();
        assert_eq!(chip.fill, theme().background(Face::MenuKeyStay));
        // The key's cell is x 38..48: the chip reaches 3 points (4 px of a 20 px cell) past it.
        assert_eq!((chip.rect[0], chip.rect[2]), (34.0, 18.0));
        let marked = rounded[rounded.len() - 2];
        assert_eq!(marked.fill, theme().background(Face::CompletionSelected));
        // The row's cells are x 38..118; it is not stretched across the panel.
        let [x, _, width, _] = marked.rect;
        assert!(x < 38.0 && x > 18.0 && x + width > 118.0 && x + width < 318.0);
    }

    #[test]
    fn every_float_has_one_frame_and_the_fill_of_its_role() {
        let theme = theme();
        let fills = [
            (FloatFill::Prompt, theme.panel().prompt),
            (FloatFill::Surface, theme.panel().surface),
            (FloatFill::Content, theme.background(Face::Text)),
        ];
        for (fill, colour) in fills {
            let panes = [Pane {
                rows: PaneRows::Grid,
                panel: Some(Panel {
                    cells: rect(2, 2, 4, 8),
                    field: None,
                    field_room: rect(0, 0, 0, 0),
                    keys: &[],
                    marked: None,
                    selected: Some(rect(4, 2, 1, 8)),
                    fill,
                    edge: Face::FloatEdge,
                    chips: &[],
                    inside: crate::pane::Inside::NONE,
                }),
                ..pane(0, rect(0, 0, 8, 12), 16, PaneContent::Lines(&[]))
            }];
            let mut scene = Scene::new(LIMITS, theme);
            build(&mut scene, &panes, &mut FakeAtlas::default());
            let rounded = scene.rounded();
            // One box: rounded at 8 points of a 20 px cell, a one-pixel edge, the shadow.
            let (panel, band) = (rounded[0], rounded[1]);
            assert_eq!(panel.fill, colour, "{fill:?}");
            assert_eq!(panel.radii, [10.0; 4]);
            assert_eq!(panel.outline, theme.foreground(Face::FloatEdge));
            assert_eq!(panel.params[0], 1.0);
            assert_eq!(panel.shadow[..3], theme.panel().shadow[..3]);
            assert!(panel.shadow[3] > 0.0 && panel.params[2] > 0.0);
            // The selected row, given across the panel, is a rounded band 6 points (8 px)
            // inside it.
            assert_eq!(band.fill, theme.background(Face::CompletionSelected));
            assert_eq!(band.rect[0], panel.rect[0] + 8.0);
            assert_eq!(band.rect[2], panel.rect[2] - 16.0);
            assert_eq!(band.radii, [5.0; 4]);
        }
    }

    #[test]
    fn a_band_beside_a_preview_ends_where_its_cells_do() {
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(2, 2, 4, 8),
                field: None,
                field_room: rect(0, 0, 0, 0),
                keys: &[],
                marked: None,
                // The list's columns only, the preview right of them.
                selected: Some(rect(4, 2, 1, 3)),
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 8, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rounded = scene.rounded();
        let (panel, band) = (rounded[0], rounded[1]);
        assert_eq!(band.fill, theme().background(Face::CompletionSelected));
        // Cells of 10 px: 8 px inside the panel's left edge, to the end of its 3 cells.
        assert_eq!(band.rect[0], panel.rect[0] + 8.0);
        assert_eq!(band.rect[0] + band.rect[2], panel.rect[0] + 30.0);
        assert!(
            band.rect[0] + band.rect[2] < panel.rect[0] + panel.rect[2],
            "short of the preview's columns"
        );
    }

    #[test]
    fn a_shadow_with_little_room_below_shrinks_to_end_inside_its_pane() {
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: rect(0, 2, 2, 10),
                field: None,
                field_room: rect(0, 0, 0, 0),
                keys: &[],
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, rect(0, 0, 3, 12), 16, PaneContent::Lines(&[]))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let panel = scene.rounded()[0];
        // The panel ends at y 48 and the pane at 68: the shadow's reach fits in 20 px.
        let [_, down, sigma, _] = panel.params;
        assert!(3.0 * sigma + down <= 20.0 + 1e-3, "{sigma} {down}");
        assert!(panel.shadow[3] < theme().panel().shadow[3]);
    }

    #[test]
    fn a_frame_with_no_panel_has_no_rounded_box() {
        let lines: [&[Span<'_>]; 1] = [&line("abc")];
        let panes = [Pane {
            rows: PaneRows::Grid,
            background: Some(Face::Text),
            ..pane(0, rect(0, 0, 3, 10), 0, PaneContent::Lines(&lines))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert!(scene.rounded().is_empty());
        assert!(scene.layers().iter().all(|layer| layer.rounded.is_empty()));
    }

    #[test]
    fn other_cursors_are_dim_outlines_under_the_primarys_box() {
        let buffer = Buffer::from_text("t", "abc");
        let others = [rect(0, 2, 1, 1)];
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 0),
            cursor_style: CursorStyle::Box,
            others: &others,
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 3), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects = scene.rects();
        let dim = theme().background(Face::SecondaryCursor);
        let outline: Vec<_> = rects.iter().filter(|r| r.color == dim).collect();
        assert_eq!(outline.len(), 4, "four sides");
        assert_eq!(
            (outline[0].position, outline[0].size),
            ([28.0, 8.0], [10.0, 1.0])
        );
        let last = rects.last().unwrap();
        assert_eq!(
            last.color,
            theme().background(Face::Cursor),
            "the primary's box last"
        );
        assert_eq!(scene.quads().len(), 3, "every glyph still shows");
    }

    #[test]
    fn a_hollow_cursor_is_an_outline_over_glyphs_as_they_are() {
        let buffer = Buffer::from_text("t", "abc");
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 1),
            cursor_style: CursorStyle::Hollow,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 3), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects = scene.rects();
        assert_eq!(rects.len(), 4);
        assert!(
            rects
                .iter()
                .all(|r| r.color == theme().background(Face::Cursor))
        );
        assert_eq!(
            (rects[0].position, rects[0].size),
            ([18.0, 8.0], [10.0, 1.0])
        );
        assert_eq!(
            (rects[2].position, rects[2].size),
            ([18.0, 8.0], [1.0, 20.0])
        );
        assert_eq!(scene.quads().len(), 3, "every glyph still shows");
    }

    #[test]
    fn no_cursor_draws_no_box_and_leaves_the_glyphs_as_they_are() {
        let buffer = Buffer::from_text("t", "abc");
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 1),
            cursor_style: CursorStyle::None,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 3), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let cursor = theme().background(Face::Cursor);
        assert!(scene.rects().iter().all(|r| r.color != cursor));
        assert_eq!(scene.quads().len(), 3, "every glyph still shows");
    }

    #[test]
    fn a_masked_row_draws_what_stands_for_the_text_and_a_cursor_box() {
        let content = PaneContent::Masked(Masked {
            text: "***",
            cursor: 3,
        });
        let panes = [pane(0, rect(0, 0, 1, 5), 17, content)];
        let mut scene = Scene::new(LIMITS, theme());
        let system = build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(scene.quads().len(), 3);
        assert!(
            system
                .shaped
                .iter()
                .all(|text| text.chars().all(|c| c == '*'))
        );
        let last = scene.rects().last().unwrap();
        assert_eq!(last.color, theme().background(Face::Cursor));
        assert_eq!((last.position, last.size), ([38.0, 8.0], [10.0, 20.0]));
    }

    #[test]
    fn a_pane_keeps_only_the_bands_it_is_given() {
        let line = line("A");
        let lines: [&[Span<'_>]; 1] = [&line];
        // Bits above and below the row: [top, bottom] of the one quad, by the bands kept.
        let mut reach = Vec::new();
        for bands in [
            Bands::NONE,
            Bands {
                above: true,
                below: false,
            },
            Bands {
                above: true,
                below: true,
            },
        ] {
            let panes = [Pane {
                rows: PaneRows::Grid,
                bands,
                ..pane(0, rect(2, 0, 1, 4), 17, PaneContent::Lines(&lines))
            }];
            let mut atlas = FakeAtlas {
                bitmap: Some(([8, 40], 1, 22)),
                ..FakeAtlas::default()
            };
            let mut scene = Scene::new(LIMITS, theme());
            build(&mut scene, &panes, &mut atlas);
            let quad = &scene.quads()[0];
            reach.push([quad.position()[1], quad.position()[1] + quad.size()[1]]);
        }
        // The row spans y 48 to 68; nothing past it without a band, in any layer.
        assert_eq!(reach[0], [48.0, 68.0], "{reach:?}");
        assert!(reach[1][0] < 48.0 && reach[1][1] == 68.0, "{reach:?}");
        assert!(reach[2][0] < 48.0 && reach[2][1] > 68.0, "{reach:?}");
    }

    #[test]
    fn the_cursor_box_keeps_its_rectangle_when_boxes_fill_the_rest() {
        // Every character is a 6-cell box, more of them than the frame may draw.
        let buffer = Buffer::from_text("t", &"\u{202e}".repeat(20));
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 120), 0, content)];
        let limits = Limits {
            rects: 8,
            quads: 1000,
        };
        let mut scene = Scene::new(limits, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects = scene.rects();
        assert_eq!(rects.len(), limits.rects, "the boxes took all they could");
        assert!(
            rects[..rects.len() - 1]
                .iter()
                .all(|r| r.color == theme().background(Face::Boxed))
        );
        let last = rects.last().unwrap();
        assert_eq!(last.color, theme().background(Face::Cursor));
        assert_eq!((last.position, last.size), ([8.0, 8.0], [60.0, 20.0]));
    }

    #[test]
    fn the_cursor_box_goes_over_the_boxes_and_stays_in_the_pane() {
        let buffer = Buffer::from_text("t", "\u{202e}abc");
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(1, 1, 1, 3), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let last = scene.rects().last().unwrap();
        assert_eq!(last.color, theme().background(Face::Cursor));
        // The cursor is on a 6-cell label, cut to the 3 cells of the region.
        assert_eq!(last.position, [18.0, 28.0]);
        assert_eq!(last.size, [30.0, 20.0]);
        let boxed = scene.rects()[0];
        assert_eq!(boxed.size, [30.0, 20.0], "the box is cut too");
    }

    #[test]
    fn the_flash_is_filled_over_the_fills_at_its_strength() {
        let buffer = Buffer::from_text("t", "ab\ncd");
        let band = [rect(1, 0, 1, 8)];
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(1, 1),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[(Face::CurrentLine, &band)],
            labels: &[],
            whitespace: false,
            flash: Some(FlashFill {
                cells: rect(1, 1, 1, 7),
                strength: 0.25,
            }),
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 2, 8), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects = scene.rects();
        assert_eq!(rects[0].color, theme().background(Face::CurrentLine));
        let mut faded = theme().background(Face::Flash);
        faded[3] *= 0.25;
        assert_eq!(
            (rects[1].position, rects[1].size),
            ([18.0, 28.0], [70.0, 20.0])
        );
        assert_eq!(rects[1].color, faded, "over the band, at a quarter");
    }

    /// What marks an escape or an invisible character stays over the flash, so a flash never
    /// hides one.
    #[test]
    fn the_boxes_stay_over_the_flash() {
        let buffer = Buffer::from_text("t", "a\u{202e}b");
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: Some(FlashFill {
                cells: rect(0, 0, 1, 12),
                strength: 1.0,
            }),
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 12), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let colors: Vec<_> = scene.rects().iter().map(|rect| rect.color).collect();
        let flash = colors
            .iter()
            .position(|&c| c == theme().background(Face::Flash));
        let boxed = colors
            .iter()
            .position(|&c| c == theme().background(Face::Boxed));
        assert!(flash < boxed && flash.is_some(), "{colors:?}");
    }

    #[test]
    fn the_region_goes_behind_the_boxes_and_the_cursor_and_stays_in_the_pane() {
        let buffer = Buffer::from_text("t", "\u{202e}abc\nde");
        let region = [rect(1, 1, 1, 8), rect(2, 1, 1, 20)];
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(1, 1),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[(Face::Region, &region)],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let mut panes = [pane(0, rect(1, 1, 2, 8), 0, content)];
        panes[0].background = Some(Face::Text);
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects: Vec<_> = scene
            .rects()
            .iter()
            .map(|rect| (rect.position, rect.size, rect.color))
            .collect();
        assert_eq!(
            rects,
            [
                ([18.0, 28.0], [80.0, 40.0], theme().background(Face::Text)),
                ([18.0, 28.0], [80.0, 20.0], theme().background(Face::Region)),
                ([18.0, 48.0], [80.0, 20.0], theme().background(Face::Region)),
                ([18.0, 28.0], [60.0, 20.0], theme().background(Face::Boxed)),
                ([28.0, 48.0], [10.0, 20.0], theme().background(Face::Cursor)),
            ],
            "the second row of the region is cut to the pane"
        );
    }

    #[test]
    fn a_preedit_is_underlined_its_segment_more_thickly_and_the_box_goes_after_it() {
        use oso_core::display_map::Preedit;
        let buffer = Buffer::from_text("t", "abc");
        // Converting な, the second of two cells of kana.
        let preedit = Preedit::new("かな".into(), Some(3..6));
        // The rows laid out with it at the cursor, after `a`.
        let mut editor = oso_core::editor::Editor::with_buffer(Buffer::from_text("t", "abc"));
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        editor.set_view_size(ViewSize::new(1, 10));
        editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(1);
        editor.set_preedit(Some(preedit.clone()));
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: &screen,
            cursor: DisplayPoint::new(0, 1),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: Some(&preedit),
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, 1, 10), 0, content)];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let rects: Vec<_> = scene
            .rects()
            .iter()
            .map(|rect| (rect.position, rect.size, rect.color))
            .collect();
        let line = theme().background(Face::Preedit);
        assert_eq!(
            rects,
            [
                ([18.0, 27.0], [40.0, 1.0], line),
                ([38.0, 26.0], [20.0, 2.0], line),
                ([58.0, 8.0], [10.0, 20.0], theme().background(Face::Cursor)),
            ],
            "the box is on b, pushed to column 5"
        );
        assert_eq!(
            quad_cells(&scene, 0..scene.quads().len() as u32),
            [(0, 0), (0, 1), (0, 3), (0, 5), (0, 6)]
        );
    }

    #[test]
    fn a_switch_of_theme_shapes_and_rasterizes_nothing_again() {
        let buffer = Buffer::from_text("t", "text\u{202e}");
        let content = || {
            PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id(),
                revision: 1,
                screen: screen_of(&buffer.display(), ViewTop::default()),
                cursor: DisplayPoint::new(0, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            })
        };
        let mut scene = Scene::new(LIMITS, theme());
        let mut atlas = FakeAtlas::default();
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 2, 12), 0, content())],
            &mut atlas,
        );
        let (glyphs, before) = (atlas.looked_up.len(), scene.rects()[0].color);
        let other = theme().swapped();
        scene.set_theme(other);
        let system = build(
            &mut scene,
            &[pane(0, rect(0, 0, 2, 12), 0, content())],
            &mut atlas,
        );
        assert!(system.shaped.is_empty(), "{:?}", system.shaped);
        assert_eq!(
            atlas.looked_up.len(),
            2 * glyphs,
            "the same glyphs, from the atlas"
        );
        assert_eq!(scene.rects()[0].color, other.background(Face::Boxed));
        assert_ne!(scene.rects()[0].color, before);
        assert_eq!(scene.quads()[0].color(), other.foreground(Face::Cursor));
    }

    #[test]
    fn a_wrapped_row_goes_on_from_the_left_edge_and_marks_the_last_column() {
        // 11 columns: `aaaaaa ` and the mark's column, then `bbbbbb` from the left edge.
        let text = "aaaaaa bbbbbb";
        let mut editor = oso_core::editor::Editor::with_buffer(Buffer::from_text("t", text));
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        editor.set_view_size(ViewSize::new(3, 11));
        let id = editor.window().buffer();
        editor.set_wraps(id, true);
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let buffer = editor.current().1;
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id,
            revision: buffer.revision(),
            screen: &screen,
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let mut scene = Scene::new(LIMITS, theme());
        let system = build(
            &mut scene,
            &[pane(0, rect(0, 0, 3, 11), 0, content)],
            &mut FakeAtlas::default(),
        );
        assert_eq!(system.shaped, ["aaaaaa ", "\u{21a9}", "bbbbbb"]);
        let quads = u32::try_from(scene.quads().len()).unwrap();
        let cells = quad_cells(&scene, 0..quads);
        let rest = [
            (0, 6),
            (0, 10),
            (1, 0),
            (1, 1),
            (1, 2),
            (1, 3),
            (1, 4),
            (1, 5),
        ];
        assert_eq!(cells[6..], rest);
        let mark = scene.quads()[7].color();
        assert_eq!(mark, theme().foreground(Face::WrapMark));
    }

    #[test]
    fn a_native_transcripts_row_goes_on_indented_and_draws_nothing_before_it() {
        // 21 columns: 20 of text and the mark's. The rows the item goes on in start under its
        // text, at column 4.
        let mut editor = oso_core::editor::Editor::default();
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        editor.set_view_size(ViewSize::new(3, 21));
        let id = editor.add_native_session_buffer("*claude: s*");
        editor.set_wraps(id, true);
        editor.show(id);
        let text = "  - aaaa bbbb cccc dddd";
        editor.replace_native_rows(id, 0..0, text, &[]);
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let buffer = editor.current().1;
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id,
            revision: buffer.revision(),
            screen: &screen,
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let mut scene = Scene::new(LIMITS, theme());
        let panes = [pane(0, rect(0, 0, 3, 21), 0, content)];
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let quads = u32::try_from(scene.quads().len()).unwrap();
        let cells = quad_cells(&scene, 0..quads);
        let on = |row| {
            let on_row = cells.iter().filter(move |cell| cell.0 == row);
            on_row.map(|cell| cell.1).collect::<Vec<_>>()
        };
        assert_eq!(on(0).last(), Some(&20), "the mark");
        assert_eq!(on(1), [4, 5, 6, 7], "only its own text");
    }

    /// A frame of `editor`'s tiled window in a region of `rows` by `columns`, and how many rows
    /// it shaped.
    fn frame_of(
        scene: &mut Scene,
        editor: &oso_core::editor::Editor,
        (rows, columns): (usize, usize),
    ) -> u64 {
        let before = scene.shaped_count();
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let (window, buffer) = editor.current();
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: window.buffer(),
            revision: buffer.revision(),
            screen: &screen,
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let panes = [pane(0, rect(0, 0, rows, columns), 0, content)];
        build(scene, &panes, &mut FakeAtlas::default());
        scene.shaped_count() - before
    }

    #[test]
    fn typing_in_a_wrapped_line_shapes_only_the_rows_that_change() {
        // 11 columns: `a ` and then a row for each word, which moves a cell along its line with
        // each character typed at the start but keeps its text.
        let text = format!("a {}", "bbbbbbbbb ".repeat(20));
        let mut editor = oso_core::editor::Editor::with_buffer(Buffer::from_text("t", &text));
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        editor.set_view_size(ViewSize::new(8, 11));
        let id = editor.window().buffer();
        editor.set_wraps(id, true);
        let mut scene = Scene::new(LIMITS, theme());
        assert_eq!(
            frame_of(&mut scene, &editor, (8, 11)),
            8,
            "every row at first"
        );
        let counted = |shaped, reused| RowWork {
            shaped,
            reused,
            restored: 0,
        };
        assert_eq!(scene.row_work(), counted(8, 0));
        for typed in 0..3 {
            editor.begin_undo_group();
            let edit = oso_core::buffer::Replacement {
                range: typed..typed,
                text: "x",
            };
            editor.apply_edits(id, &[edit]).unwrap();
            editor.end_undo_group();
            assert_eq!(
                frame_of(&mut scene, &editor, (8, 11)),
                1,
                "the first row only"
            );
            assert_eq!(scene.row_work(), counted(1, 7), "the frame's counts");
        }
    }

    #[test]
    fn scrolling_up_a_row_shapes_only_the_row_that_comes_into_view() {
        let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
        let buffer = Buffer::from_text("t", &text);
        let display = buffer.display();
        let mut scene = Scene::new(LIMITS, theme());
        let frame = |top: usize, scene: &mut Scene| {
            let mut screen = Screen::default();
            screen.show_lines(
                &display,
                ViewTop { row: top, left: 0 },
                ViewSize::new(40, 20),
                20,
            );
            let content = PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id(),
                revision: 1,
                screen: &screen,
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            });
            let panes = [pane(0, rect(0, 0, 40, 20), 0, content)];
            let before = scene.shaped_count();
            build(scene, &panes, &mut FakeAtlas::default());
            scene.shaped_count() - before
        };
        assert_eq!(frame(50, &mut scene), 40);
        // Up a row, then a page down past what was shaped, then up a row from there.
        assert_eq!(frame(49, &mut scene), 1, "only line 49 is new");
        assert_eq!(frame(59, &mut scene), 9, "lines 90 to 98");
        assert_eq!(frame(58, &mut scene), 0, "line 58 is kept");
        // A page each way, as C-v and M-v: both pages stay shaped.
        assert_eq!(frame(18, &mut scene), 31, "lines 18 to 48");
        assert_eq!(frame(58, &mut scene), 0, "the page left stays shaped");
        assert_eq!(frame(18, &mut scene), 0);
    }

    #[test]
    fn pages_down_and_a_jump_to_the_end_and_back_keep_the_first_page() {
        // As the big file's keys: C-v twice, M->, then M-< back to the top.
        let text: String = (0..1000).map(|line| format!("line {line}\n")).collect();
        let buffer = Buffer::from_text("t", &text);
        let display = buffer.display();
        let mut scene = Scene::new(LIMITS, theme());
        let frame = |top: usize, scene: &mut Scene| {
            let mut screen = Screen::default();
            screen.show_lines(
                &display,
                ViewTop { row: top, left: 0 },
                ViewSize::new(40, 20),
                20,
            );
            let content = PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id(),
                revision: 1,
                screen: &screen,
                cursor: DisplayPoint::new(10_000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            });
            let panes = [pane(0, rect(0, 0, 40, 20), 0, content)];
            let before = scene.shaped_count();
            build(scene, &panes, &mut FakeAtlas::default());
            scene.shaped_count() - before
        };
        assert_eq!(frame(0, &mut scene), 40);
        assert_eq!(frame(38, &mut scene), 38);
        assert_eq!(frame(76, &mut scene), 38);
        assert_eq!(frame(961, &mut scene), 39, "the end, its last row empty");
        assert_eq!(frame(0, &mut scene), 0, "the first page is still shaped");
    }

    #[test]
    fn scrolling_sideways_keeps_a_screen_of_rows_and_redraws_shape_nothing() {
        let text = format!("{}\n", "x".repeat(4096)).repeat(20);
        let buffer = Buffer::from_text("t", &text);
        let display = buffer.display();
        let mut scene = Scene::new(LIMITS, theme());
        let frame = |left: usize, scene: &mut Scene| {
            let mut screen = Screen::default();
            screen.show_lines(
                &display,
                ViewTop { row: 0, left },
                ViewSize::new(20, 40),
                20,
            );
            let content = PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id(),
                revision: 1,
                screen: &screen,
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            });
            let panes = [pane(0, rect(0, 0, 20, 40), 0, content)];
            let before = scene.shaped_count();
            build(scene, &panes, &mut FakeAtlas::default());
            scene.shaped_count() - before
        };
        for step in 0..60 {
            frame(step * 64, &mut scene);
            assert!(scene.shaping.rows[0].1.len() <= 6 * 20 + 64);
        }
        assert_eq!(
            frame(59 * 64, &mut scene),
            0,
            "an idle redraw shapes nothing"
        );
    }

    #[test]
    fn turning_whitespace_on_shapes_the_rows_again_and_draws_the_marks() {
        let buffer = Buffer::from_text("t", "a\tb");
        let content = |whitespace| {
            PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id(),
                revision: 1,
                screen: screen_of(&buffer.display(), ViewTop::default()),
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            })
        };
        let mut scene = Scene::new(LIMITS, theme());
        let mut atlas = FakeAtlas::default();
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 1, 20), 0, content(false))],
            &mut atlas,
        );
        let plain = scene.quads().len();
        // The same revision: only the switch changed, and the row is shaped again.
        let system = build(
            &mut scene,
            &[pane(0, rect(0, 0, 1, 20), 0, content(true))],
            &mut atlas,
        );
        assert!(
            system.shaped.iter().any(|piece| piece == "»"),
            "{:?}",
            system.shaped
        );
        assert_eq!(scene.quads().len(), plain + 1, "the tab's mark");
        let mark = scene.quads()[1].color();
        assert_eq!(mark, theme().foreground(Face::Whitespace));
    }

    #[test]
    fn a_box_followed_by_another_ends_a_pixel_short() {
        let buffer = Buffer::from_text("t", "\u{202e}\u{202e}a\u{202e}");
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let mut scene = Scene::new(LIMITS, theme());
        build(
            &mut scene,
            &[pane(0, rect(0, 0, 1, 20), 0, content)],
            &mut FakeAtlas::default(),
        );
        let boxes: Vec<_> = scene
            .rects()
            .iter()
            .map(|r| (r.position[0], r.size[0]))
            .collect();
        // Two labels of 6 cells side by side, then a letter and a third, past the margin.
        assert_eq!(boxes, [(8.0, 59.0), (68.0, 60.0), (138.0, 60.0)]);
    }

    #[test]
    fn panes_keep_their_own_rows() {
        let (one, two) = (Buffer::from_text("t", "one"), Buffer::from_text("t", "two"));
        let mut editor = oso_core::editor::Editor::default();
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        let second = editor.add_buffer(Buffer::from_text("t", ""));
        let content = |buffer: &Buffer, id: BufferId| {
            PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: id,
                revision: 1,
                screen: screen_of(&buffer.display(), ViewTop::default()),
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            })
        };
        let panes = |first, second_id| {
            [
                pane(0, rect(0, 0, 1, 10), 0, content(&one, first)),
                pane(1, rect(1, 0, 1, 10), 0, content(&two, second_id)),
            ]
        };
        let mut scene = Scene::new(LIMITS, theme());
        let mut atlas = FakeAtlas::default();
        // Two buffers side by side: if the panes shared a cache, each frame
        // would drop the other's rows and shape both again.
        let system = build(&mut scene, &panes(id(), second), &mut atlas);
        assert_eq!(system.shaped.len(), 2);
        for _ in 0..3 {
            let system = build(&mut scene, &panes(id(), second), &mut atlas);
            assert!(system.shaped.is_empty(), "{:?}", system.shaped);
        }
    }

    #[test]
    fn a_pane_gone_from_the_list_loses_its_rows() {
        let text = line("text");
        let text: [&[Span<'_>]; 1] = [&text];
        let with = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&text)),
            pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&text)),
        ];
        let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
        build(&mut scene, &with, &mut atlas);
        let without = [pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&text))];
        let system = build(&mut scene, &without, &mut atlas);
        assert!(system.shaped.is_empty(), "pane 1 kept its rows");
        assert_eq!(scene.shaping.rows.len(), 1);
        // Back in the list, the pane starts over.
        let system = build(&mut scene, &with, &mut atlas);
        assert_eq!(system.shaped.len(), 1);
    }

    #[test]
    fn invalidating_shapes_every_pane_again() {
        let text = line("text");
        let text: [&[Span<'_>]; 1] = [&text];
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&text)),
            pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&text)),
        ];
        let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
        build(&mut scene, &panes, &mut atlas);
        scene.invalidate();
        let system = build(&mut scene, &panes, &mut atlas);
        assert_eq!(system.shaped.len(), 2);
        assert_eq!(scene.shaped_count(), 4);
    }

    #[test]
    fn a_full_atlas_rebuilds_every_pane_with_new_places() {
        let text = line("abcd");
        let text: [&[Span<'_>]; 1] = [&text];
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&text)),
            pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&text)),
            pane(2, rect(0, 0, 1, 10), 1, PaneContent::Lines(&text)),
        ];
        // The atlas fills while the second of three panes is built.
        let mut atlas = FakeAtlas {
            full_after: Some(6),
            ..FakeAtlas::default()
        };
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut atlas);
        assert_eq!(atlas.generation, 1, "it was cleared once");
        assert_eq!(scene.quads().len(), 12, "nothing is drawn twice");
        for quad in scene.quads() {
            assert_eq!(quad.uv()[0], 1.0, "a glyph from before the clearing");
        }
        assert_eq!(scene.layers().len(), 2);
        assert_eq!(scene.layers()[0].quads.len(), 8);
    }

    #[test]
    fn text_below_cannot_take_the_place_of_what_is_in_front() {
        let long = "x".repeat(50);
        let long = line(&long);
        let warning = line("warn");
        let (long, warning): ([&[Span<'_>]; 1], [&[Span<'_>]; 1]) = ([&long], [&warning]);
        let panes = [
            // More glyphs than the frame has room for, first in the list.
            pane(0, rect(0, 0, 1, 50), 0, PaneContent::Lines(&long)),
            pane(1, rect(1, 0, 1, 50), 0, PaneContent::Lines(&warning)),
            pane(2, rect(2, 0, 1, 50), 1, PaneContent::Lines(&warning)),
        ];
        let limits = Limits {
            rects: 1000,
            quads: 20,
        };
        let mut scene = Scene::new(limits, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(scene.quads().len(), 20);
        let (back, front) = (&scene.layers()[0], &scene.layers()[1]);
        assert_eq!(front.quads.len(), 4);
        assert_eq!(
            back.quads.len(),
            16,
            "4 of the row after it, and 12 of the rest"
        );
        let cells = quad_cells(&scene, back.quads.clone());
        assert_eq!(cells.iter().filter(|(row, _)| *row == 1).count(), 4);
    }

    #[test]
    fn the_budget_of_new_glyphs_goes_to_the_front_first() {
        let text = line("abcd");
        let text: [&[Span<'_>]; 1] = [&text];
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&text)),
            pane(1, rect(0, 0, 1, 10), 1, PaneContent::Lines(&text)),
        ];
        let mut atlas = FakeAtlas {
            budget: Some(4),
            ..FakeAtlas::default()
        };
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut atlas);
        assert_eq!(scene.layers().len(), 2);
        assert!(scene.layers()[0].quads.is_empty(), "the back waits");
        assert_eq!(scene.layers()[1].quads.len(), 4);
    }

    #[test]
    fn too_many_rectangles_leave_out_those_behind() {
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&[])),
            pane(1, rect(1, 0, 1, 10), 1, PaneContent::Lines(&[])),
        ];
        let [mut back, mut front] = panes;
        back.background = Some(Face::Text);
        front.background = Some(Face::Cursor);
        let limits = Limits {
            rects: 1,
            quads: 10,
        };
        let mut scene = Scene::new(limits, theme());
        build(&mut scene, &[back, front], &mut FakeAtlas::default());
        assert_eq!(scene.rects().len(), 1);
        assert_eq!(scene.rects()[0].color, theme().background(Face::Cursor));
    }

    #[test]
    fn a_background_and_boxes_cannot_take_the_place_of_the_cursor_box() {
        let buffer = Buffer::from_text("t", &"\u{200b}".repeat(20));
        let content = PaneContent::Text(TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
            cursor: DisplayPoint::new(0, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: crate::pane::TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures: &[],
            secret: false,
            looks: &[],
        });
        let mut panes = [pane(0, rect(0, 0, 2, 200), 0, content)];
        panes[0].background = Some(Face::Modeline);
        let limits = Limits {
            rects: 5,
            quads: 1000,
        };
        let mut scene = Scene::new(limits, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let colors: Vec<_> = scene.rects().iter().map(|r| r.color).collect();
        assert_eq!(colors.len(), 5);
        assert_eq!(colors[0], theme().background(Face::Modeline));
        assert_eq!(colors[1..4], [theme().background(Face::Boxed); 3]);
        assert_eq!(colors[4], theme().background(Face::Cursor));
    }

    #[test]
    fn a_pane_with_no_cursor_box_in_it_holds_no_rectangle() {
        let buffer = Buffer::from_text("t", &"\u{200b}".repeat(20));
        let panes = [pane(0, rect(0, 0, 2, 200), 0, view(&buffer))];
        let limits = Limits {
            rects: 5,
            quads: 1000,
        };
        let mut scene = Scene::new(limits, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let colors: Vec<_> = scene.rects().iter().map(|r| r.color).collect();
        assert_eq!(colors, [theme().background(Face::Boxed); 5]);
    }

    #[test]
    fn empty_panes_draw_nothing_and_shape_nothing() {
        let buffer = Buffer::from_text("t", "text");
        let spans = line("text");
        let spans: [&[Span<'_>]; 1] = [&spans];
        let mut panes = [
            pane(0, rect(0, 0, 0, 10), 0, view(&buffer)),
            pane(1, rect(0, 0, 3, 10), 0, PaneContent::Lines(&[])),
            pane(2, rect(0, 0, 0, 0), 0, PaneContent::Lines(&spans)),
        ];
        panes[2].background = Some(Face::Text);
        let mut scene = Scene::new(LIMITS, theme());
        let system = build(&mut scene, &panes, &mut FakeAtlas::default());
        assert!(system.shaped.is_empty());
        assert!(scene.quads().is_empty());
        assert!(scene.rects().is_empty());
    }

    #[test]
    fn regions_overlap_when_they_share_a_cell() {
        let region = rect(2, 2, 2, 2);
        assert!(overlap(region, rect(3, 3, 5, 5)));
        assert!(overlap(region, region));
        assert!(!overlap(region, rect(4, 2, 2, 2)), "the row below");
        assert!(!overlap(region, rect(2, 4, 2, 2)), "the column beside");
        assert!(!overlap(region, rect(2, 2, 0, 2)), "an empty one");
        assert!(overlap(region, rect(0, 0, usize::MAX, usize::MAX)));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "panes in one layer overlap")]
    fn panes_overlapping_in_one_layer_are_refused() {
        let panes = [
            pane(0, rect(0, 0, 2, 10), 0, PaneContent::Lines(&[])),
            pane(1, rect(1, 0, 2, 10), 0, PaneContent::Lines(&[])),
        ];
        build(
            &mut Scene::new(LIMITS, theme()),
            &panes,
            &mut FakeAtlas::default(),
        );
    }

    #[test]
    fn panes_may_overlap_across_layers() {
        let panes = [
            pane(0, rect(0, 0, 2, 10), 0, PaneContent::Lines(&[])),
            pane(1, rect(1, 0, 2, 10), 1, PaneContent::Lines(&[])),
        ];
        build(
            &mut Scene::new(LIMITS, theme()),
            &panes,
            &mut FakeAtlas::default(),
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "share a PaneId")]
    fn panes_sharing_an_id_are_refused() {
        let panes = [
            pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&[])),
            pane(0, rect(1, 0, 1, 10), 0, PaneContent::Lines(&[])),
        ];
        build(
            &mut Scene::new(LIMITS, theme()),
            &panes,
            &mut FakeAtlas::default(),
        );
    }

    #[test]
    fn no_panes_draw_nothing() {
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &[], &mut FakeAtlas::default());
        assert!(scene.layers().is_empty());
    }

    #[test]
    fn lines_past_the_region_are_not_read() {
        let (one, two) = (line("one"), line("two"));
        let lines: [&[Span<'_>]; 2] = [&one, &two];
        let panes = [pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(&lines))];
        let mut scene = Scene::new(LIMITS, theme());
        let system = build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(system.shaped, ["one"]);
    }

    #[test]
    fn a_line_stops_at_its_regions_right_edge() {
        let text = line("abcdefgh");
        let text: [&[Span<'_>]; 1] = [&text];
        let panes = [pane(0, rect(0, 2, 1, 3), 0, PaneContent::Lines(&text))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let cells = quad_cells(&scene, 0..scene.quads().len() as u32);
        assert_eq!(cells, [(0, 2), (0, 3), (0, 4)]);
    }
}
