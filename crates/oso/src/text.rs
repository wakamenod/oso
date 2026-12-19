//! The font, loaded through the text system at the size and line height in force (ADR 0324).
//!
//! Must not depend on: `app`, the GPU or buffer text; it only picks the font.

use oso_platform::text::{self, FontRequest, NullTextSystem, TextSystem};

/// Font families tried in order, until configuration exists (ADR 0019).
/// SF Mono is found by name only where it is installed as a font; Menlo
/// ships with every macOS.
pub const FONT_FAMILIES: &[&str] = &["SF Mono", "Menlo"];

/// How much larger a scaled line's font is than the base font: Org's level-1 headings
/// (ADR 0246, PR 6).
pub const HEADING_SCALE: f64 = 1.2;

/// What fonts are loaded for: the text's size and line height (ADR 0324), and the window's
/// scale. Two equal ones give the same cells and glyphs, so fonts are loaded again only when it
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Font {
    /// The size, in tenths of a point.
    pub size: u16,
    /// A row's height as a multiple of the size, in hundredths, or `None` for the font's own
    /// line.
    pub line_height: Option<u16>,
    /// The physical pixels per point, as its bits.
    scale: u64,
}

impl Font {
    /// The font of `size` tenths of a point and `line_height` hundredths of it for a window at
    /// `scale`.
    pub fn new(size: u16, line_height: Option<u16>, scale: f64) -> Self {
        Self {
            size,
            line_height,
            scale: scale.to_bits(),
        }
    }

    /// The physical pixels per point.
    pub fn scale(self) -> f64 {
        f64::from_bits(self.scale)
    }

    /// This font at `scale`.
    pub fn at(self, scale: f64) -> Self {
        Self::new(self.size, self.line_height, scale)
    }
}

/// Loads `font`. Where text cannot be drawn (no backend on this OS, or no font),
/// the grid still exists and nothing is drawn on it.
///
/// Whoever puts the text system it gives in the renderer also gives the editor the renderer's
/// pixel grid, as `app::fonts` does: a window's rows are placed in its cells' height (ADR 0246).
pub fn load(font: Font) -> Box<dyn TextSystem> {
    let request = FontRequest {
        families: FONT_FAMILIES,
        size_pt: f32::from(font.size) / 10.0,
        line_height: font.line_height.map(|times| f32::from(times) / 100.0),
    };
    let scale = font.scale();
    let started = std::time::Instant::now();
    match text::load(&request, scale) {
        Ok(system) => {
            log::debug!(
                "font loaded at {} pt and scale {scale} in {:?}: {:?}",
                request.size_pt,
                started.elapsed(),
                system.metrics()
            );
            system
        }
        Err(e) => {
            log::warn!("{e}; drawing no text");
            Box::new(NullTextSystem::new(&request, scale))
        }
    }
}

/// The base font and a scaled line's, [`HEADING_SCALE`] times as large (ADR 0246): the renderer
/// draws a scaled line's rows with the second, the same font at a scale that many times larger.
pub fn load_both(font: Font) -> (Box<dyn TextSystem>, Box<dyn TextSystem>) {
    (load(font), load(font.at(font.scale() * HEADING_SCALE)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells of `font`: a row's height, the same for a scaled line's, and the row's width.
    fn cells(size: u16, line_height: Option<u16>, scale: f64) -> [f32; 3] {
        let (base, scaled) = load_both(Font::new(size, line_height, scale));
        [
            base.metrics().height,
            scaled.metrics().height,
            base.metrics().width,
        ]
    }

    /// Both ends of the sizes and of the line heights, at two displays' scales, give cells with
    /// room for text, a scaled line's larger.
    #[test]
    fn every_size_and_line_height_gives_cells_on_each_display() {
        for size in [80, 130, 155, 320] {
            for line_height in [None, Some(100), Some(130), Some(200)] {
                let [one, two] = [1.0, 2.0].map(|scale| cells(size, line_height, scale));
                for [height, scaled, width] in [one, two] {
                    let said = format!("{size} {line_height:?}: {height} {scaled} {width}");
                    assert!(width >= 4.0 && height > width && scaled > height, "{said}");
                    assert_eq!(height.fract() + width.fract(), 0.0, "{said}");
                }
                assert!(two[0] > one[0] && two[2] > one[2]);
            }
        }
    }

    /// A larger size and a larger line height are never shorter rows, and a line height no
    /// taller than the font's own line is that line.
    #[test]
    fn rows_grow_with_the_size_and_the_line_height() {
        for scale in [1.0, 2.0] {
            let own = cells(130, None, scale)[0];
            assert_eq!(cells(130, Some(100), scale)[0], own);
            assert!(cells(130, Some(130), scale)[0] > own);
            let heights: Vec<f32> = (80..=320)
                .step_by(10)
                .map(|size| cells(size, Some(130), scale)[0])
                .collect();
            assert!(heights.is_sorted(), "{heights:?}");
        }
    }
}
