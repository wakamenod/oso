//! Marks drawn as images (ADR 0231, step 2): the SVGs oso draws some one-cell marks with in
//! place of their characters, such as `*Spaces*`' state marks and spinner, a fold's
//! placeholder, a read-only buffer's lock, the boxes of an agent's questions (ADR 0310, as
//! amended) and the arrow before the chosen one (ADR 0353), a failure's mark (ADR 0301) and the
//! icons that say what a thing is (ADR 0355), which characters a view draws so, and their coverage
//! at a size.
//!
//! Must not depend on: anything else in this crate; it knows SVGs, characters and pixels.
//!
//! - The marks' SVGs are as released (`licenses/`, `third-party.md`): Lucide's icons, under ISC
//!   and, for those from Feather, MIT (`sprite/lucide/`), a failure's octagon and an error's circle
//!   of Material Design Icons (`sprite/mdi/`) and Octicons' two arrows of what works (`sprite/octicons/`, ADR 0355).
//!   The arrow is oso's own (`sprite/oso/`); the icons' are in `icon`. All are embedded in the
//!   binary. Nothing else reaches the parser: an SVG file is decoded in the image helper, never in
//!   oso's process (ADR 0231).
//! - Only a subset is drawn: groups, and paths with a solid fill or stroke, of any cap and
//!   join. [`supported`] says whether a tree keeps to it, and a test checks that every mark does.
//! - A mark is drawn as large as its square holds its paths, past the blank border Lucide's
//!   grid keeps, and each stroke at least [`THINNEST`] pixels wide, about a font mark's weight:
//!   Lucide's own 2 on its 24 grid is under a pixel in an 8-pixel cell, and reads as grey.
//! - A mark is coverage, tinted by its face as a glyph is, so an SVG's colours are ignored.
//! - The buffer's text keeps the character: only drawing changes, so copying, search and
//!   agents see the same text.
//! - Box drawing and block elements are drawn as shapes the size of their cell, in every row
//!   ([`cells`]).

use oso_platform::text::GlyphKey;
use tiny_skia::{FillRule, Paint, PixmapMut, Transform};

mod cells;
mod icon;
mod mark;

pub(crate) use cells::CellShape;
use icon::ICONS;
pub use icon::Icon;
pub(crate) use mark::sprite_bitmap;

/// A mark drawn as an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sprite {
    /// `▾`: an open fold of `*Spaces*`.
    FoldOpen,
    /// `▸`: a closed fold of `*Spaces*`.
    FoldClosed,
    /// `⚠`: a session that needs the person.
    Alert,
    /// `✗`: a session or a call that failed.
    Failed,
    /// `▶`: a working session, standing still, or `…`, a call or thinking under way.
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
    /// come (ADR 0131, Q12): two arrows in a circle, turned a tenth of a turn a frame.
    Spinner(u8),
    /// `▼`: a fold's placeholder (ADR 0229).
    Placeholder,
    /// `%`: a read-only buffer, in a header's pill (ADR 0300).
    Lock,
    /// `○`: an option not taken, where one is taken, in an agent's questions (ADR 0310, as
    /// amended).
    Unpicked,
    /// `●`: the option taken, where one is taken.
    Picked,
    /// `☐`: an option not taken, where several may be.
    Unchecked,
    /// `☑`: an option taken, where several may be.
    Checked,
    /// `›`: the arrow before the option the mark is on, there (ADR 0353).
    Pointer,
    /// `✕`: a message that says something failed, on the echo row or in a toast (ADR 0301): a
    /// circle nine tenths of its row high.
    Error,
    /// `↓`: a transcript's rows below its view, in the pill that goes to its end (ADR 0308, as
    /// amended).
    Below,
    /// What a thing is: a file's language, a directory, a web page (ADR 0355).
    Icon(Icon),
}

/// The spinner's frames as characters, in order (ADR 0131, Q12): each draws as
/// [`Sprite::Spinner`] of its index.
pub(crate) const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// Each mark's SVG, by [`Sprite::source`].
const SOURCES: [&[u8]; 18] = [
    include_bytes!("sprite/lucide/chevron-down.svg"),
    include_bytes!("sprite/lucide/chevron-right.svg"),
    include_bytes!("sprite/lucide/triangle-alert.svg"),
    include_bytes!("sprite/mdi/close-octagon-outline.svg"),
    include_bytes!("sprite/octicons/sync-16.svg"),
    include_bytes!("sprite/octicons/git-pull-request-16.svg"),
    include_bytes!("sprite/mdi/bell-outline.svg"),
    include_bytes!("sprite/mdi/coffee-outline.svg"),
    include_bytes!("sprite/mdi/stop-circle-outline.svg"),
    include_bytes!("sprite/octicons/sync-16.svg"),
    include_bytes!("sprite/lucide/lock.svg"),
    include_bytes!("sprite/lucide/circle.svg"),
    include_bytes!("sprite/lucide/disc.svg"),
    include_bytes!("sprite/lucide/square.svg"),
    include_bytes!("sprite/lucide/square-check.svg"),
    include_bytes!("sprite/mdi/alert-circle-outline.svg"),
    include_bytes!("sprite/lucide/arrow-down.svg"),
    include_bytes!("sprite/oso/pointer.svg"),
];

impl Sprite {
    /// A mark of a shaped row that turns, whose step goes in as the row is drawn
    /// ([`GlyphRef::at_step`]).
    pub(crate) const TURNING: Self = Self::Spinner(u8::MAX);

    /// The mark `c` draws as where a view draws it as an image ([`Sprites::marks`]), if it has
    /// one.
    pub fn of(c: char) -> Option<Self> {
        Some(match c {
            '▾' => Self::FoldOpen,
            '▸' => Self::FoldClosed,
            '⚠' => Self::Alert,
            '✗' => Self::Failed,
            '▶' | '…' => Self::Working,
            '◆' => Self::Review,
            '●' => Self::Done,
            '○' => Self::Idle,
            '■' => Self::Stopped,
            '%' => Self::Lock,
            '✕' => Self::Error,
            '↓' => Self::Below,
            _ => {
                if let Some(icon) = Icon::of(c) {
                    return Some(Self::Icon(icon));
                }
                let frame = SPINNER.iter().position(|&frame| frame == c)?;
                Self::Spinner(u8::try_from(frame).ok()?)
            }
        })
    }

    /// The box `c` draws as where a view draws an option's box as an image ([`Sprites::boxes`]),
    /// if it is one, or the arrow `›` before one: `○` and `●` are a box here, where elsewhere they
    /// are a session's state.
    pub(crate) fn of_box(c: char) -> Option<Self> {
        Some(match c {
            '○' => Self::Unpicked,
            '●' => Self::Picked,
            '☐' => Self::Unchecked,
            '☑' => Self::Checked,
            '›' => Self::Pointer,
            _ => return None,
        })
    }

    /// The mark `c` draws as in a fold's placeholder, if it has one.
    pub(crate) fn of_placeholder(c: char) -> Option<Self> {
        (c == '▼').then_some(Self::Placeholder)
    }

    /// The index of its SVG in [`SOURCES`], or past them in [`ICONS`]. A placeholder's `▼` is an
    /// open fold's chevron.
    fn source(self) -> usize {
        match self {
            Self::FoldOpen | Self::Placeholder => 0,
            Self::FoldClosed => 1,
            Self::Alert => 2,
            Self::Failed => 3,
            Self::Working => 4,
            Self::Review => 5,
            Self::Done => 6,
            Self::Idle => 7,
            Self::Stopped => 8,
            Self::Spinner(_) => 9,
            Self::Lock => 10,
            Self::Unpicked => 11,
            Self::Picked => 12,
            Self::Unchecked => 13,
            Self::Checked => 14,
            Self::Error => 15,
            Self::Below => 16,
            Self::Pointer => 17,
            Self::Icon(icon) => SOURCES.len() + icon as usize,
        }
    }

    /// Whether it may spill into a plain space after it, larger (ADR 0231): a state mark, the
    /// spinner or an option's box may; a fold's chevron and placeholder, and the lock, which a name follows in its
    /// pill, keep their cell.
    pub(crate) fn spills(self) -> bool {
        !matches!(
            self,
            Self::FoldOpen | Self::FoldClosed | Self::Placeholder | Self::Lock
        )
    }

    /// Whether its SVG's own grid fills the square, blank border and all, so that icons and the
    /// states' marks keep their sizes beside one another (ADR 0355). Any other mark is drawn as
    /// large as its paths allow, the triangle of what needs the person among them.
    pub(crate) fn keeps_grid(self) -> bool {
        matches!(
            self,
            Self::Icon(_) | Self::Failed | Self::Review | Self::Done | Self::Idle | Self::Stopped
        )
    }

    /// How far its SVG is turned, clockwise, in degrees, if it is one that turns: what works, which
    /// is as large while it stands still.
    fn turn(self) -> Option<f32> {
        match self {
            Self::Spinner(frame) => Some(360.0 * f32::from(frame) / SPINNER.len() as f32),
            Self::Working => Some(0.0),
            _ => None,
        }
    }
}

/// What a placed glyph draws: a font's glyph, a mark as wide as `cells` cells, or a shape the
/// size of its cell, each at the base size or on a scaled line (ADR 0246). A scaled line's glyph
/// comes from the scaled font's text system, whose keys may equal the base's, and a scaled mark or
/// shape is as large as its larger cells, so the atlas keeps each apart from the base one and
/// rasterizes it with the scaled system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GlyphRef {
    /// First, or the atlas's hasher would give it some font's glyphs' hashes.
    Cell(CellShape),
    Font(GlyphKey),
    Sprite(Sprite, u32),
    ScaledFont(GlyphKey),
    ScaledSprite(Sprite, u32),
    ScaledCell(CellShape),
}

impl GlyphRef {
    /// The font's glyph it is, for tests of shaping, which place no mark.
    #[cfg(test)]
    pub(crate) fn font(self) -> GlyphKey {
        match self {
            Self::Font(key) | Self::ScaledFont(key) => key,
            _ => panic!("a mark or a shape, not a font's glyph"),
        }
    }

    /// The same on a scaled line (ADR 0246).
    pub(crate) fn scaled(self) -> Self {
        match self {
            Self::Font(key) => Self::ScaledFont(key),
            Self::Sprite(sprite, cells) => Self::ScaledSprite(sprite, cells),
            Self::Cell(shape) => Self::ScaledCell(shape),
            scaled => scaled,
        }
    }

    /// The mark it draws and the cells it is as wide as, if it is a mark.
    pub(crate) fn sprite(self) -> Option<(Sprite, u32)> {
        match self {
            Self::Sprite(sprite, cells) | Self::ScaledSprite(sprite, cells) => {
                Some((sprite, cells))
            }
            Self::Font(_) | Self::ScaledFont(_) | Self::Cell(_) | Self::ScaledCell(_) => None,
        }
    }

    /// A mark that turns, at `step` of the spinner; anything else as it is.
    pub(crate) fn at_step(self, step: u8) -> Self {
        let shown = Sprite::Spinner(step % SPINNER.len() as u8);
        match self {
            Self::Sprite(Sprite::TURNING, cells) => Self::Sprite(shown, cells),
            Self::ScaledSprite(Sprite::TURNING, cells) => Self::ScaledSprite(shown, cells),
            other => other,
        }
    }

    /// The same mark, at the same size, as wide as `cells` cells; anything else as it is.
    pub(crate) fn with_cells(self, cells: u32) -> Self {
        match self {
            Self::Sprite(sprite, _) => Self::Sprite(sprite, cells),
            Self::ScaledSprite(sprite, _) => Self::ScaledSprite(sprite, cells),
            other => other,
        }
    }
}

impl From<GlyphKey> for GlyphRef {
    fn from(key: GlyphKey) -> Self {
        Self::Font(key)
    }
}

/// The marks' trees, each parsed the first time it is drawn.
pub(crate) struct Painter {
    /// By [`Sprite::source`]: `None` until parsed, then the tree, or `None` for an SVG that
    /// does not parse or keeps to no [`supported`] subset.
    trees: [Option<Option<usvg::Tree>>; SOURCES.len() + ICONS.len()],
}

impl Default for Painter {
    fn default() -> Self {
        Self {
            trees: [const { None }; SOURCES.len() + ICONS.len()],
        }
    }
}

impl Painter {
    /// `sprite`'s coverage in a square `side` pixels wide, a byte a pixel, row by row from the
    /// top: its SVG scaled to the square and turned about its middle. `None` for no pixels.
    pub(crate) fn coverage(&mut self, sprite: Sprite, side: u32) -> Option<Vec<u8>> {
        let source = sprite.source();
        let tree = self.trees[source]
            .get_or_insert_with(|| parse(svg(source)?))
            .as_ref()?;
        if sprite.keeps_grid() {
            return on_grid(tree, side);
        }
        // An error's has no stroke to thicken, and its size is its own ([`Sprite::Error`]).
        let thinnest = if sprite == Sprite::Error {
            0.0
        } else {
            THINNEST
        };
        rendered(tree, sprite.turn(), side, 0, thinnest)
    }
}

/// The SVG at `source`, a [`Sprite::source`].
fn svg(source: usize) -> Option<&'static [u8]> {
    let icon = || {
        ICONS
            .get(source.checked_sub(SOURCES.len())?)
            .map(|icon| icon.2)
    };
    SOURCES.get(source).copied().or_else(icon)
}

/// The thinnest a stroke is drawn, in device pixels: about a font's mark's weight at the
/// smallest cells, where Lucide's own stroke would be thinner.
const THINNEST: f32 = 1.5;

/// `tree`'s coverage in a square `side` pixels wide, with `margin` blank pixels around it, a
/// byte a pixel, row by row from the top. Its paths are drawn as large as the square holds them
/// about the SVG's middle, past the blank border Lucide's grid keeps, with each stroke at least
/// `thinnest` pixels wide and inside the square, then turned `turn` degrees about the middle: one
/// that turns is as large as fits the square at every angle, so that its frames are of one size.
fn rendered(
    tree: &usvg::Tree,
    turn: Option<f32>,
    side: u32,
    margin: u32,
    thinnest: f32,
) -> Option<Vec<u8>> {
    let full = side.checked_add(margin.checked_mul(2)?)?;
    let pixels = usize::try_from(full).ok()?;
    let mut data = vec![0; pixels.checked_mul(pixels)?.checked_mul(4)?];
    let mut pixmap = PixmapMut::from_bytes(&mut data, full, full)?;
    let size = tree.size();
    let (x, y) = (size.width() / 2.0, size.height() / 2.0);
    // How far the paths reach from the middle, any way.
    let bounds = tree.root().abs_bounding_box()?;
    let reach = (x - bounds.left())
        .max(bounds.right() - x)
        .max(y - bounds.top())
        .max(bounds.bottom() - y);
    let reach = match turn {
        Some(_) => farthest(tree.root(), (x, y)),
        None => reach,
    };
    let span = 2.0 * reach;
    let own = widest(tree.root());
    // A mark of fills alone has no stroke to leave room for.
    let thinnest = if own > 0.0 { thinnest } else { 0.0 };
    let side_f = side as f32;
    // The paths' span and the widest stroke fit the square, at the stroke's own width or at
    // `thinnest` pixels, whichever is wider.
    let scale = ((side_f - thinnest) / span).min(side_f / (span + own));
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let middle = side_f / 2.0 + margin as f32;
    let transform = Transform::from_translate(-x, -y)
        .post_scale(scale, scale)
        .post_rotate(turn.unwrap_or_default())
        .post_translate(middle, middle);
    draw(tree.root(), transform, thinnest / scale, &mut pixmap);
    // Premultiplied RGBA: the alpha is the coverage.
    Some(data.chunks_exact(4).map(|pixel| pixel[3]).collect())
}

/// `tree`'s coverage in a square `side` pixels wide, a byte a pixel, row by row from the top, its
/// own grid as large as the square and in its middle.
fn on_grid(tree: &usvg::Tree, side: u32) -> Option<Vec<u8>> {
    let pixels = usize::try_from(side).ok()?;
    let mut data = vec![0; pixels.checked_mul(pixels)?.checked_mul(4)?];
    let mut pixmap = PixmapMut::from_bytes(&mut data, side, side)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let side = side as f32;
    let scale = side / width.max(height);
    let transform = Transform::from_scale(scale, scale)
        .post_translate((side - width * scale) / 2.0, (side - height * scale) / 2.0);
    draw(tree.root(), transform, THINNEST / scale, &mut pixmap);
    Some(data.chunks_exact(4).map(|pixel| pixel[3]).collect())
}

/// How far the points of `group`'s paths are from `middle`, the farthest, in the SVG's units. A
/// curve is no farther than the points that shape it.
fn farthest(group: &usvg::Group, middle: (f32, f32)) -> f32 {
    (group.children().iter())
        .map(|node| match node {
            usvg::Node::Group(group) => farthest(group, middle),
            usvg::Node::Path(path) => {
                let mut points = path.data().points().to_vec();
                path.abs_transform().map_points(&mut points);
                (points.iter())
                    .map(|point| (point.x - middle.0).hypot(point.y - middle.1))
                    .fold(0.0, f32::max)
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => 0.0,
        })
        .fold(0.0, f32::max)
}

/// The widest stroke in `group`, in the SVG's units.
fn widest(group: &usvg::Group) -> f32 {
    group
        .children()
        .iter()
        .map(|node| match node {
            usvg::Node::Group(group) => widest(group),
            usvg::Node::Path(path) => path.stroke().map_or(0.0, |stroke| stroke.width().get()),
            usvg::Node::Image(_) | usvg::Node::Text(_) => 0.0,
        })
        .fold(0.0, f32::max)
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

/// Fills and strokes the paths of `group` into `pixmap`, through `transform`, each stroke at
/// least `thinnest` wide, in the SVG's units.
fn draw(group: &usvg::Group, transform: Transform, thinnest: f32, pixmap: &mut PixmapMut<'_>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => draw(group, transform, thinnest, pixmap),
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
                    let mut drawn = stroke.to_tiny_skia();
                    drawn.width = drawn.width.max(thinnest);
                    pixmap.stroke_path(path.data(), &paint, &drawn, at, None);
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
            Sprite::Lock,
            Sprite::Unpicked,
            Sprite::Picked,
            Sprite::Unchecked,
            Sprite::Checked,
            Sprite::Pointer,
            Sprite::Error,
            Sprite::Below,
        ];
        all.extend((0..SPINNER.len() as u8).map(Sprite::Spinner));
        all.extend(ICONS.map(|icon| Sprite::Icon(icon.0)));
        all
    }

    #[test]
    fn every_svg_parses_and_keeps_to_the_subset_drawn() {
        let icons = ICONS.iter().map(|icon| &icon.2);
        for (i, svg) in SOURCES.iter().chain(icons).enumerate() {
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
    fn each_mark_has_ink_and_all_of_it_inside_its_square_at_one_and_two_times() {
        let mut painter = Painter::default();
        for sprite in all() {
            let tree = parse(svg(sprite.source()).unwrap()).unwrap();
            for side in [8, 17] {
                let coverage = painter.coverage(sprite, side).unwrap();
                assert_eq!(coverage.len(), (side * side) as usize);
                let ink: u32 = coverage.iter().map(|&a| u32::from(a)).sum();
                assert!(ink > 0, "{sprite:?} at {side} px draws nothing");
                if sprite.keeps_grid() {
                    continue;
                }
                // Drawn with two blank pixels around it, only anti-aliasing's faint fringe
                // reaches them: no stroke is cut by the square, thickened as it is.
                let margin = 2;
                let full = (side + 2 * margin) as usize;
                let padded = rendered(&tree, sprite.turn(), side, margin, THINNEST).unwrap();
                for (i, &a) in padded.iter().enumerate() {
                    let (x, y) = (i % full, i / full);
                    let inside = |at: usize| (2..full - 2).contains(&at);
                    if !(inside(x) && inside(y)) {
                        assert!(a < 64, "{sprite:?} at {side} px reaches {x},{y}: {a}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_stroke_is_thickened_in_a_small_square_and_as_drawn_in_a_large_one() {
        let tree = parse(SOURCES[Sprite::Alert.source()]).unwrap();
        let ink = |side, thinnest| -> f64 {
            let coverage = rendered(&tree, None, side, 0, thinnest).unwrap();
            coverage.iter().map(|&a| f64::from(a) / 255.0).sum()
        };
        // At 8 px, Lucide's 2 units are under a pixel: the triangle is drawn heavier.
        assert!(ink(8, THINNEST) > ink(8, 0.0) * 1.4);
        // At 48 px they are about 4: the triangle is as drawn.
        assert!((ink(48, THINNEST) - ink(48, 0.0)).abs() < 1.0);
    }

    #[test]
    fn a_mark_fills_its_square_past_lucides_border() {
        let mut painter = Painter::default();
        // The box spans 18 of the grid's 24 units, yet reaches the square's top and bottom rows.
        let coverage = painter.coverage(Sprite::Unchecked, 8).unwrap();
        let row = |y: usize| coverage[y * 8..y * 8 + 8].iter().copied().max().unwrap();
        assert!(row(0) > 128 && row(7) > 128, "{coverage:?}");
    }

    /// The arrow stands at the left of its square, so that a box right after it keeps its room
    /// (ADR 0353): pixels are blank at the right, and none at the left.
    #[test]
    fn the_arrow_is_one_beside_boxes_alone_and_leaves_room_at_its_right() {
        assert_eq!(Sprite::of_box('›'), Some(Sprite::Pointer));
        assert_eq!(Sprite::of('›'), None);
        assert!(Sprite::Pointer.spills());
        let mut painter = Painter::default();
        for (side, room) in [(16_usize, 2), (32, 4)] {
            let coverage = painter.coverage(Sprite::Pointer, side as u32).unwrap();
            let inked = |x: usize| (0..side).any(|y| coverage[y * side + x] > 64);
            let first = (0..side).find(|&x| inked(x)).unwrap();
            let last = (0..side).rfind(|&x| inked(x)).unwrap();
            assert!(first <= 1, "{first} at {side}");
            assert!(side - 1 - last >= room, "{last} at {side}");
        }
    }

    /// The states' marks are about as large as each other and as a tool's icon, which stands beside
    /// some of them, and what works is as large while it turns. The triangle is larger than any.
    #[test]
    fn the_marks_beside_a_tools_icon_are_of_its_size() {
        let mut painter = Painter::default();
        let mut wide = |sprite| {
            let coverage = painter.coverage(sprite, 32).unwrap();
            let inked = |x: usize| (0..32).any(|y| coverage[y * 32 + x] > 64);
            let first = (0..32).find(|&x| inked(x)).unwrap();
            (0..32).rfind(|&x| inked(x)).unwrap() + 1 - first
        };
        let tool = wide(Sprite::Icon(Icon::Terminal));
        let triangle = wide(Sprite::Alert);
        for state in [
            Sprite::Working,
            Sprite::Failed,
            Sprite::Review,
            Sprite::Done,
            Sprite::Idle,
            Sprite::Stopped,
        ] {
            let side = wide(state);
            assert!(
                (tool - 9..=tool).contains(&side),
                "{state:?}: {side} beside {tool}"
            );
            assert!(side < triangle, "{state:?}: {side} beside {triangle}");
        }
        assert_eq!(wide(Sprite::Working), wide(Sprite::Spinner(0)));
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
        // A read-only pill's `%` is a lock, and keeps its cell: its name follows.
        assert_eq!(Sprite::of('%'), Some(Sprite::Lock));
        assert!(!Sprite::Lock.spills() && Sprite::Review.spills());
        // `▼` is a placeholder's, not a row's.
        assert_eq!(Sprite::of('▼'), None);
        assert_eq!(Sprite::of_placeholder('▼'), Some(Sprite::Placeholder));
        assert_eq!(Sprite::of_placeholder('…'), None);
        // An option's boxes are their own marks, `●` and `○` too, and spill as state marks do.
        assert_eq!(Sprite::of_box('●'), Some(Sprite::Picked));
        assert_eq!(Sprite::of_box('○'), Some(Sprite::Unpicked));
        assert_eq!(Sprite::of_box('☐'), Some(Sprite::Unchecked));
        assert_eq!(Sprite::of_box('☑'), Some(Sprite::Checked));
        assert_eq!(Sprite::of_box('◆'), None);
        assert_eq!(Sprite::of('●'), Some(Sprite::Done));
        assert!(Sprite::Checked.spills());
        // A failure's mark is its own, not a failed session's `✗` (ADR 0301).
        assert_eq!(Sprite::of('✕'), Some(Sprite::Error));
        assert_eq!(Sprite::of('✗'), Some(Sprite::Failed));
        // The mark of the rows below has a space to spill into.
        assert_eq!(Sprite::of('↓'), Some(Sprite::Below));
        assert!(Sprite::Below.spills());
        // An icon before a name spills too.
        let rust = Icon::Rust.text().chars().next().unwrap();
        assert_eq!(Sprite::of(rust), Some(Sprite::Icon(Icon::Rust)));
        assert!(Sprite::Icon(Icon::Rust).spills());
    }

    /// No path of an icon is cut at its square's edge: each keeps inside its own grid.
    #[test]
    fn an_icon_keeps_inside_its_grid() {
        for (icon, _, svg) in ICONS {
            let tree = parse(svg).unwrap();
            let bounds = tree.root().abs_stroke_bounding_box().unwrap();
            let size = tree.size();
            let slack = size.width() * 0.01;
            assert!(
                bounds.left() >= -slack
                    && bounds.top() >= -slack
                    && bounds.right() <= size.width() + slack
                    && bounds.bottom() <= size.height() + slack,
                "{icon:?}: {bounds:?}"
            );
        }
    }
}
