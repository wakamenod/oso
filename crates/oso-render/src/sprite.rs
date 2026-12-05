//! Marks drawn as images (ADR 0231, step 2): the SVGs oso draws some one-cell marks with in
//! place of their characters, such as `*Spaces*`' state marks and spinner and a fold's
//! placeholder, which characters a view draws so, and their coverage at a size.
//!
//! Must not depend on: anything else in this crate; it knows SVGs, characters and pixels.
//!
//! - The SVGs are oso's own, embedded in the binary. Nothing else reaches the parser: an SVG
//!   file is decoded in the image helper, never in oso's process (ADR 0231).
//! - Only a subset is drawn: groups, and paths with a solid fill or stroke. [`supported`] says
//!   whether a tree keeps to it, and a test checks that every mark does.
//! - A mark is coverage, tinted by its face as a glyph is, so an SVG's colours are ignored.
//! - The buffer's text keeps the character: only drawing changes, so copying, search and
//!   agents see the same text.

use oso_platform::text::GlyphKey;
use tiny_skia::{FillRule, Paint, PixmapMut, Transform};

/// A mark drawn as an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sprite {
    /// `▾`: an open fold of `*Spaces*`.
    FoldOpen,
    /// `▸`: a closed fold of `*Spaces*`.
    FoldClosed,
    /// `⚠`: a session that needs the person.
    Alert,
    /// `✗`: a session that failed.
    Failed,
    /// `▶`: a working session, standing still.
    Working,
    /// `◆`: a session ready for review.
    Review,
    /// `●`: a session done.
    Done,
    /// `○`: an idle session.
    Idle,
    /// `■`: a stopped session.
    Stopped,
    /// One of the spinner's ten frames, from 0, as its Braille characters `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`
    /// come (ADR 0131, Q12): an arc turned a tenth of a turn a frame.
    Spinner(u8),
    /// `▼`: a fold's placeholder (ADR 0229).
    Placeholder,
}

/// The spinner's frames as characters, in order (ADR 0131, Q12): each draws as
/// [`Sprite::Spinner`] of its index.
pub(crate) const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// Each mark's SVG, by [`Sprite::source`].
const SOURCES: [&[u8]; 11] = [
    include_bytes!("sprite/fold-open.svg"),
    include_bytes!("sprite/fold-closed.svg"),
    include_bytes!("sprite/alert.svg"),
    include_bytes!("sprite/failed.svg"),
    include_bytes!("sprite/working.svg"),
    include_bytes!("sprite/review.svg"),
    include_bytes!("sprite/done.svg"),
    include_bytes!("sprite/idle.svg"),
    include_bytes!("sprite/stopped.svg"),
    include_bytes!("sprite/spinner.svg"),
    include_bytes!("sprite/placeholder.svg"),
];

impl Sprite {
    /// The mark `c` draws as where a view draws its rows' marks as images ([`RowMarks`]), if
    /// it has one.
    pub fn of(c: char) -> Option<Self> {
        Some(match c {
            '▾' => Self::FoldOpen,
            '▸' => Self::FoldClosed,
            '⚠' => Self::Alert,
            '✗' => Self::Failed,
            '▶' => Self::Working,
            '◆' => Self::Review,
            '●' => Self::Done,
            '○' => Self::Idle,
            '■' => Self::Stopped,
            _ => {
                let frame = SPINNER.iter().position(|&frame| frame == c)?;
                Self::Spinner(u8::try_from(frame).ok()?)
            }
        })
    }

    /// The mark `c` draws as in a fold's placeholder, if it has one.
    pub(crate) fn of_placeholder(c: char) -> Option<Self> {
        (c == '▼').then_some(Self::Placeholder)
    }

    /// The index of its SVG in [`SOURCES`].
    fn source(self) -> usize {
        match self {
            Self::FoldOpen => 0,
            Self::FoldClosed => 1,
            Self::Alert => 2,
            Self::Failed => 3,
            Self::Working => 4,
            Self::Review => 5,
            Self::Done => 6,
            Self::Idle => 7,
            Self::Stopped => 8,
            Self::Spinner(_) => 9,
            Self::Placeholder => 10,
        }
    }

    /// How far its SVG is turned, clockwise, in degrees.
    fn turn(self) -> f32 {
        match self {
            Self::Spinner(frame) => 360.0 * f32::from(frame) / SPINNER.len() as f32,
            _ => 0.0,
        }
    }
}

/// Which marks of a text view are drawn as images (ADR 0231). None, by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sprites<'a> {
    /// Whether a fold's placeholder `▼` is.
    pub placeholders: bool,
    /// Whether a row's mark is, and which are marks.
    pub row_marks: Option<RowMarks<'a>>,
}

/// A row's mark, as `*Spaces*` has one (ADR 0140): on a line's first row, its first character
/// that is not in `lead`, if that is in `marks` and [`Sprite::of`] has a mark for it. Nothing
/// later on the row is, so a mark in a name stays text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowMarks<'a> {
    /// What a row may begin with before its mark, such as its indent and guides.
    pub lead: &'a str,
    /// The characters that are marks there.
    pub marks: &'a str,
}

/// What a placed glyph draws: a font's glyph, or a mark as wide as `cells` cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GlyphRef {
    Font(GlyphKey),
    Sprite(Sprite, u32),
}

impl GlyphRef {
    /// The font's glyph it is, for tests of shaping, which place no mark.
    #[cfg(test)]
    pub(crate) fn font(self) -> GlyphKey {
        match self {
            Self::Font(key) => key,
            Self::Sprite(..) => panic!("a mark, not a font's glyph"),
        }
    }
}

impl From<GlyphKey> for GlyphRef {
    fn from(key: GlyphKey) -> Self {
        Self::Font(key)
    }
}

/// The marks' trees, each parsed the first time it is drawn.
#[derive(Default)]
pub(crate) struct Painter {
    /// By [`Sprite::source`]: `None` until parsed, then the tree, or `None` for an SVG that
    /// does not parse or keeps to no [`supported`] subset.
    trees: [Option<Option<usvg::Tree>>; SOURCES.len()],
}

impl Painter {
    /// `sprite`'s coverage in a square `side` pixels wide, a byte a pixel, row by row from the
    /// top: its SVG scaled to the square and turned about its middle. `None` for no pixels.
    pub(crate) fn coverage(&mut self, sprite: Sprite, side: u32) -> Option<Vec<u8>> {
        let source = sprite.source();
        let tree = self.trees[source]
            .get_or_insert_with(|| parse(SOURCES[source]))
            .as_ref()?;
        let mut data = vec![
            0;
            usize::try_from(side)
                .ok()?
                .checked_mul(4)?
                .checked_mul(usize::try_from(side).ok()?,)?
        ];
        let mut pixmap = PixmapMut::from_bytes(&mut data, side, side)?;
        let size = tree.size();
        let scale = side as f32 / size.width().max(size.height());
        let middle = side as f32 / 2.0;
        let transform =
            Transform::from_scale(scale, scale).post_rotate_at(sprite.turn(), middle, middle);
        draw(tree.root(), transform, &mut pixmap);
        // Premultiplied RGBA: the alpha is the coverage.
        Some(data.chunks_exact(4).map(|pixel| pixel[3]).collect())
    }
}

/// The tree of one of the marks' SVGs, if it parses and keeps to the subset drawn.
fn parse(svg: &[u8]) -> Option<usvg::Tree> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    supported(tree.root()).then_some(tree)
}

/// Whether `group` holds only what [`draw`] draws: groups with no clip, mask, filter or
/// opacity, and paths painted in a solid colour.
pub(crate) fn supported(group: &usvg::Group) -> bool {
    let plain = group.clip_path().is_none()
        && group.mask().is_none()
        && group.filters().is_empty()
        && group.opacity().get() >= 1.0;
    plain
        && group.children().iter().all(|node| match node {
            usvg::Node::Group(group) => supported(group),
            usvg::Node::Path(path) => {
                path.fill()
                    .is_none_or(|fill| matches!(fill.paint(), usvg::Paint::Color(_)))
                    && path
                        .stroke()
                        .is_none_or(|stroke| matches!(stroke.paint(), usvg::Paint::Color(_)))
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => false,
        })
}

/// Fills and strokes the paths of `group` into `pixmap`, through `transform`.
fn draw(group: &usvg::Group, transform: Transform, pixmap: &mut PixmapMut<'_>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => draw(group, transform, pixmap),
            usvg::Node::Path(path) if path.is_visible() => {
                let at = transform.pre_concat(path.abs_transform());
                if let Some(fill) = path.fill() {
                    let rule = match fill.rule() {
                        usvg::FillRule::NonZero => FillRule::Winding,
                        usvg::FillRule::EvenOdd => FillRule::EvenOdd,
                    };
                    let paint = ink(fill.opacity().get());
                    pixmap.fill_path(path.data(), &paint, rule, at, None);
                }
                if let Some(stroke) = path.stroke() {
                    let paint = ink(stroke.opacity().get());
                    pixmap.stroke_path(path.data(), &paint, &stroke.to_tiny_skia(), at, None);
                }
            }
            _ => {}
        }
    }
}

/// Black at `opacity`, anti-aliased: only its alpha is kept.
fn ink(opacity: f32) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(
        tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, opacity).unwrap_or(tiny_skia::Color::BLACK),
    );
    paint
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mark, the spinner's frames each.
    fn all() -> Vec<Sprite> {
        let mut all = vec![
            Sprite::FoldOpen,
            Sprite::FoldClosed,
            Sprite::Alert,
            Sprite::Failed,
            Sprite::Working,
            Sprite::Review,
            Sprite::Done,
            Sprite::Idle,
            Sprite::Stopped,
            Sprite::Placeholder,
        ];
        all.extend((0..SPINNER.len() as u8).map(Sprite::Spinner));
        all
    }

    #[test]
    fn every_svg_parses_and_keeps_to_the_subset_drawn() {
        for (i, svg) in SOURCES.iter().enumerate() {
            let tree = usvg::Tree::from_data(svg, &usvg::Options::default())
                .unwrap_or_else(|e| panic!("mark {i} does not parse: {e}"));
            assert!(supported(tree.root()), "mark {i} uses more than is drawn");
        }
    }

    #[test]
    fn what_is_drawn_refuses_a_gradient_opacity_a_filter_and_a_clip() {
        let refused = [
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><defs><linearGradient id="g"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#000" stop-opacity="0"/></linearGradient></defs><rect width="9" height="9" fill="url(#g)"/></svg>"##,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><g opacity="0.5"><rect width="9" height="9"/></g></svg>"##,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs><rect width="9" height="9" filter="url(#f)"/></svg>"##,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><defs><clipPath id="c"><rect width="4" height="4"/></clipPath></defs><rect width="9" height="9" clip-path="url(#c)"/></svg>"##,
        ];
        for svg in refused {
            assert!(parse(svg.as_bytes()).is_none(), "{svg}");
        }
        let plain = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><g><rect width="9" height="9"/></g></svg>"##;
        assert!(parse(plain.as_bytes()).is_some());
    }

    #[test]
    fn each_mark_has_ink_inside_its_square_at_one_and_two_times() {
        let mut painter = Painter::default();
        for sprite in all() {
            for side in [8, 17] {
                let coverage = painter.coverage(sprite, side).unwrap();
                assert_eq!(coverage.len(), (side * side) as usize);
                let ink: u32 = coverage.iter().map(|&a| u32::from(a)).sum();
                assert!(ink > 0, "{sprite:?} at {side} px draws nothing");
                // Nothing on the square's edge: the marks keep a margin.
                let last = side as usize - 1;
                for (i, &a) in coverage.iter().enumerate() {
                    let (x, y) = (i % side as usize, i / side as usize);
                    if x == 0 || y == 0 || x == last || y == last {
                        assert!(
                            a < 128,
                            "{sprite:?} at {side} px reaches its edge at {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_spinners_frames_differ_and_keep_the_same_ink() {
        let mut painter = Painter::default();
        let frames: Vec<Vec<u8>> = (0..SPINNER.len() as u8)
            .map(|frame| painter.coverage(Sprite::Spinner(frame), 34).unwrap())
            .collect();
        let ink = |coverage: &[u8]| coverage.iter().map(|&a| f64::from(a)).sum::<f64>();
        let first = ink(&frames[0]);
        for pair in frames.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        for frame in &frames {
            assert!((ink(frame) - first).abs() < first * 0.1);
        }
    }

    #[test]
    fn marks_and_frames_are_found_by_their_characters() {
        assert_eq!(Sprite::of('◆'), Some(Sprite::Review));
        assert_eq!(Sprite::of('⠋'), Some(Sprite::Spinner(0)));
        assert_eq!(Sprite::of('⠏'), Some(Sprite::Spinner(9)));
        assert_eq!(Sprite::of('a'), None);
        // `▼` is a placeholder's, not a row's.
        assert_eq!(Sprite::of('▼'), None);
        assert_eq!(Sprite::of_placeholder('▼'), Some(Sprite::Placeholder));
        assert_eq!(Sprite::of_placeholder('…'), None);
    }
}
