//! The text system: font loading, shaping and glyph rasterizing, behind one
//! trait (ADR 0005, ADR 0036).
//!
//! Must not depend on: `control`, `oso-core` or the GPU.
//!
//! - macOS uses CoreText.
//! - Other systems have no backend yet: [`load`] reports
//!   [`TextError::Unsupported`] and callers fall back to [`NullTextSystem`],
//!   which draws no text (ADR 0003, Tier 2).
//!
//! All sizes are in physical pixels: fonts are loaded at the point size times
//! the window's scale factor, so glyphs are rasterized at the resolution they
//! are shown at.
//!
//! A text system reports which cluster of the text each glyph draws and
//! where the font puts it. Placing glyphs on the cell grid is left to the
//! caller (`oso-render`), which takes cell widths from the display model, so
//! that drawing and cursor motion agree on every cluster whatever the
//! backend.

#[cfg(target_os = "macos")]
mod coretext;

use std::fmt;

/// A font to load: families in order of preference, and a size in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontRequest<'a> {
    /// Family names, tried in order. The first one installed is used.
    pub families: &'a [&'a str],
    /// The size in points; one point is `scale` physical pixels.
    pub size_pt: f32,
    /// A row's height as a multiple of the size, within [`LINE_HEIGHTS`], or `None` for the
    /// font's own line. A row is never less than the font's own line (ADR 0324).
    pub line_height: Option<f32>,
    /// Whether the family's fonts join characters by their own rules, as some draw `=>` as an
    /// arrow. Fallback fonts always follow theirs (ADR 0339).
    pub ligatures: bool,
}

/// The line heights accepted, as multiples of the font size. Others are clamped into it.
pub const LINE_HEIGHTS: std::ops::RangeInclusive<f32> = 1.0..=2.0;

/// The font sizes accepted, in points. Others are clamped into it.
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 4.0..=256.0;

/// `size_pt` clamped to [`FONT_SIZES`]; the default size for NaN.
fn font_size(size_pt: f32) -> f32 {
    if size_pt.is_nan() {
        13.0
    } else {
        size_pt.clamp(*FONT_SIZES.start(), *FONT_SIZES.end())
    }
}

/// A window scale factor clamped to what displays use; 1 for NaN.
fn display_scale(scale: f64) -> f64 {
    if scale.is_nan() {
        1.0
    } else {
        scale.clamp(0.5, 8.0)
    }
}

/// The size of one cell of the monospace grid, in physical pixels.
///
/// `width` and `height` are whole pixels, so every cell starts on a pixel
/// boundary and glyphs stay crisp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    /// Width of a half-width cell.
    pub width: f32,
    /// Height of a row.
    pub height: f32,
    /// Distance from the top of a row down to the baseline, in whole pixels.
    pub ascent: f32,
    /// Distance from the baseline down to the bottom of a row.
    pub descent: f32,
    /// What a row has above the font's own line, in its `height` and `ascent`.
    pub above: f32,
    /// What a row has below the font's own line, in its `height` and `descent`.
    pub below: f32,
}

impl CellMetrics {
    /// Metrics estimated from the font size alone, for when no font is
    /// loaded: a monospace cell is about 0.6 em wide and 1.2 em tall.
    pub fn estimate(size_pt: f32, scale: f64) -> Self {
        let em = font_size(size_pt) * display_scale(scale) as f32;
        let width = (em * 0.6).round().max(1.0);
        let height = (em * 1.2).ceil().max(1.0);
        let ascent = (em * 0.95).round().min(height);
        Self {
            width,
            height,
            ascent,
            descent: height - ascent,
            above: 0.0,
            below: 0.0,
        }
    }

    /// These metrics, of a font `size` pixels large, with rows `line_height` times that tall
    /// in whole pixels: what they have over the font's own line goes half above it and half
    /// below, an odd pixel below. Unchanged without a line height, or where the font's own line
    /// is as tall.
    fn with_line_height(self, size: f32, line_height: Option<f32>) -> Self {
        let Some(times) = line_height.filter(|times| times.is_finite()) else {
            return self;
        };
        let times = times.clamp(*LINE_HEIGHTS.start(), *LINE_HEIGHTS.end());
        let extra = ((size * times).round() - self.height).max(0.0);
        let above = (extra / 2.0).floor();
        let below = extra - above;
        Self {
            height: self.height + extra,
            ascent: self.ascent + above,
            descent: self.descent + below,
            above: self.above + above,
            below: self.below + below,
            ..self
        }
    }

    /// One point of what oso draws, such as a corner's radius or a thin line, in pixels: the
    /// height of the font's own line over 16, so it follows the font's size and the display's
    /// scale, and a taller row makes nothing thicker or rounder.
    pub fn point(&self) -> f32 {
        (self.height - self.above - self.below) / 16.0
    }
}

/// A font loaded by a text system: the primary font or a fallback font
/// chosen while shaping. Valid only for the text system that returned it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(pub u16);

/// A glyph index within one font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphId(pub u16);

/// Identifies a rasterized glyph: what a glyph cache is keyed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphKey {
    pub font: FontId,
    pub glyph: GlyphId,
}

/// One glyph of a shaped row, as the font places it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedGlyph {
    pub key: GlyphKey,
    /// Byte offset in the row's text where the glyph's cluster starts.
    pub cluster: u32,
    /// Pen position from the row's origin, in pixels; y grows upwards.
    pub x: f32,
    pub y: f32,
    /// Horizontal advance in pixels.
    pub advance: f32,
}

/// How a glyph bitmap stores its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphFormat {
    /// One byte of coverage per pixel, tinted with the text color.
    Coverage,
    /// Four bytes per pixel, RGBA with premultiplied alpha, drawn as is
    /// (color emoji).
    Color,
}

impl GlyphFormat {
    /// Bytes per pixel.
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Coverage => 1,
            Self::Color => 4,
        }
    }
}

/// A rasterized glyph. Rows run top to bottom with no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphBitmap {
    pub width: u32,
    pub height: u32,
    /// From the pen position right to the bitmap's left edge.
    pub left: i32,
    /// From the baseline up to the bitmap's top edge.
    pub top: i32,
    pub format: GlyphFormat,
    /// `width * height * format.bytes_per_pixel()` bytes.
    pub data: Vec<u8>,
}

/// Why a text system could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// This OS has no text backend yet.
    Unsupported,
    /// None of the requested families is installed.
    NoFont,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("text rendering is not supported on this OS yet"),
            Self::NoFont => f.write_str("none of the requested fonts is installed"),
        }
    }
}

impl std::error::Error for TextError {}

/// The style text is shaped in: the regular, bold, italic or bold italic font of the primary
/// font's family. A style's glyphs may have other advances; the cells of the grid are the
/// regular font's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FontStyle {
    #[default]
    Regular,
    Bold,
    Italic,
    /// Bold and italic, as Org's emphasis inside strong text (ADR 0228).
    BoldItalic,
}

/// Shapes and rasterizes text in one primary font, with OS font fallback.
///
/// Used on the UI thread. Shaping a row and rasterizing a glyph are short
/// CPU work; callers cache their results, so neither runs again for text
/// that has not changed.
pub trait TextSystem {
    /// The cell grid of the primary font.
    fn metrics(&self) -> CellMetrics;

    /// Whether the primary font is monospaced: every printable ASCII character it has is as wide
    /// as its `M`. The cells are as wide as `M` either way, and in a font that is not, each
    /// letter is centered in its cell (ADR 0337). Reads the font, so ask once, not per frame.
    fn monospaced(&self) -> bool {
        true
    }

    /// Shapes one row of text into `out`, replacing its contents. Each glyph
    /// names the cluster it draws, and the caller places it by that, so the
    /// row reads in the logical order of the text whatever the script. The
    /// glyphs need not come in that order: within a run of a right-to-left
    /// script they come in the opposite order, and runs of one direction can
    /// come together. No character is shown as its mirrored form, and right-to-left
    /// scripts are still shaped with their direction, so that their marks and
    /// joining work (ADR 0066). Characters the primary font lacks come from
    /// fallback fonts. Line breaks and tabs are not handled: the caller passes
    /// one row of text.
    ///
    /// The whole text is shaped in `style`. A family without it is shaped regular, and so is
    /// what a fallback font has no such style for: no style is synthesized. A style's font is
    /// made when it is first asked for.
    fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>);

    /// Rasterizes a glyph from [`Self::shape`]. `None` for glyphs that draw
    /// nothing, such as a space, and for keys this system did not return.
    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap>;
}

/// Loads the first installed family of `request` at `scale` physical pixels
/// per point.
///
/// This reads font files, so it is done once at startup and when the scale
/// factor changes, not per frame.
pub fn load(request: &FontRequest<'_>, scale: f64) -> Result<Box<dyn TextSystem>, TextError> {
    #[cfg(target_os = "macos")]
    {
        coretext::CoreTextSystem::load(request, scale)
            .map(|system| Box::new(system) as Box<dyn TextSystem>)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (request, scale);
        Err(TextError::Unsupported)
    }
}

/// The installed families whose font has every printable ASCII character, each as wide as its
/// `M`, in the system's order for a list a person reads (ADR 0338). None where no text backend
/// exists.
///
/// This reads every installed family's font, tens of milliseconds or more: call it off the UI
/// thread.
pub fn monospaced_families() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        coretext::families::monospaced_families()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// Whether a font of the family named `family` is installed; never where no text backend
/// exists. It may read the font, so call it off the UI thread.
pub fn is_installed(family: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        coretext::families::is_installed(family)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = family;
        false
    }
}

/// Calls `tell` whenever the installed fonts change, for as long as this process lives, on the
/// thread the system tells it on: the main one, while its run loop runs (ADR 0377). Call it
/// once.
#[cfg(target_os = "macos")]
pub fn on_fonts_changed(tell: Box<dyn Fn() + Send + Sync>) {
    coretext::changes::on_fonts_changed(tell);
}

/// A text system that shapes nothing: for systems without a backend, or
/// when no font could be loaded. The grid still has cells, so a cursor can
/// be drawn.
#[derive(Debug, Clone, Copy)]
pub struct NullTextSystem {
    metrics: CellMetrics,
}

impl NullTextSystem {
    /// A grid with cells estimated from the font size and line height `request` asks for.
    pub fn new(request: &FontRequest<'_>, scale: f64) -> Self {
        let size = font_size(request.size_pt) * display_scale(scale) as f32;
        Self {
            metrics: CellMetrics::estimate(request.size_pt, scale)
                .with_line_height(size, request.line_height),
        }
    }
}

impl TextSystem for NullTextSystem {
    fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    fn shape(&mut self, _text: &str, _style: FontStyle, out: &mut Vec<ShapedGlyph>) {
        out.clear();
    }

    fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST: FontRequest<'static> = FontRequest {
        families: &["Menlo"],
        size_pt: 13.0,
        line_height: None,
        ligatures: false,
    };

    #[test]
    fn estimated_cells_are_whole_pixels() {
        for scale in [1.0, 1.5, 2.0] {
            let m = CellMetrics::estimate(13.0, scale);
            assert_eq!(m.width, m.width.round());
            assert_eq!(m.height, m.height.round());
            assert_eq!(m.ascent + m.descent, m.height);
            assert!(m.width >= 1.0 && m.ascent <= m.height);
        }
    }

    #[test]
    fn estimated_cells_scale_with_the_display() {
        let one = CellMetrics::estimate(13.0, 1.0);
        let two = CellMetrics::estimate(13.0, 2.0);
        assert!(two.width > one.width && two.height > one.height);
    }

    #[test]
    fn odd_sizes_are_clamped() {
        for (size, scale) in [
            (f32::NAN, 1.0),
            (-5.0, 1.0),
            (1e30, 1.0),
            (13.0, f64::NAN),
            (13.0, 1e30),
            (f32::INFINITY, f64::INFINITY),
        ] {
            let m = CellMetrics::estimate(size, scale);
            assert!(m.width.is_finite() && m.width >= 1.0, "{size} {scale}");
            assert!(m.height <= 256.0 * 8.0 * 1.2 + 1.0, "{size} {scale}");
        }
    }

    /// Without a line height a row is the font's own line, and a taller one parts what it has
    /// over that above and below, so the text stays in its middle (ADR 0324).
    #[test]
    fn a_line_height_adds_above_and_below_the_font_s_own_line_and_never_takes_away() {
        let own = CellMetrics {
            width: 8.0,
            height: 16.0,
            ascent: 12.0,
            descent: 4.0,
            above: 0.0,
            below: 0.0,
        };
        assert_eq!(own.with_line_height(13.0, None), own);
        let tall = own.with_line_height(13.0, Some(1.5));
        assert_eq!((tall.height, tall.above, tall.below), (20.0, 2.0, 2.0));
        assert_eq!((tall.ascent, tall.descent, tall.width), (14.0, 6.0, 8.0));
        assert_eq!(tall.point(), own.point());
        // 16.9 is 17: the odd pixel goes below.
        let odd = own.with_line_height(13.0, Some(1.3));
        assert_eq!((odd.height, odd.above, odd.below), (17.0, 0.0, 1.0));
        for small in [0.1, 1.0, 1.2] {
            assert_eq!(own.with_line_height(13.0, Some(small)), own, "{small}");
        }
        assert_eq!(own.with_line_height(13.0, Some(f32::NAN)), own);
        assert_eq!(own.with_line_height(13.0, Some(9.0)).height, 26.0);
    }

    #[test]
    fn null_system_shapes_nothing() {
        let mut system = NullTextSystem::new(&REQUEST, 2.0);
        let mut out = vec![ShapedGlyph {
            key: GlyphKey {
                font: FontId(0),
                glyph: GlyphId(1),
            },
            cluster: 0,
            x: 0.0,
            y: 0.0,
            advance: 8.0,
        }];
        for style in [
            FontStyle::Regular,
            FontStyle::Bold,
            FontStyle::Italic,
            FontStyle::BoldItalic,
        ] {
            system.shape("abc", style, &mut out);
            assert!(out.is_empty());
        }
        assert_eq!(
            system.rasterize(GlyphKey {
                font: FontId(0),
                glyph: GlyphId(1)
            }),
            None
        );
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn other_systems_are_unsupported() {
        assert_eq!(load(&REQUEST, 1.0).err(), Some(TextError::Unsupported));
    }
}
