//! The glyph atlas: rasterized glyphs cached in GPU textures (ADR 0005,
//! ADR 0036).
//!
//! Must not depend on: `grid`, `shape`, `rows`, the `text` pass or the display
//! model; it knows glyphs, the marks it draws as images, and textures.
//!
//! - One texture per [`GlyphFormat`]: one byte of coverage per pixel for
//!   text, premultiplied RGBA for color emoji.
//! - Glyphs are packed into shelves (rows) and never move. A full texture
//!   grows to twice its size, keeping its contents, so a glyph is
//!   rasterized once for as long as the font stays loaded.
//! - A frame rasterizes new glyphs only within a [`RasterBudget`]: a floor of
//!   glyphs, then more until a time after the frame started (ADR 0282). A page of
//!   new CJK text cannot stall one frame; the rest follow in the next frames. New glyphs are uploaded together at the end of the frame, one
//!   write per run of neighbors on a shelf ([`GlyphAtlas::flush`]).
//! - A mark drawn as an image (ADR 0231) is a coverage glyph too, rasterized once per size,
//!   as large as fits its cells and the row's height, centred there.
//! - Box drawing and block elements are coverage glyphs the size of a cell, rasterized once
//!   each, so a row of them costs what a row of letters does.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::time::Instant;

use oso_platform::text::{CellMetrics, GlyphBitmap, GlyphFormat, TextSystem};

use crate::sprite::{GlyphRef, Painter, Sprite};

/// The side of a new atlas texture, in pixels.
const INITIAL_SIDE: u32 = 512;

/// The largest atlas side, also bounded by the device limit.
const MAX_SIDE: u32 = 8192;

/// One row of glyphs in a texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shelf {
    y: u32,
    height: u32,
    /// Where the next glyph on this shelf goes.
    x: u32,
}

/// Packs rectangles into shelves: rows as tall as their tallest glyph,
/// filled left to right. Glyphs of a font have similar heights, so little
/// space is wasted, and allocation is a short scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShelfPacker {
    width: u32,
    height: u32,
    shelves: Vec<Shelf>,
    /// The top of the space below the last shelf.
    next_y: u32,
}

impl ShelfPacker {
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            shelves: Vec::new(),
            next_y: 0,
        }
    }

    /// The top-left corner of a free `width` x `height` area, or `None` if
    /// there is none.
    pub(crate) fn allocate(&mut self, width: u32, height: u32) -> Option<[u32; 2]> {
        if width == 0 || height == 0 || width > self.width {
            return None;
        }
        // A shelf at least as tall, but not much taller, with room left.
        // Sizes are bounded by the atlas side, so none of this overflows.
        let tallest = height.saturating_add(height / 4 + 1);
        let fits =
            |s: &Shelf| s.height >= height && s.height <= tallest && width <= self.width - s.x;
        if let Some(shelf) = self.shelves.iter_mut().find(|s| fits(s)) {
            let corner = [shelf.x, shelf.y];
            shelf.x += width;
            return Some(corner);
        }
        if height > self.height - self.next_y {
            return None;
        }
        let corner = [0, self.next_y];
        self.shelves.push(Shelf {
            y: self.next_y,
            height,
            x: width,
        });
        self.next_y += height;
        Some(corner)
    }

    /// Makes the area larger. Areas already allocated keep their place.
    pub(crate) fn grow(&mut self, width: u32, height: u32) {
        self.width = self.width.max(width);
        self.height = self.height.max(height);
    }

    /// Frees every area.
    pub(crate) fn clear(&mut self) {
        self.shelves.clear();
        self.next_y = 0;
    }
}

/// How many new glyphs a frame may still rasterize (ADR 0282).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RasterBudget {
    /// Glyphs that may be rasterized whatever the time; `None` for no limit.
    floor: Option<usize>,
    /// Past the floor, glyphs may still be rasterized before this time.
    until: Option<Instant>,
    /// A glyph was skipped for lack of budget: draw another frame.
    pub(crate) exhausted: bool,
}

impl RasterBudget {
    /// At most `glyphs` new glyphs, whatever the time: what tests use, so no frame of
    /// theirs depends on timing.
    #[cfg(test)]
    pub(crate) fn new(glyphs: usize) -> Self {
        Self {
            floor: Some(glyphs),
            until: None,
            exhausted: false,
        }
    }

    /// At least `floor` new glyphs, and more while the time is before `until`.
    pub(crate) fn until(floor: usize, until: Instant) -> Self {
        Self {
            floor: Some(floor),
            until: Some(until),
            exhausted: false,
        }
    }

    /// Every glyph, for a frame that must be complete (a capture).
    pub(crate) fn unlimited() -> Self {
        Self {
            floor: None,
            until: None,
            exhausted: false,
        }
    }

    /// Takes one glyph from the budget, or notes that none is left. The clock is read
    /// only past the floor, once per new glyph: tens of nanoseconds against the tens of
    /// microseconds a glyph takes to rasterize.
    fn take(&mut self) -> bool {
        match &mut self.floor {
            None => return true,
            Some(left @ 1..) => {
                *left -= 1;
                return true;
            }
            Some(0) => {}
        }
        if self.until.is_some_and(|until| Instant::now() < until) {
            return true;
        }
        self.exhausted = true;
        false
    }
}

/// A glyph rasterized this frame, waiting to be uploaded.
struct Pending {
    format: GlyphFormat,
    uv: [u32; 2],
    bitmap: GlyphBitmap,
}

/// Where a cached glyph is, and how to place it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AtlasGlyph {
    pub(crate) format: GlyphFormat,
    /// Top-left corner in the texture, in pixels.
    pub(crate) uv: [u32; 2],
    pub(crate) size: [u32; 2],
    /// As in [`GlyphBitmap`]: from the pen to the left edge, and from the
    /// baseline up to the top edge.
    pub(crate) left: i32,
    pub(crate) top: i32,
}

/// One texture of the atlas and its packer.
struct Page {
    format: GlyphFormat,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    packer: ShelfPacker,
    side: u32,
}

impl Page {
    fn new(device: &wgpu::Device, format: GlyphFormat, side: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(match format {
                GlyphFormat::Coverage => "Glyph Atlas (coverage)",
                GlyphFormat::Color => "Glyph Atlas (color)",
            }),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format(format),
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            format,
            texture,
            view,
            packer: ShelfPacker::new(side, side),
            side,
        }
    }

    /// Doubles the texture's size and copies the old contents over.
    /// Returns false at the size limit.
    fn grow(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, max_side: u32) -> bool {
        let side = self.side.saturating_mul(2).min(max_side);
        if side <= self.side {
            return false;
        }
        let new = Self::new(device, self.format, side);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Glyph Atlas Grow"),
        });
        // Glyph uploads queued before this submit land in the old texture
        // first, so they are copied too.
        encoder.copy_texture_to_texture(
            self.texture.as_image_copy(),
            new.texture.as_image_copy(),
            wgpu::Extent3d {
                width: self.side,
                height: self.side,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));
        log::debug!(
            "glyph atlas ({:?}) grew from {} to {side} px",
            self.format,
            self.side
        );
        self.texture = new.texture;
        self.view = new.view;
        self.side = side;
        self.packer.grow(side, side);
        true
    }

    /// Writes `data`, `size` pixels with rows of `bytes_per_row`, at `uv`.
    fn upload(&self, queue: &wgpu::Queue, uv: [u32; 2], size: [u32; 2], data: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: uv[0],
                    y: uv[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] * self.format.bytes_per_pixel() as u32),
                rows_per_image: Some(size[1]),
            },
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Splits glyphs sorted by format, shelf and x into runs of neighbors: one
/// format, one shelf (the same top), each glyph starting where the last
/// one ends.
fn runs(pending: &[Pending]) -> impl Iterator<Item = &[Pending]> {
    pending.chunk_by(|a, b| {
        a.format == b.format && a.uv[1] == b.uv[1] && a.uv[0] + a.bitmap.width == b.uv[0]
    })
}

/// `sprite`'s bitmap, drawn by `painter`: as large a square as fits `cells` cells and the row's
/// height, centred there, the cells being its own and any space it spills into (ADR 0231), placed
/// from the pen at the cells' left and from the baseline up to its top. Over more than one cell
/// it keeps a fifth of a cell clear at each side, so it never meets the next character. `None`
/// for cells too small to draw in.
fn sprite_bitmap(
    painter: &mut Painter,
    metrics: CellMetrics,
    sprite: Sprite,
    cells: u32,
) -> Option<GlyphBitmap> {
    let width = metrics.width * cells.max(1) as f32;
    let clear = if cells > 1 { 0.4 * metrics.width } else { 0.0 };
    let mut side = (width - clear).min(metrics.height).floor();
    // An icon's grid is of an even number of units, so an even side keeps its middle sharp.
    if sprite.keeps_grid() {
        side = (side / 2.0).floor() * 2.0;
    }
    if side < 1.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cell's side is a few hundred pixels at most, and at least one here"
    )]
    let pixels = side as u32;
    let data = painter.coverage(sprite, pixels)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a cell's offsets are a few hundred pixels at most"
    )]
    Some(GlyphBitmap {
        width: pixels,
        height: pixels,
        left: ((width - side) / 2.0).round() as i32,
        top: (metrics.ascent - (metrics.height - side) / 2.0).round() as i32,
        format: GlyphFormat::Coverage,
        data,
    })
}

/// Whether `bitmap` has the data its size says and fits in an atlas page.
fn valid(bitmap: &GlyphBitmap, max_side: u32) -> bool {
    let len = (bitmap.width as usize)
        .checked_mul(bitmap.height as usize)
        .and_then(|n| n.checked_mul(bitmap.format.bytes_per_pixel()));
    bitmap.width <= max_side && bitmap.height <= max_side && len == Some(bitmap.data.len())
}

/// The texture format a glyph format is stored in.
fn texture_format(format: GlyphFormat) -> wgpu::TextureFormat {
    match format {
        GlyphFormat::Coverage => wgpu::TextureFormat::R8Unorm,
        // CoreGraphics draws emoji in sRGB.
        GlyphFormat::Color => wgpu::TextureFormat::Rgba8UnormSrgb,
    }
}

/// Hashes a glyph's key, a few small integers, as rustc's Fx hash does: a rotate, a xor and
/// a multiply for each. Every drawn glyph is looked up once a frame, and SipHash took most of
/// that. Flooding is no concern: the keys are glyph ids of the fonts loaded and marks of oso's
/// own, so there are at most a few times 65,536 of them, whatever text is shown.
#[derive(Default, Clone, Copy)]
struct KeyHasher(u64);

impl KeyHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u16(&mut self, n: u16) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_isize(&mut self, n: isize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Rasterized glyphs in GPU textures, keyed by what they draw: a font's glyph or a mark.
pub(crate) struct GlyphAtlas {
    coverage: Page,
    color: Page,
    /// `None` for glyphs that draw nothing (spaces) or did not fit, so they
    /// are not rasterized again.
    glyphs: HashMap<GlyphRef, Option<AtlasGlyph>, BuildHasherDefault<KeyHasher>>,
    /// The marks drawn as images.
    sprites: Painter,
    max_side: u32,
    /// Bumped whenever a texture is replaced, so bind groups are rebuilt.
    generation: u64,
    /// Glyphs rasterized since the atlas was created, for tests and logs.
    rasterized: u64,
    /// Whether a glyph did not fit since the last [`Self::take_full`].
    full: bool,
    /// Glyphs rasterized but not uploaded yet.
    pending: Vec<Pending>,
    /// Scratch space for uploading a run of glyphs.
    staging: Vec<u8>,
}

impl GlyphAtlas {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let max_side = device.limits().max_texture_dimension_2d.min(MAX_SIDE);
        let side = INITIAL_SIDE.min(max_side);
        Self {
            coverage: Page::new(device, GlyphFormat::Coverage, side),
            color: Page::new(device, GlyphFormat::Color, side),
            glyphs: HashMap::default(),
            sprites: Painter::default(),
            max_side,
            generation: 0,
            rasterized: 0,
            full: false,
            pending: Vec::new(),
            staging: Vec::new(),
        }
    }

    pub(crate) fn coverage_view(&self) -> &wgpu::TextureView {
        &self.coverage.view
    }

    pub(crate) fn color_view(&self) -> &wgpu::TextureView {
        &self.color.view
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn rasterized(&self) -> u64 {
        self.rasterized
    }

    /// Whether a glyph did not fit, even at the largest size, since the last
    /// call. The caller clears the atlas and draws the frame again, so a
    /// full atlas never leaves glyphs invisible for good.
    pub(crate) fn take_full(&mut self) -> bool {
        std::mem::take(&mut self.full)
    }

    /// Forgets every glyph, for when the text system's fonts change. The
    /// textures are kept and refilled.
    pub(crate) fn clear(&mut self) {
        self.glyphs.clear();
        self.pending.clear();
        self.coverage.packer.clear();
        self.color.packer.clear();
    }

    /// The cached glyph for `key`, rasterizing it on first use if
    /// `budget` allows. `None` if it draws nothing, or must wait for a
    /// later frame. Call [`Self::flush`] before drawing. `system` is the one that shaped it:
    /// the scaled line's for a scaled key (ADR 0246).
    pub(crate) fn get(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        system: &mut dyn TextSystem,
        key: GlyphRef,
        budget: &mut RasterBudget,
    ) -> Option<AtlasGlyph> {
        if let Some(&cached) = self.glyphs.get(&key) {
            return cached;
        }
        if !budget.take() {
            return None;
        }
        // A scaled line's glyph or mark comes with the scaled system (ADR 0246).
        let bitmap = match key {
            GlyphRef::Font(key) | GlyphRef::ScaledFont(key) => system.rasterize(key),
            GlyphRef::Sprite(sprite, cells) | GlyphRef::ScaledSprite(sprite, cells) => {
                sprite_bitmap(&mut self.sprites, system.metrics(), sprite, cells)
            }
            GlyphRef::Cell(shape) | GlyphRef::ScaledCell(shape) => shape.bitmap(system.metrics()),
        };
        self.rasterized += 1;
        let entry = match bitmap {
            Some(bitmap) if valid(&bitmap, self.max_side) => {
                match self.insert(device, queue, bitmap) {
                    Some(entry) => Some(entry),
                    // Not cached: it may fit once the atlas is cleared.
                    None => {
                        self.full = true;
                        return None;
                    }
                }
            }
            // Empty, or a bitmap the atlas cannot hold.
            _ => None,
        };
        self.glyphs.insert(key, entry);
        entry
    }

    fn insert(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bitmap: GlyphBitmap,
    ) -> Option<AtlasGlyph> {
        let max_side = self.max_side;
        let page = match bitmap.format {
            GlyphFormat::Coverage => &mut self.coverage,
            GlyphFormat::Color => &mut self.color,
        };
        let mut grew = false;
        let uv = loop {
            if let Some(uv) = page.packer.allocate(bitmap.width, bitmap.height) {
                break Some(uv);
            }
            if !page.grow(device, queue, max_side) {
                log::warn!("glyph atlas ({:?}) is full; glyph not drawn", bitmap.format);
                break None;
            }
            grew = true;
        };
        if grew {
            self.generation += 1;
        }
        let uv = uv?;
        let entry = AtlasGlyph {
            format: bitmap.format,
            uv,
            size: [bitmap.width, bitmap.height],
            left: bitmap.left,
            top: bitmap.top,
        };
        self.pending.push(Pending {
            format: bitmap.format,
            uv,
            bitmap,
        });
        Some(entry)
    }

    /// Uploads the glyphs rasterized since the last flush. Glyphs placed
    /// side by side on one shelf go up in one write: the space between and
    /// below them belongs to no other glyph. Returns the bytes written.
    pub(crate) fn flush(&mut self, queue: &wgpu::Queue) -> u64 {
        if self.pending.is_empty() {
            return 0;
        }
        let mut bytes = 0;
        let mut pending = std::mem::take(&mut self.pending);
        pending.sort_by_key(|p| (p.format == GlyphFormat::Color, p.uv[1], p.uv[0]));
        for run in runs(&pending) {
            let first = &run[0];
            let page = match first.format {
                GlyphFormat::Coverage => &self.coverage,
                GlyphFormat::Color => &self.color,
            };
            let bpp = first.format.bytes_per_pixel();
            let width = run.iter().map(|p| p.bitmap.width).sum::<u32>();
            let height = run.iter().map(|p| p.bitmap.height).max().unwrap_or(0);
            let row = width as usize * bpp;
            self.staging.clear();
            self.staging.resize(row * height as usize, 0);
            let mut x = 0;
            for p in run {
                let glyph_row = p.bitmap.width as usize * bpp;
                for (y, line) in p.bitmap.data.chunks_exact(glyph_row.max(1)).enumerate() {
                    let at = y * row + x;
                    self.staging[at..at + glyph_row].copy_from_slice(line);
                }
                x += glyph_row;
            }
            page.upload(queue, first.uv, [width, height], &self.staging);
            bytes += self.staging.len() as u64;
        }
        pending.clear();
        self.pending = pending;
        bytes
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{KeyHasher, Pending, RasterBudget, ShelfPacker, runs, sprite_bitmap, valid};
    use crate::sprite::{CellShape, GlyphRef, Painter, Sprite};
    use oso_platform::text::{CellMetrics, FontId, GlyphBitmap, GlyphFormat, GlyphId, GlyphKey};
    use proptest::prelude::*;

    fn overlaps(a: ([u32; 2], [u32; 2]), b: ([u32; 2], [u32; 2])) -> bool {
        let ((ax, ay), (aw, ah)) = ((a.0[0], a.0[1]), (a.1[0], a.1[1]));
        let ((bx, by), (bw, bh)) = ((b.0[0], b.0[1]), (b.1[0], b.1[1]));
        ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
    }

    #[test]
    fn a_mark_is_the_largest_square_its_cells_hold_centred_in_the_row() {
        let metrics = CellMetrics {
            width: 8.4,
            height: 17.0,
            ascent: 13.0,
            descent: 4.0,
            above: 0.0,
            below: 0.0,
        };
        let mut painter = Painter::default();
        // One cell: as wide as the cell, centred down the row.
        let one = sprite_bitmap(&mut painter, metrics, Sprite::Done, 1).unwrap();
        assert_eq!((one.width, one.height, one.left), (8, 8, 0));
        // Its top is 4.5 px below the row's, so 8.5 px above the baseline.
        assert_eq!(one.top, 9);
        assert!(valid(&one, 64));
        // Two cells: 1.6 of them, centred across and down.
        let two = sprite_bitmap(&mut painter, metrics, Sprite::Done, 2).unwrap();
        assert_eq!((two.width, two.left, two.top), (13, 2, 11));
        // A mark with room for a space after it: a pixel clear at least of either side, so it
        // never meets the next character (ADR 0231).
        assert!(two.left >= 1 && (two.left as f32 + two.width as f32) <= 2.0 * metrics.width - 1.0);
        // No room: nothing.
        let none = CellMetrics {
            width: 0.5,
            ..metrics
        };
        assert!(sprite_bitmap(&mut painter, none, Sprite::Done, 1).is_none());
    }

    /// A box character's shape covers its row from top to bottom, at the size of the cell however
    /// tall the row is for its font, so that it meets the rows above and below.
    #[test]
    fn a_shape_is_the_size_of_its_cell_and_over_it() {
        let tall = CellMetrics {
            width: 9.0,
            height: 26.0,
            ascent: 18.0,
            descent: 8.0,
            above: 0.0,
            below: 0.0,
        };
        let shape = CellShape::of('│').unwrap();
        let line = shape.bitmap(tall).unwrap();
        assert_eq!(
            (line.width, line.height, line.left, line.top),
            (9, 26, 0, 18)
        );
        assert!(valid(&line, 64));
        // A line of 26 / 16 px is two whole ones, in every row.
        for row in line.data.chunks_exact(9) {
            assert_eq!(row.iter().filter(|&&pixel| pixel == u8::MAX).count(), 2);
        }
        let none = CellMetrics { width: 0.5, ..tall };
        assert!(shape.bitmap(none).is_none());
    }

    #[test]
    fn first_glyph_goes_top_left() {
        let mut p = ShelfPacker::new(64, 64);
        assert_eq!(p.allocate(10, 12), Some([0, 0]));
    }

    #[test]
    fn similar_glyphs_share_a_shelf() {
        let mut p = ShelfPacker::new(64, 64);
        assert_eq!(p.allocate(10, 12), Some([0, 0]));
        assert_eq!(p.allocate(10, 11), Some([10, 0]));
        assert_eq!(p.allocate(10, 12), Some([20, 0]));
    }

    #[test]
    fn much_shorter_glyph_starts_a_new_shelf() {
        let mut p = ShelfPacker::new(64, 64);
        p.allocate(10, 30);
        assert_eq!(p.allocate(10, 5), Some([0, 30]));
    }

    #[test]
    fn full_shelf_starts_a_new_one() {
        let mut p = ShelfPacker::new(32, 64);
        p.allocate(20, 10);
        assert_eq!(p.allocate(20, 10), Some([0, 10]));
    }

    #[test]
    fn full_atlas_refuses() {
        let mut p = ShelfPacker::new(16, 16);
        assert!(p.allocate(16, 16).is_some());
        assert_eq!(p.allocate(1, 1), None);
        assert_eq!(p.allocate(17, 1), None, "wider than the atlas");
        assert_eq!(p.allocate(0, 4), None, "empty");
    }

    #[test]
    fn growing_keeps_allocations_and_adds_room() {
        let mut p = ShelfPacker::new(16, 16);
        assert_eq!(p.allocate(16, 16), Some([0, 0]));
        assert_eq!(p.allocate(16, 16), None);
        p.grow(32, 32);
        let next = p.allocate(16, 16).unwrap();
        assert!(!overlaps(([0, 0], [16, 16]), (next, [16, 16])));
    }

    #[test]
    fn bitmaps_must_match_their_size() {
        let bitmap = |width, height, format, len| GlyphBitmap {
            width,
            height,
            left: 0,
            top: 0,
            format,
            data: vec![0; len],
        };
        assert!(valid(&bitmap(3, 2, GlyphFormat::Coverage, 6), 64));
        assert!(valid(&bitmap(3, 2, GlyphFormat::Color, 24), 64));
        assert!(!valid(&bitmap(3, 2, GlyphFormat::Color, 6), 64));
        assert!(!valid(&bitmap(3, 2, GlyphFormat::Coverage, 7), 64));
        assert!(!valid(&bitmap(65, 1, GlyphFormat::Coverage, 65), 64));
        assert!(!valid(
            &bitmap(u32::MAX, u32::MAX, GlyphFormat::Color, 0),
            64
        ));
    }

    #[test]
    fn huge_requests_are_refused_without_overflow() {
        let mut p = ShelfPacker::new(64, 64);
        p.allocate(10, 10);
        assert_eq!(p.allocate(10, u32::MAX), None);
        assert_eq!(p.allocate(u32::MAX, 10), None);
        assert!(p.allocate(10, 10).is_some());
    }

    fn pending(format: GlyphFormat, uv: [u32; 2], width: u32) -> Pending {
        Pending {
            format,
            uv,
            bitmap: GlyphBitmap {
                width,
                height: 4,
                left: 0,
                top: 0,
                format,
                data: vec![0; (width * 4) as usize * format.bytes_per_pixel()],
            },
        }
    }

    #[test]
    fn neighbors_on_a_shelf_upload_together() {
        use GlyphFormat::{Color, Coverage};
        let glyphs = [
            pending(Coverage, [0, 0], 5),
            pending(Coverage, [5, 0], 3),
            pending(Coverage, [10, 0], 2),
            pending(Coverage, [0, 8], 4),
            pending(Color, [12, 8], 4),
        ];
        let lens: Vec<usize> = runs(&glyphs).map(<[_]>::len).collect();
        assert_eq!(lens, [2, 1, 1, 1], "a gap, a new shelf, another format");
    }

    #[test]
    fn the_raster_budget_runs_out_and_says_so() {
        let mut budget = RasterBudget::new(2);
        assert!(budget.take() && budget.take());
        assert!(!budget.exhausted);
        assert!(!budget.take());
        assert!(budget.exhausted);
    }

    /// The key hasher tells apart every glyph of a few fonts, both scales, every mark at a few
    /// widths and every shape of a cell, so the atlas's map gets no collisions from them.
    #[test]
    fn every_glyph_key_hashes_apart() {
        use std::hash::{BuildHasher, BuildHasherDefault};
        let hasher = BuildHasherDefault::<KeyHasher>::default();
        let mut keys = Vec::new();
        for font in 0..4 {
            for glyph in 0..=u16::MAX {
                let key = GlyphKey {
                    font: FontId(font),
                    glyph: GlyphId(glyph),
                };
                keys.extend([GlyphRef::Font(key), GlyphRef::ScaledFont(key)]);
            }
        }
        let marks = [Sprite::FoldOpen, Sprite::Alert, Sprite::Placeholder];
        for sprite in marks.into_iter().chain((0..10).map(Sprite::Spinner)) {
            for cells in 1..4 {
                keys.extend([
                    GlyphRef::Sprite(sprite, cells),
                    GlyphRef::ScaledSprite(sprite, cells),
                ]);
            }
        }
        for shape in ('\u{2500}'..='\u{259F}').filter_map(CellShape::of) {
            keys.extend([GlyphRef::Cell(shape), GlyphRef::ScaledCell(shape)]);
        }
        let mut hashes: Vec<u64> = keys.iter().map(|key| hasher.hash_one(key)).collect();
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), keys.len());
    }

    #[test]
    fn past_its_time_the_budget_keeps_only_its_floor() {
        let mut budget = RasterBudget::until(2, Instant::now());
        assert!(budget.take() && budget.take());
        assert!(!budget.exhausted);
        assert!(!budget.take());
        assert!(budget.exhausted);
    }

    #[test]
    fn before_its_time_the_budget_goes_past_its_floor() {
        let later = Instant::now() + Duration::from_secs(3600);
        let mut budget = RasterBudget::until(2, later);
        assert!((0..100).all(|_| budget.take()));
        assert!(!budget.exhausted);
    }

    #[test]
    fn clear_frees_everything() {
        let mut p = ShelfPacker::new(16, 16);
        p.allocate(16, 16);
        p.clear();
        assert_eq!(p.allocate(16, 16), Some([0, 0]));
    }

    proptest! {
        /// Whatever the sizes, allocations stay inside the atlas and never
        /// overlap, also across a grow.
        #[test]
        fn allocations_never_overlap_and_stay_inside(
            sizes in prop::collection::vec((1u32..40, 1u32..40), 1..300),
            grow_at in 0usize..300,
        ) {
            let mut p = ShelfPacker::new(128, 128);
            let mut side = 128;
            let mut placed: Vec<([u32; 2], [u32; 2])> = Vec::new();
            for (i, &(w, h)) in sizes.iter().enumerate() {
                if i == grow_at {
                    side = 256;
                    p.grow(side, side);
                }
                let Some(corner) = p.allocate(w, h) else {
                    continue;
                };
                prop_assert!(corner[0] + w <= side && corner[1] + h <= side);
                for &other in &placed {
                    prop_assert!(!overlaps((corner, [w, h]), other));
                }
                placed.push((corner, [w, h]));
            }
        }
    }
}
