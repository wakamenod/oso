//! The shaping cache: rows of buffer text shaped through the text system
//! and placed on the cell grid, by logical line and start column (ADR 0040, ADR 0104).
//!
//! Must not depend on: the GPU or `text`, which turns rows into quads.
//!
//! - A row is shaped only for the columns asked for, so a 10 MB line costs
//!   one screen.
//! - A shaped row is reused without looking at the buffer while the
//!   buffer's revision holds. After a change, it is reused if what the
//!   shaper would be given for its columns is the same as last time, wherever
//!   that text now is in the buffer (ADR 0051). Rows are kept by their logical
//!   line and the column of it they start at, so scrolling reuses them, and so
//!   do rows wrapped above the view, which change no row's key. A row that
//!   moves to another line is shaped again.
//! - A view row that continues ends with the wrap mark `↩`, a piece of its own in
//!   [`Face::WrapMark`], so whether it continues is compared as its text is
//!   (ADR 0100).
//! - Control characters, invalid bytes and invisible characters are never
//!   shaped. Their escapes from the display model (`^M`, `\xFF`,
//!   `U+202E`) are shaped instead, as plain ASCII labels (security.md, T3),
//!   and invisible characters get a box, as do characters past a display
//!   cluster's limits (ADR 0054) and clusters cut past the budget of
//!   characters (ADR 0068).
//! - Text that is no buffer's comes as spans, through the same clusters. Its
//!   row is compared with what was shaped each frame (ADR 0061).
//! - A row is shaped in pieces where the face changes, and at each span, so that
//!   nothing forms across them: text cannot change how a label or another span
//!   reads. A cluster cut past the budget is a piece of its own. A row of one
//!   piece is one call to the shaper, which may split it by direction (ADR 0066).
//!   Short pieces are kept by their text, so a label or a name is shaped once
//!   (ADR 0068).
//! - A view with styles (ADR 0165) shapes each piece in its font style, read with the row and
//!   compared as its text is, and cuts pieces where the style changes; `looks` has the rules.
//! - An input method's preedit is spliced into the cursor's row, in a face of its
//!   own, so it is shaped apart from the text around it. That row is read and
//!   compared each frame while it has one, and the frame after (ADR 0069).
//! - A mark a view draws as an image (ADR 0231) is a piece of its own, read as its character
//!   and shaped as it, and placed as the mark over its cells: a fold's placeholder `▼`, and
//!   the marks at the bytes a view names ([`Sprites`]). A change of which shapes every row
//!   again.
//! - Box drawing and block elements, shaped as any text, are placed as shapes the size of their
//!   cell in every row, so that lines meet at any row height.
//! - A terminal's grid rows are kept by their index, and reused while their generation
//!   and their columns hold, without reading them (ADR 0120). The caller reads a row into
//!   [`RowInput`] when it changes.
//! - A scaled line's row (ADR 0246) is shaped by the scaled font's text system, placed in its
//!   wider cells, and its glyphs keyed as scaled; a row kept at the other scale is shaped again.
//! - A buffer's view row let go, past the rows kept near the view or when its window shows
//!   another buffer, goes to the [`Store`] behind every pane's cache, which keeps rows by their
//!   input, so text the screen has shown before is not shaped again (ADR 0274). A buffer that may
//!   hold secrets keeps out of it.

use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};

use oso_core::buffer::BufferId;
use oso_core::display_map::{DisplaySnapshot, Preedit};
use oso_core::syntax::Highlights;
use oso_platform::text::{ShapedGlyph, TextSystem};

use crate::grid::{Grapheme, PlacedGlyph, Placer};
use crate::pane::Sprites;
use crate::sprite::Sprite;

mod lines;
mod looks;
mod pieces;
mod read;
mod sprites;
mod store;

use looks::RowLooks;
use pieces::{KEPT_PIECE_BYTES, Pieces, shape_pieces};
use sprites::{SpriteRule, place_shapes, place_sprites};
use store::Input;
pub(crate) use store::Store;

/// The characters shaped per row, per column shaped. Real text has at most
/// three or so; past this budget, a cluster of several characters is shaped by
/// its first one, in a box, so that what is left out shows (ADR 0068). A row's
/// text then has at most this many characters per column plus one more, and
/// one cluster: hostile text costs a bounded amount per row, about 20 bytes per
/// column at worst. The display model bounds a cluster's length (ADR 0054).
pub(crate) const CHARS_PER_COLUMN: usize = 4;

/// One display row's shaped columns. No `Debug`: it holds buffer text
/// (ADR 0028).
#[derive(Default)]
pub(crate) struct ShapedRow {
    /// The columns shaped.
    columns: Range<usize>,
    /// The buffer revision the row was checked at. While it holds, the row
    /// is reused without looking at the buffer. A grid row's generation.
    revision: u64,
    /// Whether it was read with a preedit, which the revision says nothing of.
    spliced: bool,
    /// Whether it was shaped as a scaled line's (ADR 0246), by the scaled text system.
    scaled: bool,
    /// The column of its line where it draws the wrap mark, if it continues.
    mark: Option<usize>,
    /// The frame it was last drawn in, which keeps it from eviction.
    used: u64,
    /// Whether it came from another key, the one its place on the screen had: what it was
    /// checked against is another row's, so it is read and compared before it is used.
    moved: bool,
    /// The column of its line its columns count from: its first cluster's. The graphemes,
    /// glyphs and boxes count from there, so a row whose text moves along its line, as
    /// the rows after a character typed in a wrapped line do, compares equal (ADR 0104).
    pub(crate) base: usize,
    /// What the shaper and the placer were given. The glyphs depend on
    /// nothing else but the font, so the same input gives the same glyphs,
    /// and comparing the bytes leaves no false match that could show stale
    /// text. Nothing here or in the glyphs is a buffer offset, so a row
    /// stays valid wherever its text moves in the buffer.
    text: String,
    graphemes: Vec<Grapheme>,
    /// Where the text was cut into pieces shaped on their own. Empty for a row
    /// of one piece, which is one call to the shaper.
    breaks: Vec<u32>,
    /// Sorted by column, from [`ShapedRow::base`].
    pub(crate) glyphs: Vec<PlacedGlyph>,
    /// Boxed characters and cut clusters: their first column, from [`ShapedRow::base`],
    /// and cells.
    pub(crate) boxes: Vec<(usize, usize)>,
    /// The buffer's clusters: their first column, from [`ShapedRow::base`], and offset in the
    /// buffer at `revision`, for their highlights (ADR 0111). Read each time, and never
    /// compared, so text that moves in the buffer is not shaped again.
    pub(crate) clusters: Vec<(usize, usize)>,
    /// Its styles and underlines, if it has any: none but in a view of styles.
    looks: Option<Box<RowLooks>>,
    /// The graphemes drawn as marks, by index (ADR 0231). Compared, as the glyphs depend on
    /// them, so a row whose marks change with its text as it was is placed again.
    sprites: Vec<(usize, Sprite)>,
}

impl ShapedRow {
    /// Its graphemes, each with its column, cells and face, from [`ShapedRow::base`].
    pub(crate) fn graphemes(&self) -> &[Grapheme] {
        &self.graphemes
    }
}

/// What a grid row is read into for [`Rows::grid_row`]: its text, its display clusters, in
/// order from byte 0, where it is cut into pieces shaped on their own, and its boxes, each its
/// first column and cells.
pub(crate) struct RowInput<'a> {
    pub(crate) text: &'a mut String,
    pub(crate) graphemes: &'a mut Vec<Grapheme>,
    pub(crate) breaks: &'a mut Vec<u32>,
    pub(crate) boxes: &'a mut Vec<(usize, usize)>,
}

/// Shaped rows of one pane, by logical line and start column, or by row for text that
/// is no buffer's: the shaping cache. Each pane has its own, because [`Rows::begin`]
/// drops another buffer's rows.
#[derive(Default)]
pub(crate) struct Rows {
    buffer: Option<BufferId>,
    /// The terminal grid whose rows these are, if they are one's (ADR 0120).
    grid: Option<u64>,
    /// The revision of the buffer this frame shows.
    revision: u64,
    /// The fold revision of its display (ADR 0229), which its revision says nothing of.
    folds: u64,
    /// The conceal revision of its display (ADR 0244), which its revision says nothing of.
    conceals: u64,
    /// The hint revision of its display (ADR 0369), which its revision says nothing of.
    hints: u64,
    rows: HashMap<(usize, usize), ShapedRow>,
    /// The frame being drawn, counted at each [`Rows::begin`] and [`Rows::begin_lines`].
    frame: u64,
    /// The key each place on the screen had in the last frame, so that a row whose key moved,
    /// as the rows after an edit in a wrapped line do, is compared with what was there.
    slots: Vec<(usize, usize)>,
    /// The keys this frame draws, sorted: an entry one of them has is kept for it, and no
    /// other row takes it.
    drawn: Vec<(usize, usize)>,
    /// Scratch space for reading a row, its columns from `base`.
    base: usize,
    text: String,
    graphemes: Vec<Grapheme>,
    breaks: Vec<u32>,
    boxes: Vec<(usize, usize)>,
    clusters: Vec<(usize, usize)>,
    looks: RowLooks,
    /// Where the last box of a cut cluster ends, while it is the last box.
    cut_end: Option<usize>,
    glyphs: Vec<ShapedGlyph>,
    pieces: Pieces,
    placer: Placer,
    /// Rows shaped since the cache was created, for tests, logs and the frame's counts.
    shaped: u64,
    /// Rows drawn as they were shaped before, since the cache was created, for the frame's
    /// counts.
    reused: u64,
    /// Rows taken from the [`Store`] rather than shaped, since the cache was created, for the
    /// frame's counts.
    restored: u64,
    /// Whether the buffer whose rows these are may hold secrets: its rows then never go to the
    /// [`Store`], nor come from it.
    secret: bool,
    /// Whether a buffer's rows mark whitespace (ADR 0097).
    whitespace: bool,
    /// Whether a buffer's text is all bold (ADR 0354).
    bold: bool,
    /// Which marks a buffer's rows draw as images (ADR 0231).
    sprites: SpriteRule,
    /// The graphemes just read that draw as a mark, by index, in order.
    sprites_at: Vec<(usize, Sprite)>,
}

impl Rows {
    /// Forgets every row's shaping, for when the font changes.
    pub(crate) fn invalidate(&mut self) {
        self.rows.clear();
        self.pieces.clear();
    }

    /// Shapes every row again once the buffer's folds change (ADR 0229): a fold changes what
    /// a display line shows with no change of the buffer's revision. Called after
    /// [`Rows::begin`].
    pub(crate) fn set_folds(&mut self, fold_revision: u64) {
        if self.folds != fold_revision {
            self.folds = fold_revision;
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Reads every row again once what the buffer's display conceals changes (ADR 0244), and
    /// shapes again only those whose text to show changed: the cursor's lines when it moves
    /// from one line to another. Called after [`Rows::begin`].
    pub(crate) fn set_conceals(&mut self, conceal_revision: u64) {
        if self.conceals != conceal_revision {
            self.conceals = conceal_revision;
            self.read_again();
        }
    }

    /// As [`Rows::set_conceals`], once the display's inlay hints change (ADR 0369): a server's
    /// answer gives most lines the hints they had, and those are not shaped again.
    pub(crate) fn set_hints(&mut self, hint_revision: u64) {
        if self.hints != hint_revision {
            self.hints = hint_revision;
            self.read_again();
        }
    }

    /// Has each row read and compared before it is drawn again, whatever its revision says.
    fn read_again(&mut self) {
        for row in self.rows.values_mut() {
            row.moved = true;
        }
    }

    /// Marks whitespace in a buffer's rows, or not. A change shapes every row again, as the
    /// revision says nothing of it.
    pub(crate) fn set_whitespace(&mut self, whitespace: bool) {
        if self.whitespace != whitespace {
            self.whitespace = whitespace;
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Draws a buffer's text all bold, or not. A change shapes every row again, as the revision
    /// says nothing of it.
    pub(crate) fn set_bold(&mut self, bold: bool) {
        if self.bold != bold {
            self.bold = bold;
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Draws the marks `sprites` names as images. A change shapes every row again, as the
    /// revision says nothing of it.
    pub(crate) fn set_sprites(&mut self, sprites: &Sprites<'_>) {
        if self.sprites.set(sprites) {
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Starts a frame of `buffer` at `revision`, which may hold secrets if `secret`: another
    /// buffer's rows go to `store`, unless it may hold secrets, and kept pieces are dropped, and
    /// the pieces of another revision.
    pub(crate) fn begin_buffer(
        &mut self,
        (buffer, revision, secret): (BufferId, u64, bool),
        store: &mut Store,
    ) {
        self.frame += 1;
        let from_grid = self.grid.take().is_some();
        if self.buffer != Some(buffer) || from_grid {
            self.spill(store);
            self.rows.clear();
            self.pieces.clear();
            self.buffer = Some(buffer);
        } else if self.revision != revision {
            self.pieces.clear();
        }
        self.revision = revision;
        self.secret = secret;
    }

    /// Lets go of a buffer's rows and kept pieces, the rows to `store` unless it may hold
    /// secrets: for when the pane shows something else, or goes. Rows of anything else stay.
    pub(crate) fn spill(&mut self, store: &mut Store) {
        if self.buffer.take().is_none() {
            return;
        }
        if !self.secret {
            for (_, row) in self.rows.drain() {
                store.put(row);
            }
        }
        self.rows.clear();
        self.pieces.clear();
    }

    /// Starts a frame of text that is no buffer's. Rows left from a buffer are
    /// dropped, and so are these when a buffer comes back.
    pub(crate) fn begin_lines(&mut self) {
        self.frame += 1;
        if self.buffer.take().is_some() | self.grid.take().is_some() {
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Starts a frame of terminal grid `id` (ADR 0120). Rows of anything else are dropped,
    /// and so are these when anything else comes.
    pub(crate) fn begin_grid(&mut self, id: u64) {
        self.frame += 1;
        self.buffer = None;
        if self.grid != Some(id) {
            self.grid = Some(id);
            self.rows.clear();
            self.pieces.clear();
        }
    }

    /// Grid row `index` at `generation`, of its first `columns` cells. While the generation and
    /// the columns hold, the shaped row is reused and `read` is not called. Otherwise `read`
    /// fills what the shaper and the placer are given, with columns from the row's first, and
    /// the row is shaped unless that is as it was.
    pub(crate) fn grid_row(
        &mut self,
        index: usize,
        (generation, columns): (u64, usize),
        read: impl FnOnce(RowInput<'_>),
        system: &mut dyn TextSystem,
    ) -> &ShapedRow {
        let key = (index, 0);
        let unchanged = self
            .rows
            .get(&key)
            .is_some_and(|shaped| shaped.revision == generation && shaped.columns == (0..columns));
        if unchanged {
            self.reused += 1;
        } else {
            self.clear_scratch();
            self.base = 0;
            read(RowInput {
                text: &mut self.text,
                graphemes: &mut self.graphemes,
                breaks: &mut self.breaks,
                boxes: &mut self.boxes,
            });
            self.revision = generation;
            self.keep(key, 0..columns, (system, false), (false, None));
        }
        let frame = self.frame;
        let shaped = self.rows.entry(key).or_default();
        shaped.used = frame;
        shaped
    }

    /// Drops cached rows once there are many more of them than the `shown` rows: those whose
    /// line is outside `near`, a screen either side of the view, as rows were kept before they
    /// were keyed by line, and if that is not enough, all this frame did not draw, as a long
    /// wrapped line's rows are all of one line. The kept pieces go with them. A buffer's rows go
    /// to `store`, if given, unless it may hold secrets.
    pub(crate) fn evict(
        &mut self,
        shown: usize,
        near: RangeInclusive<usize>,
        mut store: Option<&mut Store>,
    ) {
        // Three screens, twice over: so a page or two each way and a jump back stay shaped.
        let limit = 6 * shown + 64;
        if self.rows.len() > limit {
            if self.buffer.is_none() || self.secret {
                store = None;
            }
            let frame = self.frame;
            let mut put = |row| {
                if let Some(store) = store.as_deref_mut() {
                    store.put(row);
                }
            };
            let far = self
                .rows
                .extract_if(|key, row| row.used != frame && !near.contains(&key.0));
            far.for_each(|(_, row)| put(row));
            if self.rows.len() > limit {
                let undrawn = self.rows.extract_if(|_, row| row.used != frame);
                undrawn.for_each(|(_, row)| put(row));
            }
            self.pieces.clear();
        }
    }

    /// Rows shaped so far.
    pub(crate) fn shaped_count(&self) -> u64 {
        self.shaped
    }

    /// Rows drawn so far as they were shaped before, with no call to the shaper.
    pub(crate) fn reused_count(&self) -> u64 {
        self.reused
    }

    /// Rows taken from the [`Store`] so far, with no call to the shaper.
    pub(crate) fn restored_count(&self) -> u64 {
        self.restored
    }

    /// The shaped `columns` of logical line `line`, the clusters that start in them, and
    /// the wrap mark at column `mark` of the line if the row continues, shaping them if the
    /// cache has none for the text there now. A row is kept by its line and the first of
    /// `columns`, and while the revision holds, it is reused if its columns and its mark are
    /// as they were. A row with no entry takes the one its place on the screen, `slot`, had
    /// in the last frame, and is compared with it. A `preedit` goes in at its column, and its
    /// text is in the styles `styles` gives it, if its view has any. `system` shapes it, a
    /// scaled line's if `scaled` (ADR 0246); a row kept at the other scale is shaped again. A row
    /// to shape is taken from `store` if it has one of the same input, unless the buffer may hold
    /// secrets.
    pub(crate) fn view_row_in(
        &mut self,
        display: &DisplaySnapshot,
        (line, columns): (usize, Range<usize>),
        (mark, slot): (Option<usize>, Option<usize>),
        (preedit, styles): (Option<(usize, &Preedit)>, Option<&Highlights>),
        (system, scaled): (&mut dyn TextSystem, bool),
        store: &mut Store,
    ) -> &ShapedRow {
        let key = (line, columns.start);
        if let Some(slot) = slot {
            self.take_slot(slot, key);
        }
        let revision = self.revision;
        let unchanged = preedit.is_none()
            && self.rows.get(&key).is_some_and(|shaped| {
                shaped.revision == revision
                    && shaped.columns == columns
                    && shaped.mark == mark
                    && shaped.scaled == scaled
                    && !shaped.spliced
                    && !shaped.moved
                    && looks::same(styles, &shaped.clusters, shaped.looks.as_deref())
            });
        if unchanged {
            self.reused += 1;
            let shaped = self.rows.get_mut(&key).expect("just found");
            shaped.used = self.frame;
            return shaped;
        }
        self.read(display, line, &columns, preedit);
        if let Some(column) = mark {
            self.push_mark(column);
        }
        // A row with a preedit, which no view of styles has, stays regular but in a bold view.
        if self.bold {
            self.put_bold();
        } else {
            self.put_looks(styles.filter(|_| preedit.is_none()));
        }
        let store = (!self.secret).then_some(store);
        let shaped = self.keep(key, columns, (system, scaled), (false, store));
        shaped.spliced = preedit.is_some();
        shaped.mark = mark;
        shaped
    }

    /// Notes the keys this frame draws, before it draws them, so that a row takes the entry of
    /// its place only when no row of this frame has that entry's key. A scroll then keeps the
    /// entries of the rows still on the screen, and shapes only the rows new to it.
    pub(crate) fn will_draw(&mut self, keys: impl IntoIterator<Item = (usize, usize)>) {
        self.drawn.clear();
        self.drawn.extend(keys);
        self.drawn.sort_unstable();
    }

    /// Gives `key` the entry place `slot` had in the last frame, if it has none of its own,
    /// that one is of the same logical line, as a row that moved along its line after an edit
    /// is, and no row of this frame has its key; and notes that `slot` has `key` now. A row
    /// of another line takes no entry, so a page scrolled away stays shaped for coming back.
    fn take_slot(&mut self, slot: usize, key: (usize, usize)) {
        if self.slots.len() <= slot {
            self.slots.resize(slot + 1, (usize::MAX, usize::MAX));
        }
        let old = std::mem::replace(&mut self.slots[slot], key);
        let frame = self.frame;
        if old != key
            && old.0 == key.0
            && !self.rows.contains_key(&key)
            && self.drawn.binary_search(&old).is_err()
            && self.rows.get(&old).is_some_and(|row| row.used != frame)
            && let Some(mut row) = self.rows.remove(&old)
        {
            row.moved = true;
            self.rows.insert(key, row);
        }
    }

    /// Makes what was just read the shaped `row`, shaping it unless the cache
    /// already has the same input. A short line of one piece, such as a line number, is a
    /// piece kept by its text too, so a scroll that moves numbers to other rows shapes only
    /// the new one, and a number that changes face shapes nothing (ADR 0105). A scaled line's
    /// row is shaped by `system`, the scaled one, and placed in its cells (ADR 0246). A row to
    /// shape is taken from `store`, if given and it has one of the same input (ADR 0274).
    fn keep(
        &mut self,
        key: (usize, usize),
        columns: Range<usize>,
        (system, scaled): (&mut dyn TextSystem, bool),
        (line, store): (bool, Option<&mut Store>),
    ) -> &mut ShapedRow {
        let kept_whole = line && self.text.len() <= KEPT_PIECE_BYTES;
        if self.breaks.len() == 1 && !kept_whole {
            self.breaks.clear();
        }
        let revision = self.revision;
        let input = Input {
            text: &self.text,
            graphemes: &self.graphemes,
            breaks: &self.breaks,
            styles: &self.looks.styles,
            sprites: &self.sprites_at,
            scaled,
        };
        let shaped = self.rows.entry(key).or_default();
        let restored = (shaped.input() != input)
            .then(|| store.and_then(|store| store.take(input)))
            .flatten();
        if let Some(row) = restored {
            self.restored += 1;
            *shaped = row;
        } else if shaped.input() != input {
            self.shaped += 1;
            shape_pieces(
                (&mut *system, scaled),
                &self.text,
                (&self.breaks, &self.looks.styles),
                &mut self.pieces,
                &mut self.glyphs,
            );
            self.placer.place(
                (&self.graphemes, &self.looks.styles),
                &self.glyphs,
                system.metrics().width,
                &mut shaped.glyphs,
            );
            place_shapes(&self.text, &self.graphemes, &mut shaped.glyphs);
            place_sprites(
                &self.text,
                &self.graphemes,
                &self.sprites_at,
                &mut shaped.glyphs,
            );
            if scaled {
                shaped
                    .glyphs
                    .iter_mut()
                    .for_each(|g| g.key = g.key.scaled());
            }
            shaped.scaled = scaled;
            shaped.text.clone_from(&self.text);
            shaped.graphemes.clone_from(&self.graphemes);
            shaped.breaks.clone_from(&self.breaks);
            shaped.sprites.clone_from(&self.sprites_at);
        } else {
            self.reused += 1;
        }
        shaped.boxes.clone_from(&self.boxes);
        shaped.clusters.clone_from(&self.clusters);
        shaped.keep_looks(&self.looks);
        shaped.columns = columns;
        shaped.revision = revision;
        shaped.base = self.base;
        shaped.used = self.frame;
        shaped.moved = false;
        shaped
    }
}

#[cfg(test)]
impl Rows {
    /// Starts a frame of `buffer` at `revision`, which holds no secrets, with no store, for tests.
    pub(crate) fn begin(&mut self, buffer: BufferId, revision: u64) {
        self.begin_buffer((buffer, revision, false), &mut Store::default());
    }

    /// How many rows are cached, for tests.
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// The shaped `columns` of logical line `line`, with no wrap mark.
    pub(crate) fn row(
        &mut self,
        display: &DisplaySnapshot,
        line: usize,
        columns: Range<usize>,
        preedit: Option<(usize, &Preedit)>,
        system: &mut dyn TextSystem,
    ) -> &ShapedRow {
        self.view_row(
            display,
            (line, columns),
            (None, None),
            (preedit, None),
            (system, false),
        )
    }

    /// [`Rows::view_row_in`] with no store, for tests.
    pub(crate) fn view_row(
        &mut self,
        display: &DisplaySnapshot,
        line: (usize, Range<usize>),
        place: (Option<usize>, Option<usize>),
        look: (Option<(usize, &Preedit)>, Option<&Highlights>),
        shaper: (&mut dyn TextSystem, bool),
    ) -> &ShapedRow {
        self.view_row_in(display, line, place, look, shaper, &mut Store::default())
    }
}

#[cfg(test)]
mod scaled_tests;
#[cfg(test)]
mod store_tests;

#[cfg(test)]
pub(crate) mod tests {
    use super::read::visible_part;
    use super::*;
    use crate::pane::{Face, Span};
    use crate::sprite::{CellShape, GlyphRef, Icon};
    use oso_core::buffer::Buffer;
    use oso_core::display_map::{DisplayMap, MAX_CLUSTER_BYTES, TabWidth, text_clusters};
    use oso_core::rope::Rope;
    use oso_core::sum_tree::Bias;
    use oso_platform::text::{CellMetrics, FontId, FontStyle, GlyphBitmap, GlyphId, GlyphKey};
    use proptest::strategy::Strategy as _;

    /// A text system with one glyph per character, one cell wide, that
    /// records what it shaped. The glyph is the character and its font the style, so stale
    /// text shows in the glyphs.
    #[derive(Default)]
    pub(crate) struct Recorder {
        pub(crate) shaped: Vec<String>,
        /// The style of each, beside it.
        pub(crate) styles: Vec<FontStyle>,
    }

    impl TextSystem for Recorder {
        fn metrics(&self) -> CellMetrics {
            CellMetrics {
                width: 10.0,
                height: 20.0,
                ascent: 16.0,
                descent: 4.0,
                above: 0.0,
                below: 0.0,
            }
        }

        fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
            self.shaped.push(text.to_owned());
            self.styles.push(style);
            out.clear();
            for (i, (byte, c)) in text.char_indices().enumerate() {
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(style as u16),
                        glyph: GlyphId(c as u16),
                    },
                    cluster: byte as u32,
                    x: i as f32 * 10.0,
                    y: 0.0,
                    advance: 10.0,
                });
            }
        }

        fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
            None
        }
    }

    #[test]
    fn escapes_are_shaped_as_labels_never_as_raw_characters() {
        let buffer = Buffer::from_bytes("t", b"a\xe2\x80\xaeb\r\x07\xff\tc");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(system.shaped, ["a", "U+202E", "b", "^M^G\\xFF", " c"]);
        assert_eq!(shaped.boxes, [(1, 6)]);
        let faces: Vec<_> = shaped.glyphs.iter().map(|g| (g.column, g.face)).collect();
        assert_eq!(faces[0], (0, Face::Text));
        assert_eq!(faces[1], (1, Face::Boxed));
        assert_eq!(faces[7], (7, Face::Text));
        assert_eq!(faces[8], (8, Face::Escape));
        assert_eq!(faces[12], (12, Face::Escape), "the invalid byte");
        assert_eq!(faces[16], (16, Face::Text), "the tab");
        assert_eq!(faces[17], (24, Face::Text), "after the tab stop");
    }

    /// A fold's placeholder is drawn in its own face, after the text before it and before
    /// the text after it, and a change of folds shapes the row again (ADR 0229).
    #[test]
    fn a_folds_placeholder_is_drawn_in_its_face_and_a_fold_change_reshapes() {
        let rope = Rope::from("* A\nbody\nmore\n");
        let mut map = DisplayMap::new(&rope, TabWidth::default());
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let id = buffer_id();
        rows.begin(id, 1);
        rows.set_folds(map.snapshot().fold_revision());
        rows.row(&map.snapshot(), 0, 0..128, None, &mut system);
        assert!(map.fold(3..11, " ▼"));
        let display = map.snapshot();
        rows.begin(id, 1);
        rows.set_folds(display.fold_revision());
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        let faces: Vec<_> = shaped.glyphs.iter().map(|g| (g.column, g.face)).collect();
        assert_eq!(
            faces,
            [
                (0, Face::Text),
                (1, Face::Text),
                (2, Face::Text),
                (3, Face::FoldPlaceholder),
                (4, Face::FoldPlaceholder),
                (5, Face::Text),
                (6, Face::Text),
            ]
        );
    }

    /// An Org buffer's stars and bullets are shaped as their glyphs in their cells, and a
    /// heading's level bullet takes its title's face, the offset after its stars (ADR 0240).
    #[test]
    fn org_glyphs_are_shaped_in_their_cells_and_a_level_bullet_is_faced_as_its_title() {
        use oso_core::buffer::Mode;
        let mut buffer = Buffer::from_text("n.org", "*** Three\n  - item\n");
        assert!(buffer.set_mode(Mode::Org));
        let mut editor = oso_core::editor::Editor::with_buffer(buffer);
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        let id = editor.window().buffer();
        assert_eq!(editor.set_org_modern(id, true), Ok(()));
        let display = editor.buffer(id).unwrap().display();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        assert_eq!(system.shaped.concat(), "  ◈ Three");
        let faced: Vec<usize> = shaped.clusters.iter().map(|&(_, at)| at).take(4).collect();
        assert_eq!(
            faced,
            [0, 1, 3, 3],
            "the bullet faced as the space after it"
        );
        system.shaped.clear();
        rows.row(&display, 1, 0..128, None, &mut system);
        assert_eq!(system.shaped.concat(), "  ◦ item");
    }

    /// Each glyph's column, and its mark if it is one.
    fn sprites_of(row: &ShapedRow) -> Vec<(usize, Option<Sprite>)> {
        (row.glyphs.iter())
            .map(|g| (g.column, g.key.sprite().map(|(sprite, _)| sprite)))
            .collect()
    }

    /// What draws the marks at `marks`, and placeholders, as images.
    fn at(marks: &[usize]) -> Sprites<'_> {
        Sprites {
            placeholders: true,
            marks,
            boxes: &[],
            ..Sprites::default()
        }
    }

    /// A mark followed by a plain space has room for that cell too, and takes only its own; one
    /// followed by anything else, or ending its row, has room for its own (ADR 0231).
    #[test]
    fn a_mark_before_a_plain_space_has_room_for_it_and_keeps_its_own_cell() {
        let text = "◆ a\n◆a\nx ◆\n◆\u{3000}a\n";
        let buffer = Buffer::from_text("t", text);
        let named: Vec<usize> = text.match_indices('◆').map(|(at, _)| at).collect();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.set_sprites(&at(&named));
        let display = buffer.display();
        let mut room = |line| {
            let shaped = rows.row(&display, line, 0..128, None, &mut system);
            let glyphs: Vec<_> = shaped
                .glyphs
                .iter()
                .map(|g| (g.key, g.column, g.cells))
                .collect();
            glyphs
        };
        let spilled = room(0);
        assert_eq!(spilled[0], (GlyphRef::Sprite(Sprite::Review, 2), 0, 1));
        // The character after the space keeps its glyph and its cell.
        assert!(
            matches!(spilled.last(), Some(&(GlyphRef::Font(_), 2, 1))),
            "{spilled:?}"
        );
        assert_eq!(room(1)[0], (GlyphRef::Sprite(Sprite::Review, 1), 0, 1));
        let last = room(2);
        assert_eq!(
            last.last(),
            Some(&(GlyphRef::Sprite(Sprite::Review, 1), 2, 1))
        );
        // A wide space is no plain one.
        assert_eq!(room(3)[0], (GlyphRef::Sprite(Sprite::Review, 1), 0, 1));
        // A fold's chevron keeps its cell before a space.
        let text = "▸ a\n";
        let buffer = Buffer::from_text("t", text);
        let mut rows = Rows::default();
        rows.set_sprites(&at(&[0]));
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(
            shaped.glyphs[0].key,
            GlyphRef::Sprite(Sprite::FoldClosed, 1)
        );
    }

    /// An option's box the view names draws as its box, `●` and `○` too, larger into the space
    /// after it; a box character it does not name stays text, and a mark it names keeps its
    /// own sprite (ADR 0310, as amended).
    #[test]
    fn a_named_box_draws_as_its_box_and_a_named_mark_as_its_mark() {
        let text = "› ● 1 a\n  ○ 2 b\n  ☑ 1 c\n  ☐ 2 ●\n● x\n";
        let buffer = Buffer::from_text("t", text);
        let boxes: Vec<usize> = (text.split_inclusive('\n'))
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len();
                Some(start + line.char_indices().nth(2).unwrap().0)
            })
            .take(4)
            .collect();
        let done = text.rfind("● x").unwrap();
        let sprites = Sprites {
            placeholders: false,
            marks: &[done],
            boxes: &boxes,
            ..Sprites::default()
        };
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.set_sprites(&sprites);
        let display = buffer.display();
        let mut first = |line| -> Vec<(usize, Option<Sprite>)> {
            let shaped = rows.row(&display, line, 0..128, None, &mut system);
            sprites_of(shaped)
                .into_iter()
                .filter(|(_, s)| s.is_some())
                .collect()
        };
        assert_eq!(first(0), [(2, Some(Sprite::Picked))]);
        assert_eq!(first(1), [(2, Some(Sprite::Unpicked))]);
        assert_eq!(first(2), [(2, Some(Sprite::Checked))]);
        // The label's `●` is not a box.
        assert_eq!(first(3), [(2, Some(Sprite::Unchecked))]);
        assert_eq!(first(4), [(0, Some(Sprite::Done))]);
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        let picked = shaped
            .glyphs
            .iter()
            .find(|g| g.key.sprite().is_some())
            .unwrap();
        assert_eq!(picked.key, GlyphRef::Sprite(Sprite::Picked, 2));
    }

    #[test]
    fn a_named_mark_draws_as_a_sprite_and_the_same_character_elsewhere_stays_text() {
        let text = " │ ◆ name ◆\n▸ ⠙ x\nname ●\n";
        let buffer = Buffer::from_text("t", text);
        let review = text.find('◆').unwrap();
        let fold = text.find('▸').unwrap();
        let done = text.find('●').unwrap();
        let named = [review, fold, done];
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.set_sprites(&at(&named));
        let display = buffer.display();
        let marks = |rows: &mut Rows, system: &mut Recorder, line, columns| {
            let shaped = rows.row(&display, line, columns, None, system);
            (sprites_of(shaped).into_iter())
                .filter_map(|(column, sprite)| sprite.map(|sprite| (column, sprite)))
                .collect::<Vec<_>>()
        };
        // The mark named; not the same character later in the row.
        assert_eq!(
            marks(&mut rows, &mut system, 0, 0..128),
            [(3, Sprite::Review)]
        );
        // The fold's mark, and not the spinner's frame after it, which is not named.
        assert_eq!(
            marks(&mut rows, &mut system, 1, 0..128),
            [(0, Sprite::FoldClosed)]
        );
        // A mark at a row's right edge as well as its start.
        assert_eq!(
            marks(&mut rows, &mut system, 2, 0..128),
            [(5, Sprite::Done)]
        );
        // A row that starts past the line's first column finds its marks too, at columns
        // counted from the row's start.
        assert_eq!(
            marks(&mut rows, &mut system, 0, 3..128),
            [(0, Sprite::Review)]
        );
        // The mark is one glyph over its cell, and the text is still the character.
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        assert_eq!(shaped.text, " │ ◆ name ◆");
        assert_eq!(
            sprites_of(shaped)
                .iter()
                .filter(|(column, _)| *column == 3)
                .count(),
            1
        );
    }

    /// An icon's character that oso did not place, in a file's text or first in a file's name,
    /// stays text (ADR 0355): some fonts have pictures of their own there.
    #[test]
    fn an_icons_character_that_no_producer_placed_stays_text() {
        let icon = Icon::Folder;
        assert_eq!(icon.text(), "\u{e000}");
        let buffer = Buffer::from_text("t", "\u{e000} ◆ \u{e000}\n");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        // Another mark of the row is named, so the view does draw images.
        rows.set_sprites(&at(&["\u{e000} ".len()]));
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        let drawn: Vec<_> = (sprites_of(shaped).into_iter())
            .filter(|(_, sprite)| sprite.is_some())
            .collect();
        assert_eq!(drawn, [(2, Some(Sprite::Review))]);
        assert_eq!(shaped.text, "\u{e000} ◆ \u{e000}");

        // A list's row: its own icon, and a name that begins with the same character.
        let spans = [icon.text(), "  ", "\u{e000}a.rs"].map(|text| Span {
            text,
            face: Face::Float,
        });
        let mut rows = Rows::default();
        rows.begin_lines();
        let shaped = rows.line(0, (&spans, &[(0, 0)]), 20, &mut system);
        let drawn: Vec<_> = (sprites_of(shaped).into_iter())
            .filter(|(_, sprite)| sprite.is_some())
            .collect();
        assert_eq!(drawn, [(0, Some(Sprite::Icon(icon)))]);
    }

    /// Box drawing and block elements draw as shapes of their cells in a buffer's rows and in
    /// rows that are no buffer's; with a mark on one, it keeps its font's glyphs.
    #[test]
    fn box_characters_draw_as_shapes_of_their_cells() {
        let cell = |c| GlyphRef::Cell(CellShape::of(c).unwrap());
        let text = "│a█ ─\u{301}日╴\n";
        let buffer = Buffer::from_text("t", text);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        let shapes: Vec<_> = (shaped.glyphs.iter())
            .filter(|glyph| matches!(glyph.key, GlyphRef::Cell(_)))
            .map(|glyph| (glyph.key, glyph.column, glyph.cells, glyph.offset))
            .collect();
        let at = |c, column| (cell(c), column, 1, [0.0, 0.0]);
        assert_eq!(shapes, [at('│', 0), at('█', 2), at('╴', 7)]);
        assert_eq!(shaped.text, "│a█ ─\u{301}日╴");

        let mut rows = Rows::default();
        let spans = [Span {
            text: "┌┐",
            face: Face::Float,
        }];
        rows.begin_lines();
        let shaped = rows.line(0, (&spans, &[]), 8, &mut system);
        let keys: Vec<_> = shaped.glyphs.iter().map(|glyph| glyph.key).collect();
        assert_eq!(keys, [cell('┌'), cell('┐')]);
    }

    #[test]
    fn a_spinners_frame_draws_as_its_frame() {
        let buffer = Buffer::from_text("t", "  ⠹ working\n");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.set_sprites(&at(&[2]));
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(sprites_of(shaped)[2], (2, Some(Sprite::Spinner(2))));
    }

    #[test]
    fn a_placeholders_triangle_draws_as_a_sprite_only_when_asked() {
        let rope = Rope::from("* A\nbody\nmore\n");
        let mut map = DisplayMap::new(&rope, TabWidth::default());
        assert!(map.fold(3..11, " ▼"));
        let display = map.snapshot();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin(buffer_id(), 1);
        rows.set_folds(display.fold_revision());
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        assert!(
            sprites_of(shaped)
                .iter()
                .all(|(_, sprite)| sprite.is_none())
        );
        rows.set_sprites(&at(&[]));
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        let marks: Vec<_> = sprites_of(shaped)
            .into_iter()
            .filter(|(_, sprite)| sprite.is_some())
            .collect();
        assert_eq!(marks, [(4, Some(Sprite::Placeholder))]);
        // The mark keeps the placeholder's face.
        assert_eq!(shaped.glyphs[4].face, Face::FoldPlaceholder);
    }

    #[test]
    fn a_change_of_which_marks_are_sprites_shapes_again_and_none_does_not() {
        let buffer = Buffer::from_text("t", "◆ a\n");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let id = buffer_id();
        let display = buffer.display();
        let mut draw = |rows: &mut Rows, sprites: &Sprites<'_>| {
            rows.begin(id, 1);
            rows.set_sprites(sprites);
            let shaped = rows.row(&display, 0, 0..128, None, &mut system);
            sprites_of(shaped)[0].1
        };
        assert_eq!(draw(&mut rows, &Sprites::default()), None);
        let before = rows.shaped_count();
        assert_eq!(draw(&mut rows, &Sprites::default()), None);
        assert_eq!(rows.shaped_count(), before);
        assert_eq!(draw(&mut rows, &at(&[0])), Some(Sprite::Review));
        assert_eq!(rows.shaped_count(), before + 1);
        assert_eq!(draw(&mut rows, &at(&[0])), Some(Sprite::Review));
        assert_eq!(rows.shaped_count(), before + 1);
        assert_eq!(draw(&mut rows, &Sprites::default()), None);
    }

    /// A span `marks` names draws its first character as an image, if it is a mark, in the
    /// span's face; the same character elsewhere stays text, and a mark followed by a plain
    /// space has room for it (ADR 0231).
    #[test]
    fn a_named_spans_mark_draws_as_a_sprite_and_the_same_character_elsewhere_stays_text() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [
            Span {
                text: "⚠ 2  ",
                face: Face::SessionAlert,
            },
            Span {
                text: "● ⚠",
                face: Face::Text,
            },
            Span {
                text: "⠹ x",
                face: Face::SessionWorking,
            },
            Span {
                text: "ab",
                face: Face::SessionDone,
            },
        ];
        // The first span, the spinner's frame and a span with no mark are named; the second is
        // not.
        let marks = [(0, 0), (0, 2), (0, 3)];
        rows.begin_lines();
        let shaped = rows.line(0, (&spans, &marks), 128, &mut system);
        let drawn: Vec<_> = shaped
            .glyphs
            .iter()
            .filter_map(|glyph| {
                let (sprite, room) = glyph.key.sprite()?;
                Some((glyph.column, sprite, room, glyph.face))
            })
            .collect();
        assert_eq!(
            drawn,
            [
                (0, Sprite::Alert, 2, Face::SessionAlert),
                (8, Sprite::Spinner(2), 2, Face::SessionWorking),
            ]
        );
        // The text is the characters still.
        assert_eq!(shaped.text, "⚠ 2  ● ⚠⠹ xab");
    }

    /// A row of spans whose marks change, its text as it was, is placed again; one whose marks
    /// hold is not shaped again.
    #[test]
    fn a_change_of_a_rows_marks_places_it_again_and_none_does_not() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [Span {
            text: "◆ a",
            face: Face::SessionReview,
        }];
        let mut first = |rows: &mut Rows, marks: &[(usize, usize)]| {
            rows.begin_lines();
            let shaped = rows.line(0, (&spans, marks), 128, &mut system);
            sprites_of(shaped)[0].1
        };
        assert_eq!(first(&mut rows, &[]), None);
        let before = rows.shaped_count();
        assert_eq!(first(&mut rows, &[(0, 0)]), Some(Sprite::Review));
        assert_eq!(rows.shaped_count(), before + 1);
        assert_eq!(first(&mut rows, &[(0, 0)]), Some(Sprite::Review));
        assert_eq!(rows.shaped_count(), before + 1);
        assert_eq!(first(&mut rows, &[]), None);
        assert_eq!(rows.shaped_count(), before + 2);
    }

    #[test]
    fn a_change_of_conceals_reads_every_row_again_and_shapes_only_one_that_changed() {
        use oso_core::buffer::Mode;
        use oso_core::editor::Editor;
        let mut buffer = Buffer::from_text("t.org", "C d\nA *b*\n");
        assert!(buffer.set_mode(Mode::Org));
        let mut editor = Editor::with_buffer(buffer);
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        let id = editor.current().0.buffer();
        editor.org_opened(id);
        let typed = editor.buffer(id).unwrap().display();
        // The cursor's line, the first, shows as typed.
        assert_eq!(editor.org_toggle_emphasis_markers(), Ok(true));
        let concealed = editor.buffer(id).unwrap().display();
        assert_ne!(typed.conceal_revision(), concealed.conceal_revision());
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let mut draw = |rows: &mut Rows, display: &DisplaySnapshot| {
            rows.begin(buffer_id(), 1);
            rows.set_conceals(display.conceal_revision());
            let first = rows.row(display, 0, 0..128, None, &mut system).text.clone();
            let second = rows.row(display, 1, 0..128, None, &mut system).text.clone();
            (first, second)
        };
        assert_eq!(draw(&mut rows, &typed).1, "A *b*");
        let before = rows.shaped_count();
        assert_eq!(
            draw(&mut rows, &concealed),
            ("C d".to_owned(), "A b".to_owned())
        );
        assert_eq!(rows.shaped_count(), before + 1);
    }

    #[test]
    fn a_change_of_hints_reads_every_row_again_and_shapes_only_one_that_changed() {
        use oso_core::display_map::Hint;
        use oso_core::editor::Editor;
        let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", "let a;\nlet b;\n"));
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        let id = editor.current().0.buffer();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let mut draw = |rows: &mut Rows, editor: &Editor| {
            let display = editor.buffer(id).unwrap().drawn();
            rows.begin(buffer_id(), 1);
            rows.set_hints(display.hint_revision());
            [0, 1].map(|row| (rows.row(&display, row, 0..128, None, &mut system).text).clone())
        };
        let hint = |offset, text: &str| Hint {
            offset,
            text: text.into(),
        };
        assert_eq!(draw(&mut rows, &editor), ["let a;", "let b;"]);
        let before = rows.shaped_count();
        assert!(editor.set_hints(id, 0..2, &[hint(12, ": u8")]));
        assert_eq!(draw(&mut rows, &editor), ["let a;", "let b: u8;"]);
        assert_eq!(
            rows.shaped_count(),
            before + 1,
            "the other line is as it was"
        );
        assert!(editor.set_hints(id, 0..2, &[hint(5, ": u8"), hint(12, ": u8")]));
        assert_eq!(draw(&mut rows, &editor), ["let a: u8;", "let b: u8;"]);
        assert_eq!(rows.shaped_count(), before + 2);
        assert!(editor.set_hints(id, 0..2, &[]));
        assert_eq!(draw(&mut rows, &editor), ["let a;", "let b;"]);
    }

    #[test]
    fn each_invisible_character_gets_its_own_box() {
        let buffer = Buffer::from_text("t", "\u{202e}\u{202e}a\u{200b}");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(shaped.boxes, [(0, 6), (6, 6), (13, 6)]);
    }

    #[test]
    fn rows_are_cached_by_line_and_start_column_and_reshaped_when_their_text_changes() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let buffer = Buffer::from_text("t", "one\ntwo\nthree");
        let display = buffer.display();
        let id = oso_core::editor::Editor::default().window().buffer();
        rows.begin(id, 1);
        rows.row(&display, 0, 0..128, None, &mut system);
        rows.row(&display, 1, 0..128, None, &mut system);
        rows.row(&display, 0, 0..128, None, &mut system);
        assert_eq!(rows.shaped_count(), 2, "row 0 came from the cache");
        rows.row(&display, 2, 0..128, None, &mut system);
        // More text on row 2, as while loading, reshapes only row 2.
        rows.begin(id, 2);
        let longer = Buffer::from_text("t", "one\ntwo\nthree four");
        rows.row(&longer.display(), 2, 0..128, None, &mut system);
        rows.row(&longer.display(), 1, 0..128, None, &mut system);
        assert_eq!(rows.shaped_count(), 4);
        assert_eq!(system.shaped.last().unwrap(), "three four");
        // Other columns are another row, here with nothing in them to shape.
        let empty = rows.row(&longer.display(), 1, 64..192, None, &mut system);
        assert!(empty.glyphs.is_empty());
        assert_eq!(rows.shaped_count(), 4);
        // A row that continues ends with the wrap mark, a piece of its own.
        rows.view_row(
            &display,
            (2, 0..3),
            (Some(3), None),
            (None, None),
            (&mut system, false),
        );
        assert_eq!(
            system.shaped[system.shaped.len() - 2..],
            ["thr", "\u{21a9}"]
        );
        let shaped = rows.shaped_count();
        rows.view_row(
            &display,
            (2, 0..3),
            (Some(3), None),
            (None, None),
            (&mut system, false),
        );
        assert_eq!(rows.shaped_count(), shaped, "from the cache");
        rows.view_row(
            &display,
            (2, 0..3),
            (None, None),
            (None, None),
            (&mut system, false),
        );
        assert_eq!(
            rows.shaped_count(),
            shaped + 1,
            "the same row without its mark"
        );
    }

    /// The characters of `lines` drawn as screen rows `0..`, each in its place, at `revision`.
    fn draw_in_places(
        rows: &mut Rows,
        display: &DisplaySnapshot,
        lines: Range<usize>,
        revision: u64,
    ) -> Vec<String> {
        let mut system = Recorder::default();
        rows.begin(buffer_id(), revision);
        rows.will_draw(lines.clone().map(|line| (line, 0)));
        lines
            .enumerate()
            .map(|(place, line)| {
                let row = rows.view_row(
                    display,
                    (line, 0..128),
                    (None, Some(place)),
                    (None, None),
                    (&mut system, false),
                );
                shown(row).into_iter().map(|(c, _)| c).collect()
            })
            .collect()
    }

    #[test]
    fn a_row_that_takes_its_places_entry_is_read_again_before_it_is_drawn() {
        let buffer = Buffer::from_text("t", "a\nb\nc\nd\ne\nf\ng");
        let display = buffer.display();
        let mut rows = Rows::default();
        assert_eq!(
            draw_in_places(&mut rows, &display, 1..4, 1),
            ["b", "c", "d"]
        );
        // Up a row at the same revision, as a scroll is: each place had another line.
        assert_eq!(
            draw_in_places(&mut rows, &display, 0..3, 1),
            ["a", "b", "c"]
        );
        // A page down.
        assert_eq!(
            draw_in_places(&mut rows, &display, 3..6, 1),
            ["d", "e", "f"]
        );
        assert_eq!(
            draw_in_places(&mut rows, &display, 3..6, 1),
            ["d", "e", "f"]
        );
    }

    #[test]
    fn an_entry_taken_along_its_line_is_read_again_before_it_is_drawn() {
        let buffer = Buffer::from_text("t", "abcdefghijklmnopqrst");
        let display = buffer.display();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let mut draw = |rows: &mut Rows, columns: Range<usize>| -> String {
            rows.begin(buffer_id(), 1);
            rows.will_draw([(0, columns.start)]);
            let row = rows.view_row(
                &display,
                (0, columns),
                (None, Some(0)),
                (None, None),
                (&mut system, false),
            );
            shown(row).into_iter().map(|(c, _)| c).collect()
        };
        assert_eq!(draw(&mut rows, 0..10), "abcdefghij");
        // At the same revision, the place's row starts further along the line, and takes
        // the entry it had.
        assert_eq!(draw(&mut rows, 5..15), "fghijklmno");
        assert_eq!(rows.len(), 1, "the entry moved");
    }

    #[test]
    fn marks_past_a_clusters_limit_are_shaped_as_labels_in_boxes() {
        let marks = format!("e{}", "\u{301}".repeat(100_000));
        let text = format!("{marks}\n{marks}");
        let buffer = Buffer::from_text("t", &text);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let row = rows.row(&buffer.display(), 0, 0..253, None, &mut system);
        assert_eq!(row.boxes.first(), Some(&(1, 6)));
        assert_eq!(row.boxes.len(), 42);
        let stack = format!("e{}", "\u{301}".repeat(8));
        assert_eq!(system.shaped[0], stack);
        assert_eq!(system.shaped[1], "U+0301".repeat(42));
    }

    /// `cluster` repeated, shaped in two windows of a row: all of its text
    /// reaches the shaper.
    fn assert_shaped_whole(cluster: &str, cells: usize) {
        let buffer = Buffer::from_text("t", &cluster.repeat(512));
        for columns in [0..128, 64..192, 128..256] {
            let mut rows = Rows::default();
            let mut system = Recorder::default();
            rows.row(&buffer.display(), 0, columns.clone(), None, &mut system);
            let count = columns.len() / cells;
            assert_eq!(system.shaped[0], cluster.repeat(count), "{columns:?}");
        }
    }

    #[test]
    fn decomposed_text_keeps_its_marks_across_a_row() {
        // U+1EAD as a base and two marks: three characters in one cell.
        assert_shaped_whole("a\u{323}\u{302}", 1);
    }

    #[test]
    fn emoji_sequences_stay_whole_across_a_row() {
        assert_shaped_whole("👨\u{200d}👩\u{200d}👧", 2);
    }

    #[test]
    fn the_budget_bounds_the_characters_of_a_row() {
        // Clusters at the display model's limits: on marks, with the longest
        // characters, and on characters.
        for cluster in [
            format!("e{}", "\u{1d165}".repeat(8)),
            "\u{600}".repeat(15) + "a",
        ] {
            let buffer = Buffer::from_text("t", &cluster.repeat(512));
            let mut rows = Rows::default();
            let mut system = Recorder::default();
            rows.row(&buffer.display(), 0, 0..128, None, &mut system);
            let shaped = &system.shaped[0];
            assert!(
                shaped.starts_with(&cluster),
                "the display model keeps it whole"
            );
            let bound = 128 * (CHARS_PER_COLUMN + 1) + cluster.chars().count();
            let chars = shaped.chars().count();
            assert!(chars <= bound, "{chars}");
            assert!(shaped.len() <= bound * 4, "{} bytes", shaped.len());
            assert!(
                chars >= 128 * CHARS_PER_COLUMN,
                "the budget is spent before clusters are cut: {chars}"
            );
        }
    }

    #[test]
    fn a_cluster_cut_past_the_budget_shows_in_a_box() {
        // 57 cells of 9 characters spend the budget of 128 columns, so the
        // clusters after them are cut.
        let spend = format!("e{}", "\u{301}".repeat(8)).repeat(57);
        let buffer = Buffer::from_text("t", &format!("{spend}e\u{301}xb\u{5bc}\u{5b8}"));
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(system.shaped[0], spend, "shaped whole so far");
        assert_eq!(system.shaped[1..], ["e", "x", "b"]);
        assert_eq!(
            shaped.boxes,
            [(57, 1), (59, 1)],
            "only what lost characters"
        );
        let faces: Vec<_> = shaped.glyphs[shaped.glyphs.len() - 3..]
            .iter()
            .map(|g| (g.column, g.face))
            .collect();
        assert_eq!(
            faces,
            [(57, Face::Boxed), (58, Face::Text), (59, Face::Boxed)]
        );
    }

    #[test]
    fn each_cut_character_is_shaped_alone_and_cuts_side_by_side_share_a_box() {
        let spend = format!("e{}", "\u{301}".repeat(8)).repeat(57);
        let flag = "\u{1f1ef}\u{1f1f5}";
        let text = format!("{spend}\u{200b}\u{301}\u{302}{flag}{flag}a");
        let buffer = Buffer::from_text("t", &text);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(
            system.shaped[1..],
            ["U+200B", "\u{301}", "\u{1f1ef}", "a"],
            "the second flag's piece is the first's, shaped once"
        );
        assert_eq!(shaped.boxes, [(57, 6), (63, 5)]);
        let columns: Vec<_> = shaped.glyphs[shaped.glyphs.len() - 4..]
            .iter()
            .map(|g| (g.column, g.face))
            .collect();
        assert_eq!(
            columns,
            [
                (63, Face::Boxed),
                (64, Face::Boxed),
                (66, Face::Boxed),
                (68, Face::Text)
            ]
        );
    }

    #[test]
    fn a_short_piece_is_shaped_once() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [span("name", Face::Text), span("12:5", Face::Text)];
        rows.line(0, (&spans, &[]), 128, &mut system);
        let spans = [span("name", Face::Text), span("13:5", Face::Text)];
        rows.line(0, (&spans, &[]), 128, &mut system);
        assert_eq!(system.shaped, ["name", "12:5", "13:5"]);
        rows.invalidate();
        rows.line(0, (&spans, &[]), 128, &mut system);
        assert_eq!(
            system.shaped[3..],
            ["name", "13:5"],
            "a new font shapes again"
        );
    }

    #[test]
    fn line_numbers_that_move_rows_or_faces_are_not_shaped_again() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let numbers = |rows: &mut Rows, system: &mut Recorder, first: usize, current: usize| {
            for row in 0..3 {
                let text = format!("{:>3} ", first + row);
                let face = if first + row == current {
                    Face::LineNumberCurrent
                } else {
                    Face::LineNumber
                };
                rows.line(row, (&[span(&text, face)], &[]), 128, system);
            }
        };
        numbers(&mut rows, &mut system, 1, 1);
        assert_eq!(system.shaped, ["  1 ", "  2 ", "  3 "]);
        numbers(&mut rows, &mut system, 2, 1);
        assert_eq!(
            system.shaped[3..],
            ["  4 "],
            "a scroll shapes the new number only"
        );
        numbers(&mut rows, &mut system, 2, 3);
        assert_eq!(
            system.shaped.len(),
            4,
            "another current line shapes nothing"
        );
    }

    #[test]
    fn another_buffers_pieces_are_dropped_with_its_rows() {
        let buffer = Buffer::from_text("t", "a\rb");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let mut editor = oso_core::editor::Editor::default();
        // Rows as tall as the fake text system's cells (ADR 0246).
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
        let first = editor.window().buffer();
        let second = editor.add_buffer(Buffer::from_text("t", ""));
        rows.begin(first, 1);
        rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        rows.begin(second, 1);
        rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(system.shaped, ["a", "^M", "b", "a", "^M", "b"]);
    }

    #[test]
    fn kept_pieces_go_at_a_new_revision_and_with_evicted_rows() {
        let buffer = Buffer::from_text("t", &["a\rb"; 72].join("\n"));
        let display = buffer.display();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin(buffer_id(), 1);
        for row in 0..70 {
            rows.row(&display, row, 0..128, None, &mut system);
        }
        assert_eq!(system.shaped, ["a", "^M", "b"], "shaped once for every row");
        rows.begin(buffer_id(), 2);
        rows.row(&display, 70, 0..128, None, &mut system);
        assert_eq!(system.shaped.len(), 6, "a new revision shapes them again");
        rows.evict(1, 70..=70, None);
        rows.row(&display, 71, 0..128, None, &mut system);
        assert_eq!(system.shaped.len(), 9, "evicted rows take their pieces");
    }

    #[test]
    fn a_long_line_shapes_only_the_columns_asked_for() {
        let line = "あ".repeat(1_000_000);
        let buffer = Buffer::from_text("t", &line);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 640..768, None, &mut system);
        assert_eq!(system.shaped[0].chars().count(), 64);
        assert_eq!(shaped.base + shaped.glyphs[0].column, 640);
    }

    #[test]
    fn a_preedit_is_shaped_apart_and_pushes_the_rest_of_its_row() {
        let buffer = Buffer::from_text("t", "abcd");
        let preedit = Preedit::new("かな".into(), None);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin(buffer_id(), 1);
        let shaped = rows.row(
            &buffer.display(),
            0,
            0..128,
            Some((2, &preedit)),
            &mut system,
        );
        assert_eq!(
            shown(shaped),
            [('a', 0), ('b', 1), ('か', 2), ('な', 4), ('c', 6), ('d', 7)]
        );
        assert_eq!(system.shaped, ["ab", "かな", "cd"]);
    }

    #[test]
    fn a_row_with_a_preedit_is_read_again_at_the_same_revision() {
        let buffer = Buffer::from_text("t", "abcd");
        let display = buffer.display();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin(buffer_id(), 1);
        rows.row(&display, 0, 0..128, None, &mut system);
        let first = Preedit::new("か".into(), None);
        let shaped = rows.row(&display, 0, 0..128, Some((0, &first)), &mut system);
        assert_eq!(shown(shaped)[0], ('か', 0));
        let second = Preedit::new("き".into(), None);
        let shaped = rows.row(&display, 0, 0..128, Some((0, &second)), &mut system);
        assert_eq!(shown(shaped)[0], ('き', 0));
        // Gone, at the revision the row was first read at: the text is back.
        let shaped = rows.row(&display, 0, 0..128, None, &mut system);
        assert_eq!(shown(shaped)[0], ('a', 0));
        let count = rows.shaped_count();
        rows.row(&display, 0, 0..128, None, &mut system);
        assert_eq!(rows.shaped_count(), count, "then the revision holds again");
    }

    #[test]
    fn a_changing_preedit_shapes_only_its_own_row_and_that_row_once_after() {
        let buffer = Buffer::from_text("t", &"row of text\n".repeat(40));
        let display = buffer.display();
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin(buffer_id(), 1);
        let mut frame = |rows: &mut Rows, preedit: Option<&Preedit>| {
            let before = rows.shaped_count();
            for row in 0..40 {
                let spliced = preedit.filter(|_| row == 5).map(|preedit| (4, preedit));
                rows.row(&display, row, 0..128, spliced, &mut system);
            }
            rows.shaped_count() - before
        };
        frame(&mut rows, None);
        for text in ["か", "かな", "仮名"] {
            let preedit = Preedit::new(text.into(), None);
            assert_eq!(frame(&mut rows, Some(&preedit)), 1, "{text}");
        }
        assert_eq!(frame(&mut rows, None), 1, "the row goes back to its text");
        assert_eq!(frame(&mut rows, None), 0);
    }

    #[test]
    fn a_preedit_deep_in_a_long_line_reads_only_the_columns_asked_for() {
        let buffer = Buffer::from_text("t", &"あ".repeat(1_000_000));
        let preedit = Preedit::new("か".repeat(100), None);
        let mut rows = Rows::default();
        rows.begin(buffer_id(), 1);
        for columns in [
            999_936..1_000_064,
            1_000_064..1_000_192,
            1_000_192..1_000_320,
        ] {
            let mut system = Recorder::default();
            let start = columns.start;
            let spliced = Some((1_000_000, &preedit));
            let shaped = rows.row(&buffer.display(), 0, columns, spliced, &mut system);
            let read: usize = system.shaped.iter().map(|text| text.chars().count()).sum();
            assert_eq!(read, 64, "from {start}");
            assert_eq!(shaped.base + shaped.glyphs[0].column, start);
        }
    }

    #[test]
    fn a_preedit_takes_the_preedit_face_and_its_escapes_their_own() {
        let buffer = Buffer::from_text("t", "x");
        let preedit = Preedit::new("a\u{1}".into(), None);
        let mut rows = Rows::default();
        rows.begin(buffer_id(), 1);
        let mut system = Recorder::default();
        rows.row(
            &buffer.display(),
            0,
            0..128,
            Some((0, &preedit)),
            &mut system,
        );
        let faces: Vec<_> = rows.graphemes.iter().map(|g| g.face).collect();
        assert_eq!(
            faces,
            [Face::Preedit, Face::Escape, Face::Escape, Face::Text]
        );
    }

    /// A buffer's text and display model, edited as a buffer does.
    struct Text {
        rope: Rope,
        map: DisplayMap,
    }

    impl Text {
        fn new(text: &str) -> Self {
            Self::with_tab_width(text, TabWidth::default())
        }

        fn with_tab_width(text: &str, tab_width: TabWidth) -> Self {
            let rope = Rope::from(text);
            let map = DisplayMap::new(&rope, tab_width);
            Self { rope, map }
        }

        fn replace(&mut self, range: Range<usize>, text: &str) {
            let edit = self.rope.replace(range, text);
            self.map.sync(&self.rope, &edit);
        }
    }

    /// A cache with a recorder, whose frames each have a new revision.
    struct Frames {
        rows: Rows,
        system: Recorder,
        revision: u64,
        /// The first column the last frame drew, which keys its rows.
        start: usize,
    }

    impl Frames {
        fn new() -> Self {
            Self {
                rows: Rows::default(),
                system: Recorder::default(),
                revision: 0,
                start: 0,
            }
        }

        /// Draws `rows` of `text` after a change, and returns how many of
        /// them were shaped.
        fn draw(&mut self, text: &Text, rows: Range<usize>, columns: Range<usize>) -> u64 {
            self.draw_display(&text.map.snapshot(), rows, columns)
        }

        fn draw_display(
            &mut self,
            display: &DisplaySnapshot,
            rows: Range<usize>,
            columns: Range<usize>,
        ) -> u64 {
            self.revision += 1;
            self.start = columns.start;
            self.rows.begin(buffer_id(), self.revision);
            let before = self.rows.shaped_count();
            for row in rows {
                self.rows
                    .row(display, row, columns.clone(), None, &mut self.system);
            }
            self.rows.shaped_count() - before
        }

        /// What the cached `row` shows, as characters and their columns.
        fn shown(&self, row: usize) -> Vec<(char, usize)> {
            shown(&self.rows.rows[&(row, self.start)])
        }
    }

    fn buffer_id() -> BufferId {
        oso_core::editor::Editor::default().window().buffer()
    }

    /// The characters of `row` and the columns of its line they are at.
    fn shown(row: &ShapedRow) -> Vec<(char, usize)> {
        row.glyphs
            .iter()
            .map(|g| {
                let c = char::from_u32(u32::from(g.key.font().glyph.0)).unwrap();
                (c, row.base + g.column)
            })
            .collect()
    }

    fn columns_from(start: usize, text: &str) -> Vec<(char, usize)> {
        text.chars().zip(start..).collect()
    }

    #[test]
    fn a_replacement_of_the_same_length_shows_the_new_text() {
        let mut text = Text::new("one\ntwo\nsix");
        let mut frames = Frames::new();
        assert_eq!(frames.draw(&text, 0..3, 0..128), 3);
        text.replace(4..7, "TWO");
        assert_eq!(frames.draw(&text, 0..3, 0..128), 1, "only the edited row");
        assert_eq!(frames.shown(1), columns_from(0, "TWO"));
        assert_eq!(frames.system.shaped.last().unwrap(), "TWO");
    }

    #[test]
    fn an_insertion_reshapes_only_its_own_row() {
        let mut text = Text::new("one\ntwo\nsix\nten");
        let mut frames = Frames::new();
        frames.draw(&text, 0..4, 0..128);
        text.replace(5..5, "XX");
        assert_eq!(frames.draw(&text, 0..4, 0..128), 1, "rows below moved");
        assert_eq!(frames.system.shaped.last().unwrap(), "tXXwo");
        // Nothing in a reused row depends on where it is in the buffer.
        assert_eq!(frames.shown(2), columns_from(0, "six"));
        assert_eq!(frames.shown(3), columns_from(0, "ten"));
    }

    #[test]
    fn a_line_break_moves_rows_by_shaping_them_again() {
        let mut text = Text::new("one\ntwo\nsix\nten");
        let mut frames = Frames::new();
        frames.draw(&text, 0..4, 0..128);
        text.replace(4..4, "\n");
        // Rows are cached by display row, so the rows below show other text
        // there now, and the row above is left alone.
        assert_eq!(frames.draw(&text, 0..5, 0..128), 4);
        assert_eq!(frames.shown(0), columns_from(0, "one"));
        assert!(frames.shown(1).is_empty());
        assert_eq!(frames.shown(2), columns_from(0, "two"));
        assert_eq!(frames.shown(3), columns_from(0, "six"));
        assert_eq!(frames.shown(4), columns_from(0, "ten"));
    }

    #[test]
    fn a_deleted_line_moves_rows_up() {
        let mut text = Text::new("one\ntwo\nsix");
        let mut frames = Frames::new();
        frames.draw(&text, 0..3, 0..128);
        text.replace(0..4, "");
        assert_eq!(frames.draw(&text, 0..2, 0..128), 2);
        assert_eq!(frames.shown(0), columns_from(0, "two"));
        assert_eq!(frames.shown(1), columns_from(0, "six"));
    }

    #[test]
    fn a_new_revision_with_no_change_shapes_nothing() {
        let text = Text::new("one\ntwo\n\tsix\u{202e}");
        let mut frames = Frames::new();
        frames.draw(&text, 0..3, 0..128);
        let glyphs = frames.rows.rows[&(2, 0)].glyphs.clone();
        let boxes = frames.rows.rows[&(2, 0)].boxes.clone();
        assert_eq!(frames.draw(&text, 0..3, 0..128), 0);
        assert_eq!(frames.rows.rows[&(2, 0)].glyphs, glyphs);
        assert_eq!(frames.rows.rows[&(2, 0)].boxes, boxes);
    }

    #[test]
    fn the_same_revision_does_not_look_at_the_buffer() {
        let mut text = Text::new("one");
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 0..128);
        // A text the revision does not know about: never read.
        text.replace(0..3, "TWO");
        frames
            .rows
            .row(&text.map.snapshot(), 0, 0..128, None, &mut frames.system);
        assert_eq!(frames.shown(0), columns_from(0, "one"));
    }

    #[test]
    fn a_row_changed_back_to_its_old_text_shows_it_again() {
        let mut text = Text::new("one\ntwo\nsix");
        let mut frames = Frames::new();
        frames.draw(&text, 0..3, 0..128);
        text.replace(4..7, "TWO");
        assert_eq!(frames.draw(&text, 0..3, 0..128), 1);
        text.replace(4..7, "two");
        assert_eq!(frames.draw(&text, 0..3, 0..128), 1);
        assert_eq!(frames.shown(1), columns_from(0, "two"));
        // An undo with no frame in between leaves nothing to do.
        text.replace(4..7, "TWO");
        text.replace(4..7, "two");
        assert_eq!(frames.draw(&text, 0..3, 0..128), 0);
    }

    #[test]
    fn a_long_line_compares_only_the_columns_shaped() {
        let mut text = Text::new(&"a".repeat(10_000_000));
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 640..768);
        // Past the columns, and before them with the same width.
        text.replace(5_000_000..5_000_001, "b");
        text.replace(10..11, "b");
        assert_eq!(frames.draw(&text, 0..1, 640..768), 0);
        assert_eq!(frames.rows.text.len(), 128, "stopped at the last column");
        text.replace(700..701, "b");
        assert_eq!(frames.draw(&text, 0..1, 640..768), 1);
        assert_eq!(frames.shown(0)[60], ('b', 700));
        // The same text in other columns.
        assert_eq!(frames.draw(&text, 0..1, 704..832), 1);
    }

    #[test]
    fn a_wider_window_keeps_a_row_that_ends_inside_both() {
        let text = Text::new("one");
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 0..128);
        assert_eq!(frames.draw(&text, 0..1, 0..192), 0);
        assert_eq!(frames.shown(0), columns_from(0, "one"));
    }

    #[test]
    fn a_wide_cluster_at_the_start_column_keeps_its_column() {
        let mut text = Text::new(&format!("{}あbc", "a".repeat(63)));
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 64..192);
        assert_eq!(frames.shown(0), [('あ', 63), ('b', 65), ('c', 66)]);
        // The same clusters from the first one, a cell later: they count from it, so nothing
        // is shaped again, and they draw where they now are.
        text.replace(0..0, "a");
        assert_eq!(frames.draw(&text, 0..1, 64..192), 0);
        assert_eq!(frames.shown(0), [('あ', 64), ('b', 66), ('c', 67)]);
    }

    #[test]
    fn a_tab_at_the_start_column_keeps_its_column() {
        let tab_width = TabWidth::new(3);
        let mut text = Text::with_tab_width(&format!("{}\tx", "a".repeat(63)), tab_width);
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 64..192);
        assert_eq!(frames.shown(0), [(' ', 63), ('x', 66)]);
        // The tab now starts a cell later and ends at the same stop, so
        // only its first cell tells the two rows apart.
        text.replace(0..0, "a");
        assert_eq!(frames.draw(&text, 0..1, 64..192), 1);
        assert_eq!(frames.shown(0), [(' ', 64), ('x', 66)]);
    }

    #[test]
    fn a_tab_width_change_moves_the_text_after_a_tab() {
        let rope = Rope::from("a\tb");
        let mut frames = Frames::new();
        let mut map = DisplayMap::new(&rope, TabWidth::new(8));
        let text = Text {
            rope: rope.clone(),
            map: map.clone(),
        };
        frames.draw(&text, 0..1, 0..128);
        assert_eq!(frames.shown(0), [('a', 0), (' ', 1), ('b', 8)]);
        map.set_tab_width(&rope, TabWidth::new(4));
        let text = Text { rope, map };
        assert_eq!(frames.draw(&text, 0..1, 0..128), 1);
        assert_eq!(frames.shown(0), [('a', 0), (' ', 1), ('b', 4)]);
    }

    #[test]
    fn invalid_bytes_with_the_same_text_in_the_rope_are_told_apart() {
        let (one, other) = (
            Buffer::from_bytes("t", b"a\xfe"),
            Buffer::from_bytes("t", b"a\xff"),
        );
        let replacement = Buffer::from_text("t", "a\u{fffd}");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let id = buffer_id();
        for (revision, (buffer, label)) in [
            (&one, "\\xFE"),
            (&other, "\\xFF"),
            (&replacement, "a\u{fffd}"),
        ]
        .into_iter()
        .enumerate()
        {
            rows.begin(id, revision as u64);
            rows.row(&buffer.display(), 0, 0..128, None, &mut system);
            assert_eq!(system.shaped.last().unwrap(), label);
        }
        assert_eq!(rows.shaped_count(), 3);
    }

    #[test]
    fn text_that_looks_like_an_escape_is_told_apart_from_one() {
        let (escape, typed) = (
            Buffer::from_bytes("t", b"\xff"),
            Buffer::from_text("t", "\\xFF"),
        );
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let id = buffer_id();
        rows.begin(id, 1);
        let faces = |row: &ShapedRow| row.glyphs.iter().map(|g| g.face).collect::<Vec<_>>();
        let first = faces(rows.row(&escape.display(), 0, 0..128, None, &mut system));
        rows.begin(id, 2);
        let second = faces(rows.row(&typed.display(), 0, 0..128, None, &mut system));
        assert_eq!(first, [Face::Escape; 4]);
        assert_eq!(second, [Face::Text; 4]);
    }

    fn span(text: &str, face: Face) -> Span<'_> {
        Span { text, face }
    }

    #[test]
    fn spans_add_up_their_columns_and_keep_their_faces() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [span("aあ", Face::Cursor), span("bc", Face::Text)];
        let shaped = rows.line(0, (&spans, &[]), 128, &mut system);
        assert_eq!(shown(shaped), [('a', 0), ('あ', 1), ('b', 3), ('c', 4)]);
        let faces: Vec<_> = shaped.glyphs.iter().map(|g| g.face).collect();
        assert_eq!(faces, [Face::Cursor, Face::Cursor, Face::Text, Face::Text]);
    }

    #[test]
    fn a_line_shows_controls_as_escapes_and_never_shapes_them() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let line = [span("a\u{202e}b\r", Face::Cursor)];
        let shaped = rows.line(0, (&line, &[]), 128, &mut system);
        assert_eq!(system.shaped, ["a", "U+202E", "b", "^M"]);
        assert_eq!(shaped.boxes, [(1, 6)]);
        assert_eq!(shaped.glyphs[0].face, Face::Cursor);
        assert_eq!(shaped.glyphs[1].face, Face::Boxed);
        assert_eq!(shaped.glyphs[8].face, Face::Escape);
    }

    #[test]
    fn line_breaks_and_tabs_in_a_span_do_not_end_the_row() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [span("a\nb\tc\r\n", Face::Cursor), span("warn", Face::Text)];
        let shaped = rows.line(0, (&spans, &[]), 128, &mut system);
        assert_eq!(system.shaped, ["a", "^J", "b", "^I", "c", "^M^J", "warn"]);
        let last = shaped.glyphs.last().unwrap();
        assert_eq!((last.column, last.face), (14, Face::Text));
        assert_eq!(shaped.glyphs[1].face, Face::Escape);
    }

    /// A text system that joins what it is given, as a real shaper does: a mark
    /// goes on the character before it, and `->` is one glyph over two cells.
    struct Joiner;

    impl TextSystem for Joiner {
        fn metrics(&self) -> CellMetrics {
            Recorder::default().metrics()
        }

        fn shape(&mut self, text: &str, _style: FontStyle, out: &mut Vec<ShapedGlyph>) {
            out.clear();
            let mut x = 0.0;
            let mut base = None;
            for (byte, c) in text.char_indices() {
                if c == '>' && text[..byte].ends_with('-') {
                    continue;
                }
                let mark = matches!(u32::from(c), 0x300..=0x36f);
                let cluster = if mark { base.unwrap_or(byte) } else { byte };
                let advance = if text[byte..].starts_with("->") {
                    20.0
                } else if mark && base.is_some() {
                    0.0
                } else {
                    10.0
                };
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(0),
                        glyph: GlyphId(c as u16),
                    },
                    cluster: cluster as u32,
                    x,
                    y: 0.0,
                    advance,
                });
                x += advance;
                base = Some(cluster);
            }
        }

        fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
            None
        }
    }

    fn joined(spans: &[Span<'_>]) -> Vec<(char, usize, u32)> {
        let mut rows = Rows::default();
        rows.line(0, (spans, &[]), 128, &mut Joiner)
            .glyphs
            .iter()
            .map(|g| {
                let c = char::from_u32(u32::from(g.key.font().glyph.0)).unwrap();
                (c, g.column, g.cells)
            })
            .collect()
    }

    #[test]
    fn the_fake_joins_what_is_in_one_span() {
        let glyphs = joined(&[span("a\u{301}b", Face::Text)]);
        assert_eq!(glyphs, [('a', 0, 1), ('\u{301}', 0, 1), ('b', 1, 1)]);
        assert_eq!(joined(&[span("->", Face::Text)]), [('-', 0, 2)]);
    }

    #[test]
    fn a_mark_at_the_start_of_a_span_stays_off_the_span_before_it() {
        let glyphs = joined(&[span("a", Face::Cursor), span("\u{301}b", Face::Text)]);
        assert_eq!(glyphs, [('a', 0, 1), ('\u{301}', 1, 1), ('b', 2, 1)]);
        // The same in one face: where one span ends is what counts.
        let glyphs = joined(&[span("a", Face::Text), span("\u{301}b", Face::Text)]);
        assert_eq!(glyphs, [('a', 0, 1), ('\u{301}', 1, 1), ('b', 2, 1)]);
    }

    #[test]
    fn a_ligature_does_not_form_across_spans_or_faces() {
        let apart = [('-', 0, 1), ('>', 1, 1)];
        assert_eq!(
            joined(&[span("-", Face::Text), span(">", Face::Text)]),
            apart
        );
        assert_eq!(
            joined(&[span("-", Face::Text), span(">", Face::Cursor)]),
            apart
        );
    }

    #[test]
    fn a_label_is_shaped_apart_from_a_mark_after_it() {
        let expected = [('^', 0, 1), ('M', 1, 1), ('\u{301}', 2, 1)];
        assert_eq!(joined(&[span("\r\u{301}", Face::Text)])[..3], expected);
        let buffer = Buffer::from_text("t", "\r\u{301}");
        let row = Rows::default()
            .row(&buffer.display(), 0, 0..128, None, &mut Joiner)
            .glyphs
            .clone();
        let shown: Vec<_> = row
            .iter()
            .map(|g| {
                let c = char::from_u32(u32::from(g.key.font().glyph.0)).unwrap();
                (c, g.column, g.cells)
            })
            .collect();
        assert_eq!(shown[..3], expected);
    }

    #[test]
    fn a_later_span_keeps_its_budget_of_characters() {
        let long = ("\u{600}".repeat(15) + "a").repeat(25);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let spans = [span(&long, Face::Text), span("e\u{301}", Face::Cursor)];
        rows.line(0, (&spans, &[]), 100, &mut system);
        assert_eq!(system.shaped.last().unwrap(), "e\u{301}");
    }

    #[test]
    fn the_same_text_split_otherwise_is_shaped_again() {
        let mut rows = Rows::default();
        let whole = [span("->", Face::Text)];
        assert_eq!(
            rows.line(0, (&whole, &[]), 128, &mut Joiner).glyphs.len(),
            1
        );
        let apart = [span("-", Face::Text), span(">", Face::Text)];
        assert_eq!(
            rows.line(0, (&apart, &[]), 128, &mut Joiner).glyphs.len(),
            2
        );
        assert_eq!(rows.shaped_count(), 2);
        assert_eq!(
            rows.line(0, (&apart, &[]), 128, &mut Joiner).glyphs.len(),
            2
        );
        assert_eq!(rows.shaped_count(), 2, "the same split is not shaped again");
    }

    #[test]
    fn a_row_of_one_face_is_shaped_whole() {
        let buffer = Buffer::from_text("t", "one row\t->");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(system.shaped.len(), 1);
        assert!(rows.breaks.is_empty());
        let mut system = Recorder::default();
        rows.line(0, (&[span("one row", Face::Text)], &[]), 128, &mut system);
        assert_eq!(system.shaped, ["one row"]);
        assert_eq!(
            rows.breaks,
            [0],
            "a short line is one piece kept by its text"
        );
        let long = "x".repeat(KEPT_PIECE_BYTES + 1);
        rows.line(0, (&[span(&long, Face::Text)], &[]), 128, &mut system);
        assert!(rows.breaks.is_empty());
    }

    #[test]
    fn a_buffers_row_is_shaped_in_pieces_where_the_face_changes() {
        let buffer = Buffer::from_text("t", "a\rb");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        let columns: Vec<_> = shaped.glyphs.iter().map(|g| g.column).collect();
        assert_eq!(columns, [0, 1, 2, 3]);
        assert_eq!(system.shaped, ["a", "^M", "b"]);
    }

    #[test]
    fn a_line_stops_at_the_last_column() {
        let text = "a".repeat(10_000_000);
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.line(0, (&[span(&text, Face::Text)], &[]), 128, &mut system);
        assert_eq!(system.shaped[0].len(), 128);
    }

    #[test]
    fn a_wide_cluster_in_the_last_column_is_read_whole() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let shaped = rows.line(0, (&[span("aあb", Face::Text)], &[]), 2, &mut system);
        assert_eq!(shown(shaped), [('a', 0), ('あ', 1)]);
    }

    #[test]
    fn a_span_is_cut_to_what_its_columns_can_show_on_a_character() {
        assert_eq!(visible_part("short", 1), "short");
        let marks = format!("e{}", "\u{301}".repeat(1000));
        let cut = visible_part(&marks, 2);
        assert_eq!(
            cut.len(),
            2 * MAX_CLUSTER_BYTES - 1,
            "1 byte for the base, and 2 for each mark"
        );
        assert_eq!(visible_part(&marks, usize::MAX), marks);
    }

    /// What `text` lays out in the columns before `end`.
    fn clusters_before(text: &str, end: usize) -> Vec<(usize, usize, String)> {
        text_clusters(text, 0)
            .take_while(|cluster| cluster.column < end)
            .map(|cluster| (cluster.column, cluster.cells, cluster.text.to_owned()))
            .collect()
    }

    #[test]
    fn cutting_a_span_keeps_a_cluster_of_the_most_bytes_in_one_column() {
        // A character that joins what follows it, 4 bytes long and 1 cell wide.
        let text = "\u{110bd}".repeat(40);
        let first = text_clusters(&text, 0).next().unwrap();
        assert_eq!(first.text.len(), MAX_CLUSTER_BYTES, "the limit is reached");
        assert_eq!(visible_part(&text, 1).len(), MAX_CLUSTER_BYTES);
        let (cut, whole) = (visible_part(&text, 1), text.as_str());
        assert_eq!(clusters_before(cut, 1), clusters_before(whole, 1));
    }

    #[test]
    fn a_line_with_the_same_text_is_not_shaped_again() {
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        rows.begin_lines();
        rows.line(0, (&[span("one", Face::Text)], &[]), 128, &mut system);
        rows.line(0, (&[span("one", Face::Text)], &[]), 128, &mut system);
        assert_eq!(rows.shaped_count(), 1);
        // Another row, other text, and the same text in another face.
        rows.line(1, (&[span("one", Face::Text)], &[]), 128, &mut system);
        rows.line(0, (&[span("two", Face::Text)], &[]), 128, &mut system);
        assert_eq!(rows.shaped_count(), 3);
        let shaped = rows.line(0, (&[span("two", Face::Cursor)], &[]), 128, &mut system);
        assert_eq!(shaped.glyphs[0].face, Face::Cursor);
    }

    #[test]
    fn a_buffer_coming_back_after_lines_is_read_again() {
        let buffer = Buffer::from_text("t", "text");
        let mut rows = Rows::default();
        let mut system = Recorder::default();
        let id = buffer_id();
        rows.begin(id, 1);
        rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        rows.begin_lines();
        let line = rows.line(0, (&[span("line", Face::Text)], &[]), 128, &mut system);
        assert_eq!(shown(line), columns_from(0, "line"));
        rows.begin(id, 1);
        let row = rows.row(&buffer.display(), 0, 0..128, None, &mut system);
        assert_eq!(shown(row), columns_from(0, "text"));
    }

    #[test]
    fn boxes_follow_the_text() {
        let mut text = Text::new("\u{202e}\u{200b}");
        let mut frames = Frames::new();
        frames.draw(&text, 0..1, 0..128);
        assert_eq!(frames.rows.rows[&(0, 0)].boxes, [(0, 6), (6, 6)]);
        text.replace(3..6, "");
        frames.draw(&text, 0..1, 0..128);
        assert_eq!(frames.rows.rows[&(0, 0)].boxes, [(0, 6)]);
    }

    proptest::proptest! {
        /// Whatever the file holds, the shaper never sees a control
        /// character or a bidi control (T3 in security.md).
        #[test]
        fn prop_the_shaper_never_sees_controls(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..200),
                                               extra in proptest::collection::vec(0usize..8, 0..20)) {
            let mut bytes = bytes;
            let specials = ["\u{202e}", "\u{2066}", "\u{200f}", "\u{61c}", "\r", "\u{85}", "\u{7f}", "👨\u{200d}👩"];
            for i in extra {
                bytes.extend_from_slice(specials[i].as_bytes());
            }
            let buffer = Buffer::from_bytes("t", &bytes);
            let display = buffer.display();
            let mut rows = Rows::default();
            let mut system = Recorder::default();
            for row in 0..display.row_count() {
                rows.row(&display, row, 0..256, None, &mut system);
            }
            for shaped in &system.shaped {
                for c in shaped.chars() {
                    let bidi = matches!(u32::from(c), 0x61c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069);
                    proptest::prop_assert!(!c.is_control() && !bidi, "{c:?} in {shaped:?}");
                }
            }
        }

        /// Whatever the text and however it is split, a row read again shows what a
        /// new cache shapes.
        #[test]
        fn prop_a_cached_line_shows_the_same_as_a_new_one(
            frames in proptest::collection::vec(
                (proptest::collection::vec(proptest::sample::select(LINE_PIECES), 0..12), 0usize..12, 1usize..32),
                1..8,
            ),
        ) {
            let mut cached = Rows::default();
            for (pieces, split, end) in frames {
                let split = split.min(pieces.len());
                let (first, second) = (pieces[..split].concat(), pieces[split..].concat());
                let spans = [span(&first, Face::Cursor), span(&second, Face::Text)];
                let old = cached.line(0, (&spans, &[]), end, &mut Joiner).glyphs.clone();
                let mut fresh = Rows::default();
                let new = fresh.line(0, (&spans, &[]), end, &mut Joiner).glyphs.clone();
                proptest::prop_assert_eq!(old, new);
            }
        }

        /// Cutting text to what its columns can show lays out those columns the
        /// same, for clusters at their limits too.
        #[test]
        fn prop_cutting_a_span_keeps_the_columns_it_can_show(
            pieces in proptest::collection::vec(0usize..10, 0..80),
            end in 1usize..16,
        ) {
            const PIECES: [&str; 10] = ["a", "あ", "\r\n", "\n", "\t", "\u{202e}", "\u{110bd}",
                                        "e\u{301}\u{301}", "\u{1f468}\u{200d}", "\u{1d165}"];
            let text: String = pieces.iter().map(|&i| PIECES[i]).collect();
            proptest::prop_assert_eq!(
                clusters_before(visible_part(&text, end), end),
                clusters_before(&text, end)
            );
        }

        /// The same for text that is no buffer's, however it is split into spans.
        #[test]
        fn prop_a_line_never_gives_the_shaper_controls(
            pieces in proptest::collection::vec(0usize..12, 0..60),
            splits in proptest::collection::vec(0usize..60, 0..6),
            end in 1usize..256,
        ) {
            const PIECES: [&str; 12] = ["a", "あ", "\r", "\n", "\r\n", "\t", "\u{202e}", "\u{2066}",
                                        "\u{200b}", "\u{7}", "\u{85}", "e\u{301}"];
            let mut splits = splits;
            splits.push(0);
            splits.push(pieces.len());
            splits.sort_unstable();
            let spans: Vec<String> = splits
                .windows(2)
                .map(|w| pieces[w[0].min(pieces.len())..w[1].min(pieces.len())].iter().map(|&i| PIECES[i]).collect())
                .collect();
            let spans: Vec<_> = spans.iter().map(|text| span(text, Face::Text)).collect();
            let mut rows = Rows::default();
            let mut system = Recorder::default();
            let shaped = rows.line(0, (&spans, &[]), end, &mut system);
            let mut last = 0;
            for g in &shaped.glyphs {
                proptest::prop_assert!(g.column >= last, "columns are in order");
                last = g.column;
            }
            for c in system.shaped.iter().flat_map(|text| text.chars()) {
                let bidi = matches!(u32::from(c), 0x61c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069);
                proptest::prop_assert!(!c.is_control() && !bidi, "{:?}", c);
            }
        }

        /// After any edits, every cached row shows what a new cache shapes.
        #[test]
        fn prop_a_cached_row_shows_the_same_as_a_new_one(
            pad in proptest::bool::ANY,
            start in text_strategy(),
            edits in proptest::collection::vec((proptest::num::usize::ANY, 0usize..8, text_strategy()), 1..8),
            tab_width in 1u32..9,
            columns in proptest::sample::select(&[0usize, 64][..]),
        ) {
            // Padded, row 1 crosses from one rope chunk to the next.
            let start = if pad { format!("{}\n{start}", "a".repeat(950)) } else { start };
            let mut text = Text::with_tab_width(&start, TabWidth::new(tab_width));
            let mut frames = Frames::new();
            let columns = columns..columns + 128;
            let rows = |text: &Text| 0..text.map.snapshot().row_count().min(32);
            frames.draw(&text, rows(&text), columns.clone());
            for (at, len, inserted) in edits {
                let from = text.rope.clip_offset(at % (text.rope.len() + 1), Bias::Left);
                let to = text.rope.clip_offset((from + len).min(text.rope.len()), Bias::Right);
                text.replace(from..to, &inserted);
                frames.draw(&text, rows(&text), columns.clone());
                let display = text.map.snapshot();
                prop_same_as_new(&frames.rows, &display, rows(&text), &columns)?;
            }
        }

        /// The same for buffers whose bytes differ only in what the rope
        /// does not hold, such as the value of an invalid byte.
        #[test]
        fn prop_a_cached_row_shows_the_same_as_a_new_one_after_a_reload(
            files in proptest::collection::vec(proptest::collection::vec(0u8..8, 0..40), 1..6),
        ) {
            const BYTES: [&[u8]; 8] = [b"a", b"\xfe", b"\xff", b"\xef\xbf\xbd", b"\\xFF", b"\t", b" ", b"\n"];
            let mut frames = Frames::new();
            for file in files {
                let bytes: Vec<u8> = file.iter().flat_map(|&i| BYTES[usize::from(i)].iter().copied()).collect();
                let display = Buffer::from_bytes("t", &bytes).display();
                let rows = 0..display.row_count();
                frames.draw_display(&display, rows.clone(), 0..128);
                prop_same_as_new(&frames.rows, &display, rows, &(0..128))?;
            }
        }
    }

    /// Fails if a cached row differs from what a new cache shapes.
    fn prop_same_as_new(
        cached: &Rows,
        display: &DisplaySnapshot,
        rows: Range<usize>,
        columns: &Range<usize>,
    ) -> Result<(), proptest::test_runner::TestCaseError> {
        let mut fresh = Rows::default();
        let mut system = Recorder::default();
        for row in rows {
            let new = fresh.row(display, row, columns.clone(), None, &mut system);
            let old = &cached.rows[&(row, columns.start)];
            proptest::prop_assert_eq!(&old.glyphs, &new.glyphs, "row {}", row);
            proptest::prop_assert_eq!(&old.boxes, &new.boxes, "row {}", row);
        }
        Ok(())
    }

    const LINE_PIECES: &[&str] = &[
        "a", "->", "-", ">", "あ", "\r\n", "\t", "\u{202e}", "\u{301}", "e\u{301}",
    ];

    /// Text with line breaks, tabs, wide and combining characters, and
    /// characters that are drawn as escapes.
    fn text_strategy() -> impl proptest::strategy::Strategy<Value = String> {
        const PIECES: &[&str] = &[
            "a",
            "bc",
            "\n",
            "\r\n",
            "\t",
            "あ",
            "e\u{301}",
            "\u{301}",
            "\u{202e}",
            "\u{7}",
            "👨\u{200d}👩",
            "\u{fffd}",
        ];
        proptest::collection::vec(proptest::sample::select(PIECES), 0..80)
            .prop_map(|pieces| pieces.concat())
    }
}
