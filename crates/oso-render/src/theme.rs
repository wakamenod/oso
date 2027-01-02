//! The built-in themes (ADR 0027, ADR 0089, ADR 0376): each a palette of named colours, the faces
//! mapped to those names, a float's panel style and the strength of its text gamma. Also the measures
//! the contrast tests check them by.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU. It reads
//! the faces, and the renderer reads it.

use crate::pane::{Face, FloatFill};

#[cfg(test)]
mod borrowed;
mod edges;
mod faces;
mod fonts;
mod made;
mod order;
mod palettes;
mod sources;

pub(crate) use made::Made;
use order::{FACES, index};
use palettes::Name;
pub use sources::{Source, sources};

/// Whether a theme is drawn on a dark background or a light one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dark,
    Light,
}

/// A colour as a theme's source writes it: sRGB, and an alpha that is straight and linear.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Color {
    rgb: u32,
    alpha: f32,
}

/// An opaque colour, `0xRRGGBB` in sRGB.
const fn rgb(rgb: u32) -> Color {
    Color { rgb, alpha: 1.0 }
}

/// A colour at `alpha`, in linear light.
const fn rgba(rgb: u32, alpha: f32) -> Color {
    Color { rgb, alpha }
}

impl Color {
    /// In linear RGB, as the GPU blends.
    fn linear(self) -> [f32; 4] {
        let [r, g, b] = self.bytes();
        let channel = |byte: u8| decode(f32::from(byte) / 255.0);
        [channel(r), channel(g), channel(b), self.alpha]
    }

    /// Its sRGB bytes, red first. The alpha is left out.
    fn bytes(self) -> [u8; 3] {
        let [_, r, g, b] = self.rgb.to_be_bytes();
        [r, g, b]
    }
}

/// A theme's colours as a terminal's engine is given them, to answer a program that asks
/// (ADR 0120): the text's foreground and background, the cursor box's colour and the 16
/// terminal faces', in sRGB bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalPalette {
    pub foreground: [u8; 3],
    pub background: [u8; 3],
    pub cursor: [u8; 3],
    pub ansi: [[u8; 3]; 16],
}

/// The terminal faces, colour 0 first.
const TERMINAL: [Face; 16] = [
    Face::TerminalColor0,
    Face::TerminalColor1,
    Face::TerminalColor2,
    Face::TerminalColor3,
    Face::TerminalColor4,
    Face::TerminalColor5,
    Face::TerminalColor6,
    Face::TerminalColor7,
    Face::TerminalColor8,
    Face::TerminalColor9,
    Face::TerminalColor10,
    Face::TerminalColor11,
    Face::TerminalColor12,
    Face::TerminalColor13,
    Face::TerminalColor14,
    Face::TerminalColor15,
];

/// How every float's panel is drawn (ADR 0299), beyond its faces' colours: sizes in points
/// (`CellMetrics::point`), and the shadow's and the fills' colours (ADR 0075, ADR 0241).
/// Its edge is one device pixel in [`Face::FloatEdge`]. A light theme wants a lighter shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FloatStyle {
    pub(crate) radius: f32,
    /// Linear RGB and its strength, straight alpha.
    pub(crate) shadow: [f32; 4],
    pub(crate) shadow_down: f32,
    pub(crate) shadow_sigma: f32,
    /// How far a field reaches past its cells, across and up and down.
    pub(crate) field_reach: [f32; 2],
    pub(crate) field_radius: f32,
    pub(crate) field_outline: f32,
    /// How far a key's chip stays inside its cells, across and at their top.
    pub(crate) key_inset: [f32; 2],
    pub(crate) key_radius: f32,
    /// How far a menu key's chip reaches past its cells, across, which hold only the key.
    pub(crate) key_reach: f32,
    /// How far the selected candidate's band stays inside the fill, across, and a menu's
    /// marked head reaches past its cells.
    pub(crate) selected_reach: f32,
    pub(crate) selected_radius: f32,
    /// A prompt's fill, in linear RGB: lit apart from the text (ADR 0241).
    pub(crate) prompt: [f32; 4],
    /// A list's, a menu's, a popup's and a hover's fill, in linear RGB: a step above the text.
    pub(crate) surface: [f32; 4],
}

/// The panel's sizes, which every theme shares so far. Its colours come from the palette.
const SIZES: FloatStyle = FloatStyle {
    radius: 8.0,
    shadow: [0.0; 4],
    shadow_down: 10.0,
    shadow_sigma: 14.0,
    field_reach: [6.0, 4.0],
    field_radius: 5.0,
    field_outline: 1.0,
    key_inset: [1.0, 2.0],
    key_radius: 4.0,
    key_reach: 3.0,
    selected_reach: 6.0,
    selected_radius: 4.0,
    prompt: [0.0; 4],
    surface: [0.0; 4],
};

/// How a theme corrects text's coverage (ADR 0089): `strength` 0 blends coverage in linear
/// light as it is, and 1 gives what blending in sRGB, as the OS draws text, gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextGamma {
    pub(crate) strength: f32,
}

/// A theme, resolved: every face's colours in linear RGB. It is small and holds nothing on the
/// heap, so the renderer keeps a copy of the current one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    name: &'static str,
    kind: Kind,
    foreground: [[f32; 4]; FACES.len()],
    background: [[f32; 4]; FACES.len()],
    /// Each foreground faded toward the text's background, for code a server says is
    /// unnecessary (ADR 0138).
    faded: [[f32; 4]; FACES.len()],
    /// How far each face's glyphs may be dimmed in a window not in use (ADR 0298).
    inactive_cap: [f32; FACES.len()],
    panel: FloatStyle,
    text: TextGamma,
}

impl Theme {
    /// What the theme is called, as `load-theme` offers it.
    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// `face`'s foreground and background in sRGB bytes: for what oso draws outside its
    /// renderer, as the chips over a web page (ADR 0313).
    pub fn face_srgb(&self, face: Face) -> ([u8; 3], [u8; 3]) {
        let bytes = |[r, g, b, _]: [f32; 4]| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a value from 0 to 1, scaled, is from 0 to 255"
            )]
            let byte = |value: f32| (encode(value.clamp(0.0, 1.0)) * 255.0).round() as u8;
            [byte(r), byte(g), byte(b)]
        };
        (bytes(self.foreground(face)), bytes(self.background(face)))
    }

    /// The colour of `face`'s coverage glyphs.
    pub(crate) fn foreground(&self, face: Face) -> [f32; 4] {
        self.foreground[index(face)]
    }

    /// The colour of `face`'s coverage glyphs where a server says the code is unnecessary
    /// (ADR 0138): at most [`FADED`] of the way to the text's background, in sRGB, as VS Code
    /// fades it, and less where that would take it under its floor.
    /// How far `face`'s glyphs may go toward their paper in a window not in use, at the most
    /// (ADR 0298): as far as keeps them at the contrast tier they meet on their background.
    pub(crate) fn inactive_cap(&self, face: Face) -> f32 {
        self.inactive_cap[index(face)]
    }

    pub(crate) fn faded(&self, face: Face) -> [f32; 4] {
        self.faded[index(face)]
    }

    /// The colour of `face`'s rectangles.
    pub(crate) fn background(&self, face: Face) -> [f32; 4] {
        self.background[index(face)]
    }

    pub(crate) fn panel(&self) -> &FloatStyle {
        &self.panel
    }

    /// What a float's panel is filled with, in its role (ADR 0299).
    pub(crate) fn float_fill(&self, fill: FloatFill) -> [f32; 4] {
        match fill {
            FloatFill::Prompt => self.panel.prompt,
            FloatFill::Surface => self.panel.surface,
            FloatFill::Content | FloatFill::Composer => self.background(Face::Text),
        }
    }

    pub(crate) fn text(&self) -> TextGamma {
        self.text
    }

    /// The theme with its text corrected by `text`, for tests.
    #[cfg(test)]
    pub(crate) fn with_text(self, text: TextGamma) -> Self {
        Self { text, ..self }
    }

    /// The theme with every face's colours swapped, foreground for background, for tests.
    #[cfg(test)]
    pub(crate) fn swapped(self) -> Self {
        Self {
            foreground: self.background,
            background: self.foreground,
            ..self
        }
    }

    pub(crate) fn resolve(source: &Source) -> Self {
        let colors = |pick: fn((Name, Name)) -> Name| {
            FACES.map(|face| (source.palette)(pick((source.faces)(face))).linear())
        };
        let palette = |name| (source.palette)(name).linear();
        let faded = FACES.map(|face| faded(source, face));
        let inactive_cap = FACES.map(|face| inactive_cap(source, face));
        let mut foreground = colors(|(fg, _)| fg);
        foreground[index(Face::PaneEdge)] = edges::edge(source);
        let mut background = colors(|(_, bg)| bg);
        let float_edge = edges::float(source);
        foreground[index(Face::FloatEdge)] = float_edge;
        background[index(Face::FloatEdge)] = float_edge;
        Self {
            name: source.name,
            kind: source.kind,
            foreground,
            faded,
            inactive_cap,
            background,
            panel: FloatStyle {
                shadow: palette(Name::Shadow),
                prompt: palette(Name::BgPrompt),
                surface: palette(Name::BgFloat),
                ..SIZES
            },
            text: source.text,
        }
    }
}

/// How far toward the text's background unnecessary code is faded, in sRGB (ADR 0138), at most:
/// about VS Code's opacity of 0.67.
pub(crate) const FADED: f32 = 0.35;

/// How far text is dimmed at the most, as the translucency nears 1: the curve's ceiling.
const UNFOCUSED_DIM_CEILING: f32 = 0.75;
/// The translucency at which text is dimmed half [`UNFOCUSED_DIM_CEILING`]: the curve's knee.
const UNFOCUSED_DIM_KNEE: f32 = 0.6;

/// How far text is mixed toward its background in sRGB, 0 to 1, in a frame whose background is
/// at `alpha` (ADR 0260). The translucency `t` is
/// `1 - alpha`, and the dimming `UNFOCUSED_DIM_CEILING * t / (t + UNFOCUSED_DIM_KNEE)`: 0 while opaque, so focused
/// frames and captures are as before, 0.3 at the default translucency of 0.4 and 0.45 at the
/// most, 0.9. It rises fast at first, so that the default reads as inactive, then slowly, so
/// that 0.9 stays readable.
pub(crate) fn unfocused_dim(alpha: f32) -> f32 {
    let t = (1.0 - alpha).clamp(0.0, 1.0);
    UNFOCUSED_DIM_CEILING * t / (t + UNFOCUSED_DIM_KNEE)
}

/// `face`'s foreground faded toward the text's background in sRGB, [`FADED`] of the way or less,
/// as far as keeps it at [`FADED_FLOOR`] on the background, the current line's band and the
/// headers' band, in linear RGB (ADR 0138, ADR 0335). A face already near its floor, such as a
/// comment, fades less.
fn faded(source: &Source, face: Face) -> [f32; 4] {
    let color = |name| (source.palette)(name);
    let ink = color((source.faces)(face).0);
    let paper = color((source.faces)(Face::Text).1);
    let toward = |amount: f32| {
        let mix = |ink: u8, paper: u8| {
            let (ink, paper) = (f32::from(ink), f32::from(paper));
            decode((ink + (paper - ink) * amount) / 255.0)
        };
        let ([r, g, b], [pr, pg, pb]) = (ink.bytes(), paper.bytes());
        [mix(r, pr), mix(g, pg), mix(b, pb), ink.alpha]
    };
    // The headers' band too: a conflict's markers are faded on it (ADR 0335).
    let papers = [Face::CurrentLine, Face::DiffHunkHeader]
        .map(|band| color((source.faces)(band).1))
        .into_iter()
        .chain([paper])
        .map(Color::linear)
        .collect::<Vec<_>>();
    let reads = |amount| {
        let faded = toward(amount);
        papers
            .iter()
            .all(|&paper| contrast(faded, paper) >= FADED_FLOOR)
    };
    // The furthest that reads, by halves: the ratio falls as the colour nears the paper.
    let (mut near, mut far) = (0.0, FADED);
    if reads(far) {
        return toward(far);
    }
    for _ in 0..12 {
        let middle = (near + far) / 2.0;
        if reads(middle) {
            near = middle;
        } else {
            far = middle;
        }
    }
    toward(near)
}

/// The ratio faded text keeps on the background and the current line's band: a label's
/// (ADR 0089), the author's choice for unnecessary code (ADR 0138).
const FADED_FLOOR: f32 = 4.5;

/// The most a window not in use is dimmed, as `[ui] inactive_dim` allows (ADR 0298).
pub(crate) const INACTIVE_DIM_MOST: f32 = 0.3;

/// The contrast tiers of ADR 0089, highest first: text that is read, labels and marks, then the
/// floor a mark keeps in a window not in use, which is new in ADR 0298.
const TIERS: [f32; 4] = [7.0, 4.5, 3.0, 2.0];

/// The floor a pair at `floor` keeps in a window not in use: one tier under the tier it is in,
/// so 7:1 keeps 4.5:1, and 6:1 and 4.5:1 keep 3:1 (ADR 0298, amended).
fn tier_down(floor: f32) -> f32 {
    let mut tiers = TIERS.into_iter().skip_while(|&tier| tier > floor);
    tiers.next();
    tiers.next().unwrap_or(0.0)
}

/// The fills text is read on besides [`SYNTAX_FILLS`], where a face keeps
/// [`Face::Text`]'s colour or its own: the region, the search's matches, a review's refined
/// words and the modeline.
const TEXT_FILLS: [Face; 6] = [
    Face::Region,
    Face::SearchMatch,
    Face::SearchCurrent,
    Face::DiffRefineAdded,
    Face::DiffRefineRemoved,
    Face::Modeline,
];

/// How far `face`'s glyphs may go toward its background, the paper they carry, in a window not
/// in use (ADR 0298): as far as keeps them one tier under the highest they meet on it and on
/// each fill text is read on, [`SYNTAX_FILLS`] and [`TEXT_FILLS`], up to
/// [`INACTIVE_DIM_MOST`]. A fill they meet no tier on asks nothing.
fn inactive_cap(source: &Source, face: Face) -> f32 {
    let color = |name| (source.palette)(name).linear();
    let (ink, paper) = (source.faces)(face);
    let (ink, paper) = (color(ink), color(paper));
    let fill = |face| color((source.faces)(face).1);
    // Each fill with the floor the ink keeps on it.
    let floors = std::iter::once(paper)
        .chain(
            SYNTAX_FILLS
                .iter()
                .chain(&TEXT_FILLS)
                .map(|&face| fill(face)),
        )
        .filter_map(|fill| {
            let tier = TIERS[..3]
                .iter()
                .find(|&&tier| on(ink, fill, fill) >= tier)?;
            Some((fill, tier_down(*tier)))
        });
    let floors: Vec<([f32; 4], f32)> = floors.collect();
    let reads = |dim| {
        let dimmed = unfocused_ink(ink, paper, dim);
        (floors.iter()).all(|&(fill, floor)| on(dimmed, fill, fill) >= floor)
    };
    // The furthest that reads, by halves: the ratio falls as the ink nears its paper.
    let (mut near, mut far) = (0.0, INACTIVE_DIM_MOST);
    if reads(far) {
        return far;
    }
    for _ in 0..12 {
        let middle = (near + far) / 2.0;
        if reads(middle) {
            near = middle;
        } else {
            far = middle;
        }
    }
    near
}

/// The contrast of `ink` laid over the opaque `under`, as the GPU blends it, against `fill`.
fn on(ink: [f32; 4], under: [f32; 4], fill: [f32; 4]) -> f32 {
    let mix = |i: usize| ink[i] * ink[3] + under[i] * (1.0 - ink[3]);
    contrast([mix(0), mix(1), mix(2), 1.0], fill)
}

/// The fills a syntax face is drawn on, besides the background. On every other fill, and
/// under the flash, highlighted text keeps [`Face::Text`]'s colour, so a syntax face is checked
/// on these only (ADR 0111).
///
/// A review's bands (ADR 0122) follow: a highlighted side's lines draw syntax faces on the added
/// and removed bands, checked there as on the current line's (step 9). Its refined words' bands
/// are not here, so text on them is drawn in [`Face::Text`]'s colour.
///
/// The spaces pane's bands (ADR 0140) follow: its marks and names keep their colours on them.
///
/// An annotation's fills by age (ADR 0209) end it: a line's text keeps its age's face on them,
/// which a dark theme draws in the age's colour on fills that are its background, and a light
/// theme in [`Face::Text`]'s on its pale ones, each checked by the ages' own floors.
pub(crate) const SYNTAX_FILLS: [Face; 41] = [
    Face::CurrentLine,
    // The band behind an Org block (ADR 0228, step 13).
    Face::OrgBlock,
    Face::DiffAdded,
    Face::DiffRemoved,
    // A changed line's band (ADR 0199), and the current hunk's in two panes (ADR 0201).
    Face::DiffChanged,
    Face::DiffAddedCurrent,
    Face::DiffRemovedCurrent,
    Face::DiffChangedCurrent,
    // Where a program under the debugger stands (ADR 0371), in the same colour.
    Face::StoppedLine,
    Face::CallerLine,
    Face::DiffFileHeader,
    Face::ReviewCommentPerson,
    Face::SessionHeader,
    Face::SessionFrontTint,
    Face::SessionShown,
    Face::SessionPoint,
    // A waiting row's lit beat (ADR 0140, as amended): only its own inverse glyphs are on it.
    Face::SessionAlertLit,
    // A request's block's tint (ADR 0182): why it runs and its kept lines keep their quiet
    // colour on it.
    Face::Request,
    // A notice's (ADR 0393).
    Face::Tell,
    // A request's keys' chips (ADR 0180): only oso's words are on them.
    Face::MenuKey,
    // A native session's prompt (ADR 0165): the person's words and mark are on it.
    Face::SessionPrompt,
    // An agent's words alone are on its brief's.
    Face::SessionBrief,
    Face::GitAge0,
    Face::GitAge1,
    Face::GitAge2,
    Face::GitAge3,
    Face::GitAge4,
    Face::GitAge5,
    Face::GitAge6,
    Face::GitAge7,
    Face::GitAge8,
    Face::GitAge9,
    Face::GitAge10,
    Face::GitAge11,
    Face::GitAge12,
    Face::GitAge13,
    Face::GitAge14,
    Face::GitAge15,
    Face::GitAge16,
    Face::GitAge17,
    Face::GitUncommitted,
];

/// The built-in themes, the default first, in linear colours, for the tests. It takes about
/// 0.6 ms a theme, so the renderer makes only those it draws in ([`Made`]), and the host asks
/// [`sources`] for what it wants of them.
#[cfg(test)]
pub(crate) fn themes() -> Vec<Theme> {
    sources().iter().map(Theme::resolve).collect()
}

/// The theme `themes()[index]` is, worked out alone, for the tests that draw in one.
#[cfg(test)]
pub(crate) fn theme_at(index: usize) -> Theme {
    Theme::resolve(&sources()[index])
}

/// An sRGB value in linear light.
pub(crate) fn decode(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear value in sRGB.
pub(crate) fn encode(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// WCAG's relative luminance of a linear colour.
pub(crate) fn luminance(color: [f32; 4]) -> f32 {
    0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]
}

/// WCAG's contrast ratio of two linear colours.
pub(crate) fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// The coverage that, blended in linear light, gives what `coverage` blended in sRGB gives,
/// for text of luminance `ink` on a background of luminance `paper`, at `gamma`'s strength.
/// The text shader does the same (`text.wgsl`), and the tests compare the two.
#[cfg(test)]
pub(crate) fn corrected_coverage(coverage: f32, ink: f32, paper: f32, gamma: TextGamma) -> f32 {
    if (ink - paper).abs() < 1e-3 {
        return coverage;
    }
    let native = decode(coverage * encode(ink) + (1.0 - coverage) * encode(paper));
    let wanted = ((native - paper) / (ink - paper)).clamp(0.0, 1.0);
    coverage + (wanted - coverage) * gamma.strength
}

/// `ink` mixed `dim` of the way toward `paper` in sRGB, both linear, as dimmed text is drawn
/// while the window is unfocused (ADR 0257) and in a window not in use (ADR 0298). The text
/// shader does the same (`text.wgsl`), and the tests compare the two.
pub(crate) fn unfocused_ink(ink: [f32; 4], paper: [f32; 4], dim: f32) -> [f32; 4] {
    let mix = |ink: f32, paper: f32| decode(encode(ink) + (encode(paper) - encode(ink)) * dim);
    [
        mix(ink[0], paper[0]),
        mix(ink[1], paper[1]),
        mix(ink[2], paper[2]),
        ink[3],
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An annotation's rows' fills (ADR 0209), the newest age first, then what no commit has.
    const AGE_FILLS: [Face; 19] = [
        Face::GitAge0,
        Face::GitAge1,
        Face::GitAge2,
        Face::GitAge3,
        Face::GitAge4,
        Face::GitAge5,
        Face::GitAge6,
        Face::GitAge7,
        Face::GitAge8,
        Face::GitAge9,
        Face::GitAge10,
        Face::GitAge11,
        Face::GitAge12,
        Face::GitAge13,
        Face::GitAge14,
        Face::GitAge15,
        Face::GitAge16,
        Face::GitAge17,
        Face::GitUncommitted,
    ];

    /// `color` laid over the opaque `under`, as the GPU blends it.
    fn over(color: [f32; 4], under: [f32; 4]) -> [f32; 4] {
        let a = color[3];
        let mix = |i: usize| color[i] * a + under[i] * (1.0 - a);
        [mix(0), mix(1), mix(2), 1.0]
    }

    /// OKLab's lightness, a and b of a linear colour.
    fn oklab(c: [f32; 4]) -> [f32; 3] {
        let l = (0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2]).cbrt();
        let m = (0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2]).cbrt();
        let s = (0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2]).cbrt();
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    }

    fn distance(a: [f32; 4], b: [f32; 4]) -> f32 {
        let (a, b) = (oklab(a), oklab(b));
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    /// Plain text is read on every fill a line of it sits on, and on a selected candidate.
    const TEXT: [(Face, f32); 41] = [
        (Face::Text, 7.0),
        // A native session's prompt (ADR 0165).
        (Face::SessionPrompt, 7.0),
        (Face::SessionBrief, 7.0),
        (Face::DictationProvisional, 7.0),
        // The spaces pane's bands (ADR 0140).
        (Face::SessionHeader, 7.0),
        (Face::SessionPoint, 7.0),
        // A refined word's band, and a comment's text on its card (ADR 0122).
        (Face::DiffRefineAdded, 7.0),
        (Face::DiffRefineRemoved, 7.0),
        // A highlighted side's plain text on its line's band (ADR 0122, step 9).
        (Face::DiffAdded, 7.0),
        (Face::DiffRemoved, 7.0),
        // A changed line's band (ADR 0199).
        (Face::DiffChanged, 7.0),
        // The current hunk's bands, held to 4.5 (ADR 0201).
        (Face::DiffAddedCurrent, 4.5),
        (Face::DiffRemovedCurrent, 4.5),
        (Face::DiffChangedCurrent, 4.5),
        (Face::ReviewCommentPerson, 7.0),
        // An annotation's rows' fills, a light theme's (ADR 0209).
        (Face::GitAge0, 7.0),
        (Face::GitAge1, 7.0),
        (Face::GitAge2, 7.0),
        (Face::GitAge3, 7.0),
        (Face::GitAge4, 7.0),
        (Face::GitAge5, 7.0),
        (Face::GitAge6, 7.0),
        (Face::GitAge7, 7.0),
        (Face::GitAge8, 7.0),
        (Face::GitAge9, 7.0),
        (Face::GitAge10, 7.0),
        (Face::GitAge11, 7.0),
        (Face::GitAge12, 7.0),
        (Face::GitAge13, 7.0),
        (Face::GitAge14, 7.0),
        (Face::GitAge15, 7.0),
        (Face::GitAge16, 7.0),
        (Face::GitAge17, 7.0),
        (Face::GitUncommitted, 7.0),
        (Face::CurrentLine, 7.0),
        (Face::OrgBlock, 7.0),
        (Face::Flash, 7.0),
        (Face::Region, 7.0),
        (Face::SearchMatch, 7.0),
        (Face::SearchCurrent, 7.0),
        (Face::CompletionSelected, 7.0),
    ];

    /// Highlighted text is read on the background, on [`SYNTAX_FILLS`], and on a float's
    /// background, where the preview of `switch-to-buffer` and the mark list draws it.
    const SYNTAX_PAIRS: [(Face, f32); 11] = [
        (Face::Text, 7.0),
        (SYNTAX_FILLS[0], 7.0),
        // The band behind an Org block (ADR 0228, step 13).
        (Face::OrgBlock, 7.0),
        (Face::Float, 7.0),
        // A review's lines of a side, highlighted over their bands (ADR 0122, step 9), held to
        // 6, so that the other hunks' bands are seen in the dark themes (ADR 0201).
        (Face::DiffAdded, 6.0),
        (Face::DiffRemoved, 6.0),
        (Face::DiffChanged, 6.0),
        // The current hunk's bands, held to 4.5 (ADR 0201).
        (Face::DiffAddedCurrent, 4.5),
        (Face::DiffRemovedCurrent, 4.5),
        (Face::DiffChangedCurrent, 4.5),
        // A permission card's text of Claude's (ADR 0180).
        (Face::Request, 7.0),
    ];

    /// Quiet highlighted text, a heading's `DONE` and tags in Org (ADR 0228), is read where
    /// highlighted text is, as a label.
    const QUIET_SYNTAX_PAIRS: [(Face, f32); 11] = [
        (Face::Text, 4.5),
        (SYNTAX_FILLS[0], 4.5),
        (Face::OrgBlock, 4.5),
        (Face::Float, 4.5),
        (Face::DiffAdded, 4.5),
        (Face::DiffRemoved, 4.5),
        (Face::DiffChanged, 4.5),
        (Face::DiffAddedCurrent, 4.5),
        (Face::DiffRemovedCurrent, 4.5),
        (Face::DiffChangedCurrent, 4.5),
        (Face::Request, 4.5),
    ];

    /// Markdown's and Org's marks (ADR 0351) are read as a label where text is written, and are marks to
    /// notice on a review's bands, as whitespace's are.
    const FAINT_SYNTAX_PAIRS: [(Face, f32); 11] = [
        (Face::Text, 4.5),
        (SYNTAX_FILLS[0], 4.5),
        (Face::OrgBlock, 4.5),
        (Face::Float, 4.5),
        (Face::Request, 4.5),
        (Face::DiffAdded, 3.0),
        (Face::DiffRemoved, 3.0),
        (Face::DiffChanged, 3.0),
        (Face::DiffAddedCurrent, 3.0),
        (Face::DiffRemovedCurrent, 3.0),
        (Face::DiffChangedCurrent, 3.0),
    ];

    /// An escape's label sits wherever text can: on every fill behind buffer text, a review's
    /// bands among them, in a modeline's name and on a float.
    const ESCAPE_PAIRS: [(Face, f32); 44] = [
        // A native session's prompt (ADR 0165).
        (Face::SessionPrompt, 4.5),
        (Face::SessionBrief, 4.5),
        (Face::Text, 4.5),
        (Face::DictationProvisional, 4.5),
        (Face::CurrentLine, 4.5),
        (Face::OrgBlock, 4.5),
        (Face::Flash, 4.5),
        (Face::Region, 4.5),
        (Face::SearchMatch, 4.5),
        (Face::SearchCurrent, 4.5),
        (Face::CompletionSelected, 4.5),
        (Face::Modeline, 4.5),
        (Face::ModelineInactive, 4.5),
        (Face::Float, 4.5),
        (Face::DiffAdded, 4.5),
        (Face::DiffRemoved, 4.5),
        (Face::DiffChanged, 4.5),
        // The current hunk's bands, held to 4.5 (ADR 0201).
        (Face::DiffAddedCurrent, 4.5),
        (Face::DiffRemovedCurrent, 4.5),
        (Face::DiffChangedCurrent, 4.5),
        (Face::DiffRefineAdded, 4.5),
        (Face::DiffRefineRemoved, 4.5),
        (Face::DiffFileHeader, 4.5),
        (Face::ReviewCommentPerson, 4.5),
        // A request's ground (ADR 0180).
        (Face::Request, 4.5),
        // An annotation's rows' fills (ADR 0209).
        (Face::GitAge0, 4.5),
        (Face::GitAge1, 4.5),
        (Face::GitAge2, 4.5),
        (Face::GitAge3, 4.5),
        (Face::GitAge4, 4.5),
        (Face::GitAge5, 4.5),
        (Face::GitAge6, 4.5),
        (Face::GitAge7, 4.5),
        (Face::GitAge8, 4.5),
        (Face::GitAge9, 4.5),
        (Face::GitAge10, 4.5),
        (Face::GitAge11, 4.5),
        (Face::GitAge12, 4.5),
        (Face::GitAge13, 4.5),
        (Face::GitAge14, 4.5),
        (Face::GitAge15, 4.5),
        (Face::GitAge16, 4.5),
        (Face::GitAge17, 4.5),
        (Face::GitUncommitted, 4.5),
    ];

    /// A whitespace or wrap mark sits on everything behind buffer text (ADR 0097).
    const MARK_PAIRS: [(Face, f32); 41] = [
        // A native session's prompt (ADR 0165).
        (Face::SessionPrompt, 3.0),
        (Face::SessionBrief, 3.0),
        (Face::Text, 3.0),
        (Face::DictationProvisional, 3.0),
        (Face::CurrentLine, 3.0),
        (Face::OrgBlock, 3.0),
        (Face::TrailingWhitespace, 3.0),
        (Face::Flash, 3.0),
        (Face::Region, 3.0),
        (Face::SearchMatch, 3.0),
        (Face::SearchCurrent, 3.0),
        (Face::DiffAdded, 3.0),
        (Face::DiffRemoved, 3.0),
        (Face::DiffChanged, 3.0),
        // The current hunk's bands, held to 3.0 (ADR 0201).
        (Face::DiffAddedCurrent, 3.0),
        (Face::DiffRemovedCurrent, 3.0),
        (Face::DiffChangedCurrent, 3.0),
        (Face::DiffRefineAdded, 3.0),
        (Face::DiffRefineRemoved, 3.0),
        (Face::DiffFileHeader, 3.0),
        (Face::ReviewCommentPerson, 3.0),
        (Face::Request, 3.0),
        // An annotation's rows' fills (ADR 0209).
        (Face::GitAge0, 3.0),
        (Face::GitAge1, 3.0),
        (Face::GitAge2, 3.0),
        (Face::GitAge3, 3.0),
        (Face::GitAge4, 3.0),
        (Face::GitAge5, 3.0),
        (Face::GitAge6, 3.0),
        (Face::GitAge7, 3.0),
        (Face::GitAge8, 3.0),
        (Face::GitAge9, 3.0),
        (Face::GitAge10, 3.0),
        (Face::GitAge11, 3.0),
        (Face::GitAge12, 3.0),
        (Face::GitAge13, 3.0),
        (Face::GitAge14, 3.0),
        (Face::GitAge15, 3.0),
        (Face::GitAge16, 3.0),
        (Face::GitAge17, 3.0),
        (Face::GitUncommitted, 3.0),
    ];

    /// A diagnostic's wavy line is a mark to notice under text, on the fills a line of a buffer
    /// a server follows can have; its count is a modeline's label (ADR 0138).
    const DIAGNOSTIC_PAIRS: [(Face, f32); 8] = [
        (Face::Text, 3.0),
        (Face::DictationProvisional, 3.0),
        (Face::CurrentLine, 3.0),
        (Face::Region, 3.0),
        (Face::SearchMatch, 3.0),
        (Face::SearchCurrent, 3.0),
        (Face::Modeline, 4.5),
        (Face::ModelineInactive, 4.5),
    ];

    /// What each face's foreground must reach on which background (ADR 0089). A match with no
    /// wildcard, so that a new face does not compile until it has its pairs.
    #[expect(clippy::too_many_lines, reason = "one arm per face or group of faces")]
    fn pairs(face: Face) -> &'static [(Face, f32)] {
        const READ: f32 = 7.0;
        const LABEL: f32 = 4.5;
        // Marks to notice, not text to read (ADR 0097).
        const MARK: f32 = 3.0;
        // Text read on the current hunk's bands in a review's two panes: AA, below the rest of
        // oso, as 7:1 leaves the dark themes no room for a band that stands out (ADR 0201).
        const CURRENT: f32 = 4.5;
        // A list's rows are on a surface's fill, `Float`'s background (ADR 0299).
        const LIST: [Face; 2] = [Face::Float, Face::CompletionSelected];
        match face {
            Face::Text => &TEXT,
            Face::Cursor => &[(Face::Cursor, READ)],
            Face::Modeline | Face::HeaderName => &[(Face::Modeline, READ)],
            Face::HeaderDevice => &[(Face::HeaderDevice, READ)],
            // What is looked up in a header, on the text's background (ADR 0354).
            Face::HeaderFaint => &[(Face::Text, LABEL)],
            Face::ModelineInactive => &[(Face::ModelineInactive, LABEL)],
            // A line to notice on the text's background (ADR 0112).
            Face::Divider => &[(Face::Text, MARK)],
            // A failed message's mark and its toast's edge, never words: WCAG's floor for graphics,
            // which dusk's fuller red needs (ADR 0301). Words in this face would need `LABEL`.
            Face::EchoError | Face::Breakpoint => &[(Face::Text, MARK)],
            // Arrows, never words (ADR 0371).
            Face::StoppedArrow | Face::StoppedArrowBreak => &[(Face::Text, MARK)],
            // What leads to more keys in the key list, a label on a list's surface (ADR 0117).
            // A menu's keys are on its default head's band too.
            Face::KeyListKey => &[(LIST[0], LABEL), (LIST[1], LABEL)],
            Face::KeyListPrefix | Face::KeyListGroup => &[(Face::Float, LABEL)],
            // The edge of the card in use, in the accent, which a key is read in too, on the
            // text's background, a list's fill and its selected row (ADR 0326). Another card's
            // edge is decoration, with no floor.
            Face::PaneEdgeFocused => &[(Face::Text, LABEL), (LIST[0], LABEL), (LIST[1], LABEL)],
            Face::ComposerShell => &[(Face::Text, LABEL)],
            Face::PaneEdge => &[],
            Face::Float => &[(Face::Float, READ)],
            Face::Question => &[(Face::Float, READ)],
            Face::Warning => &[
                (Face::Text, READ),
                (Face::Modeline, LABEL),
                (Face::ModelineInactive, LABEL),
            ],
            Face::CompletionMatch => &[(LIST[0], READ), (LIST[1], READ)],
            // On the selected row alone (ADR 0354).
            Face::CompletionName | Face::CompletionNameMatch => &[(LIST[1], READ)],
            Face::Escape => &ESCAPE_PAIRS,
            Face::Boxed => &[(Face::Boxed, LABEL)],
            // A prompt's label, and the dim `Agent` on a modeline (ADR 0085, ADR 0112).
            // A composer's rules, over its current line's band too (ADR 0170).
            Face::Prompt => &[
                (Face::Float, LABEL),
                // A session's footer, on the text's background (ADR 0170).
                (Face::Text, LABEL),
                (Face::CurrentLine, MARK),
                (Face::Modeline, LABEL),
                (Face::ModelineInactive, LABEL),
                // Oso's marks of the option the mark is on, in a questions' float (ADR 0353).
                (Face::CompletionSelected, LABEL),
            ],
            // On its chip, and a request's on its ground (ADR 0353).
            // The arrow of a questions' float is in it too, on the chosen row (ADR 0353).
            Face::Key => &[
                (Face::Key, LABEL),
                (Face::Request, LABEL),
                (Face::Tell, LABEL),
                (LIST[1], MARK),
            ],
            Face::CompletionAnnotation | Face::CompletionBinding | Face::MenuNote => {
                &[(LIST[0], LABEL), (LIST[1], LABEL)]
            }
            // An icon is a shape to know, with letters in some (ADR 0355): in a list, on its selected
            // row, in a buffer, and on a header's pill, where the selected window's has an orange of
            // its own.
            Face::IconOrange => &[
                (LIST[0], LABEL),
                (LIST[1], LABEL),
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Float, LABEL),
            ],
            Face::HeaderIconOrange => &[(Face::Modeline, LABEL)],
            Face::IconRed
            | Face::IconYellow
            | Face::IconGreen
            | Face::IconCyan
            | Face::IconSky
            | Face::IconBlue
            | Face::IconMagenta => &[
                (LIST[0], LABEL),
                (LIST[1], LABEL),
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Float, LABEL),
                (Face::Modeline, LABEL),
            ],
            // Faint, so never on a selected row (ADR 0354).
            Face::CompletionPrompt | Face::CompletionCount => &[(Face::Float, LABEL)],
            // The gutter has no band, and a menu's titles are on a surface's fill (ADR 0299).
            // A composer's mark is in a line number's face, on the float's background (ADR 0170).
            Face::LineNumber => &[(Face::Text, LABEL), (Face::Float, MARK)],
            Face::MenuTitle => &[(Face::Float, LABEL)],
            Face::LineNumberCurrent => &[(Face::Text, READ)],
            // The current hunk's bar in a review's two panes' gutters, a mark on the gutter's
            // background (ADR 0201).
            Face::DiffCurrentMark => &[(Face::Text, MARK)],
            Face::Whitespace | Face::WrapMark => &MARK_PAIRS,
            // Text that is read, on what is behind a line. Under the fills and the flash it is
            // drawn in `Text`'s colour (ADR 0111, the author's choice).
            Face::SyntaxComment
            | Face::SyntaxString
            | Face::SyntaxKeyword
            | Face::SyntaxType
            | Face::SyntaxFunction
            | Face::SyntaxConstant
            | Face::SyntaxProperty
            | Face::SyntaxMacro
            | Face::SyntaxHeading
            | Face::SyntaxEmphasis
            | Face::SyntaxLink => &SYNTAX_PAIRS,
            Face::SyntaxMarkup | Face::OrgMeta | Face::OrgBullet => &FAINT_SYNTAX_PAIRS,
            // Org's text is read as highlighted text is (ADR 0228); what it says of a heading, dim,
            // as a quiet label.
            Face::OrgHeading1
            | Face::OrgHeading2
            | Face::OrgHeading3
            | Face::OrgHeading4
            | Face::OrgHeading5
            | Face::OrgHeading6
            | Face::OrgHeading7
            | Face::OrgHeading8
            | Face::OrgTitle
            | Face::OrgProperty
            | Face::OrgVerbatim
            | Face::OrgCode
            | Face::OrgStrong
            | Face::OrgEmphasis
            | Face::OrgUnderline
            | Face::OrgStrike
            | Face::OrgTable
            | Face::OrgTodo
            | Face::OrgDate
            | Face::OrgCheckbox => &SYNTAX_PAIRS,
            Face::OrgDone | Face::OrgTag => &QUIET_SYNTAX_PAIRS,
            // A fold's placeholder, on whatever a buffer's text is on (ADR 0229).
            Face::FoldPlaceholder => &QUIET_SYNTAX_PAIRS,
            // An inlay hint where a line's text is (ADR 0369); a test of its own has the fills. What
            // the debugger shows behind a line too, on its bands as well (ADR 0371).
            Face::InlayHint => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::StoppedLine, LABEL),
                // In one light theme just below a label's floor, for a hint as for a condition.
                (Face::CallerLine, 4.3),
            ],
            // A jump's label is read on its own fill (ADR 0116). Nothing else is drawn on it, as
            // the text's glyphs under a label are not drawn: no escape or mark lists its fill.
            Face::JumpLabel => &[(Face::JumpLabel, READ)],
            Face::JumpLabelNext => &[(Face::JumpLabelNext, READ)],
            // A question's keys on their chips (ADR 0326).
            Face::MenuKey => &[(Face::MenuKey, LABEL)],
            // Claude's text on a request's ground is read as on a float's (ADR 0180).
            Face::Request => &[(Face::Request, READ)],
            // On its ground, and on its questions' float (ADR 0353).
            Face::RequestTitle => &[(Face::Request, READ), (Face::Text, READ)],
            // A notice, in a request's form (ADR 0393).
            Face::Tell => &[(Face::Tell, READ)],
            Face::TellTitle => &[(Face::Tell, READ)],
            Face::TellFailed => &[(Face::Tell, LABEL)],
            // A review's text on its bands (ADR 0122): the headers share one band, and the
            // comments another.
            // A changed line's text keeps its side's colour on the changed band (ADR 0199).
            Face::DiffAdded => &[
                (Face::DiffAdded, READ),
                (Face::Request, READ),
                (Face::DiffChanged, READ),
                (Face::DiffAddedCurrent, CURRENT),
                (Face::DiffChangedCurrent, CURRENT),
            ],
            Face::DiffRemoved => &[
                (Face::DiffRemoved, READ),
                (Face::Request, READ),
                (Face::DiffChanged, READ),
                (Face::DiffRemovedCurrent, CURRENT),
                (Face::DiffChangedCurrent, CURRENT),
            ],
            Face::DiffHunkHeader | Face::DiffFileHeader => &[(Face::DiffFileHeader, READ)],
            // The to-do strip's keys too, on a float's background (ADR 0165).
            Face::ReviewCommentPerson => &[
                (Face::ReviewCommentPerson, READ),
                (Face::Float, LABEL),
                (Face::CurrentLine, LABEL),
            ],
            Face::ReviewCommentAgent => &[(Face::ReviewCommentPerson, READ)],
            Face::ReviewOutdated => &[(Face::ReviewCommentPerson, LABEL), (Face::Text, LABEL)],
            // A sent comment's text is still read on its card, dimmed as a label is.
            Face::ReviewSent => &[(Face::ReviewCommentPerson, LABEL)],
            Face::ReviewDecided => &[(Face::DiffFileHeader, LABEL)],
            // A session's marks and quiet text, on the list's background and on the band of the
            // row at point, and the modeline's counts of those that need the person or are done
            // (ADR 0131, as amended), and the session switches' rows on a float.
            // ADR 0140 adds the pane's bands: a space's row, the front worktree's (the current
            // line's colour) and the row at point while the pane is selected.
            // The first is also the mark of a changed value behind a line, on the debugger's bands (ADR 0371).
            Face::SessionAlert => &[
                (Face::StoppedLine, LABEL),
                (Face::CallerLine, MARK),
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Modeline, LABEL),
                (Face::ModelineInactive, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
                (Face::Float, LABEL),
            ],
            Face::SessionDone | Face::Dictation => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Modeline, LABEL),
                (Face::ModelineInactive, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
                (Face::Float, LABEL),
            ],
            // The marks no modeline count is drawn in.
            Face::SessionFailed | Face::SessionReview | Face::SessionIdle => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
                (Face::Float, LABEL),
            ],
            // A waiting row's lit beat: its glyphs on their own fill, as a key's on its chip.
            Face::SessionAlertLit => &[(Face::SessionAlertLit, LABEL)],
            // A changed line's number in a native session (ADR 0165), and what a permission card
            // says quietly (ADR 0180), too; and what is quiet of the option the mark is on in a
            // questions' float (ADR 0353).
            Face::SessionQuiet => &[
                (Face::CompletionSelected, LABEL),
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
                (Face::DiffAdded, LABEL),
                (Face::DiffRemoved, LABEL),
                (Face::Request, LABEL),
                (Face::Tell, LABEL),
                (Face::Float, LABEL),
            ],
            // The to-do strip's item under way too, on a float's background (ADR 0165), in the
            // working mark's green since ADR 0131's amendment.
            Face::SessionWorking => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
                (Face::Float, LABEL),
            ],
            Face::SessionFront | Face::SessionSpace | Face::SessionRepository => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::SessionHeader, LABEL),
                (Face::SessionFrontTint, LABEL),
                (Face::SessionShown, LABEL),
                (Face::SessionPoint, LABEL),
            ],
            // A native session's rows (ADR 0165): the person's words and inline code are read; a
            // mark, a tool's name, its icon and a bullet are labels.
            Face::SessionPromptMark => &[(Face::SessionPrompt, LABEL), (Face::CurrentLine, LABEL)],
            Face::SessionPrompt => &[(Face::SessionPrompt, READ), (Face::CurrentLine, READ)],
            Face::SessionBriefMark => &[(Face::Text, LABEL), (Face::CurrentLine, LABEL)],
            Face::SessionBrief => &[(Face::Text, READ), (Face::CurrentLine, READ)],
            // A preview's too, and a server's description's (ADR 0138).
            Face::SessionCode
            | Face::SessionHeading
            | Face::SessionStrong
            | Face::SessionStrongCode
            | Face::SessionEmphasis
            | Face::SessionLink => &[
                (Face::Text, READ),
                (Face::CurrentLine, READ),
                (Face::Float, READ),
            ],
            // A run's place (ADR 0361); on the row at point as the words beside it, an error's.
            Face::RunPlace => &[(Face::Text, READ), (Face::CurrentLine, LABEL)],
            // What Claude thought is as quiet as before it was italic.
            Face::SessionThinking => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Float, LABEL),
            ],
            Face::SessionTool
            | Face::SessionRunning
            | Face::SessionIconRead
            | Face::SessionIconWrite
            | Face::SessionIconShell
            | Face::SessionIconSearch
            | Face::SessionIconAgent
            | Face::SessionIconWeb
            | Face::SessionIconTask
            | Face::SessionIconOther => &[(Face::Text, LABEL), (Face::CurrentLine, LABEL)],
            // On a transcript's rows, and under a composer's text, whose float has the text's background;
            // and in `*Spaces*`, but not on the row at point, where it is quiet.
            Face::SessionFaint => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::SessionFrontTint, LABEL),
            ],
            Face::SessionBullet => &[
                (Face::Text, LABEL),
                (Face::CurrentLine, LABEL),
                (Face::Float, LABEL),
            ],
            // A table's rules are no text, and on the line at point they are seen at 3:1, as a
            // test of their own says.
            Face::SessionTable => &[(Face::Text, LABEL), (Face::Float, MARK)],
            // A listing's header is read as highlighted text is; its names in a terminal's
            // colours, and its details, as a session's marks and quiet text are (ADR 0134).
            Face::DiredHeader => &SYNTAX_PAIRS,
            Face::DiredDirectory
            | Face::DiredSymlink
            | Face::DiredSpecial
            | Face::DiredBrokenSymlink
            | Face::DiredExecutable
            | Face::DiredDetails
            | Face::DiredMark
            | Face::DiredMarked
            | Face::DiredFlagged => &[(Face::Text, LABEL), (Face::CurrentLine, LABEL)],
            // A git status's as a listing's (ADR 0127).
            Face::GitSectionHeading => &SYNTAX_PAIRS,
            // A commit's id, faint (ADR 0354), as a test of its own says further.
            Face::GitBranchHead
            | Face::GitBranchLocal
            | Face::GitBranchRemote
            | Face::GitHash
            | Face::GitDetail
            | Face::GitCommitOverlong
            | Face::GitLane0
            | Face::GitLane1
            | Face::GitLane2
            | Face::GitLane3
            | Face::GitLane4
            | Face::GitLane5
            | Face::GitLane6
            | Face::GitLane7
            | Face::GitTag
            | Face::GitMatch
            | Face::GitAge0
            | Face::GitAge1
            | Face::GitAge2
            | Face::GitAge3
            | Face::GitAge4
            | Face::GitAge5
            | Face::GitAge6
            | Face::GitAge7
            | Face::GitAge8
            | Face::GitAge9
            | Face::GitAge10
            | Face::GitAge11
            | Face::GitAge12
            | Face::GitAge13
            | Face::GitAge14
            | Face::GitAge15
            | Face::GitAge16
            | Face::GitAge17
            | Face::GitUncommitted
            | Face::JejejeAc
            | Face::JejejeWa
            | Face::JejejeTle
            | Face::JejejeRe
            | Face::JejejeSkip
            | Face::JejejeDetail
            | Face::UsageBar
            | Face::UsageWarning
            | Face::UsageCritical => &[(Face::Text, LABEL), (Face::CurrentLine, LABEL)],
            // A diagnostic's wavy line, a mark under text, on what is behind a line, its sign on
            // the gutter's background, and its count on a modeline (ADR 0138).
            Face::DiagnosticError | Face::DiagnosticWarning | Face::DiagnosticInfo => {
                &DIAGNOSTIC_PAIRS
            }
            // A date prompt's days are read on the completion float's background, the text's,
            // and the selected one on its own bar (ADR 0193).
            Face::CalendarToday | Face::CalendarDefault => &[(Face::Text, READ)],
            Face::CalendarSelected => &[(Face::CalendarSelected, READ)],
            // A terminal's colours are read on the text's background, as highlighted text is,
            // but its blacks, greys and whites, which programs draw on one another (ADR 0120).
            Face::TerminalColor1
            | Face::TerminalColor2
            | Face::TerminalColor3
            | Face::TerminalColor4
            | Face::TerminalColor5
            | Face::TerminalColor6
            | Face::TerminalColor9
            | Face::TerminalColor10
            | Face::TerminalColor11
            | Face::TerminalColor12
            | Face::TerminalColor13
            | Face::TerminalColor14 => &[(Face::Text, READ)],
            Face::TerminalColor0
            | Face::TerminalColor7
            | Face::TerminalColor8
            | Face::TerminalColor15 => &[],
            // Drawn as fills or lines, checked as such below.
            Face::Preedit
            | Face::FloatEdge
            | Face::Field
            | Face::Region
            | Face::CompletionSelected
            | Face::SearchMatch
            | Face::SearchCurrent
            | Face::SecondaryCursor
            | Face::TrailingWhitespace
            | Face::DictationProvisional
            | Face::CurrentLine
            | Face::OrgBlock
            | Face::Flash
            | Face::DiffRefineAdded
            | Face::DiffRefineRemoved
            | Face::DiffFiller
            | Face::DiffChanged
            | Face::DiffAddedCurrent
            | Face::DiffRemovedCurrent
            | Face::DiffChangedCurrent
            | Face::StoppedLine
            | Face::CallerLine
            | Face::SessionHeader
            | Face::SessionFrontTint
            | Face::SessionShown
            | Face::SessionPoint
            | Face::SessionPointBar => &[],
        }
    }

    /// The two arrows of a stopped line have one shape, so their colours are far apart in lightness in
    /// every theme (ADR 0371), and its band is a review's, whose floors hold on it.
    #[test]
    fn the_arrows_of_a_stopped_line_are_told_apart_without_their_hue() {
        // CIE L*, from 0 to 100.
        let lightness =
            |face, theme: &Theme| 116.0 * luminance(theme.foreground(face)).cbrt() - 16.0;
        for theme in &themes() {
            let plain = lightness(Face::StoppedArrow, theme);
            let broken = lightness(Face::StoppedArrowBreak, theme);
            let apart = plain - broken;
            assert!(
                apart >= 25.0,
                "{}: {plain:.0} and {broken:.0}",
                theme.name()
            );
            assert_eq!(
                theme.background(Face::StoppedLine),
                theme.background(Face::DiffChangedCurrent)
            );
        }
    }

    /// Every pair's ratio and floor in `theme`, as a Markdown table, for the samples.
    pub(crate) fn ratios(theme: &Theme) -> String {
        let mut table = String::from("| Face | On | Ratio | Floor |\n|---|---|---|---|\n");
        for face in FACES {
            for &(behind, floor) in pairs(face) {
                let floor = borrowed::floor(theme, face, behind, floor);
                let ink = over(theme.foreground(face), theme.background(behind));
                let ratio = contrast(ink, theme.background(behind));
                let short = if ratio < floor { " **short**" } else { "" };
                table += &format!("| {face:?} | {behind:?} | {ratio:.2}{short} | {floor} |\n");
            }
        }
        let apart = |a: Face, b: Face| distance(theme.background(a), theme.background(b));
        table += &format!(
            "\nOKLab distance: SearchCurrent to SearchMatch {:.3}, SearchMatch to Region {:.3}; \
             Question to Text {:.3}\n",
            apart(Face::SearchCurrent, Face::SearchMatch),
            apart(Face::SearchMatch, Face::Region),
            distance(
                theme.foreground(Face::Question),
                theme.foreground(Face::Text)
            ),
        );
        table
    }

    #[test]
    fn faces_are_in_the_order_of_their_index() {
        for (i, &face) in FACES.iter().enumerate() {
            assert_eq!(index(face), i, "{face:?}");
        }
    }

    /// Of every face, only a session's own six (ADR 0165), Org's five (ADR 0228), Markdown's
    /// bold headings (ADR 0246), the space in front's name (ADR 0140), the key list's keys and
    /// groups' names (ADR 0326), a git status's headings and branch, a header's name, a key to press,
    /// on a chip or not, a list's selected name (ADR 0354), a run's place (ADR 0361) and an inlay
    /// hint (ADR 0369) have a font style or a line.
    #[test]
    fn only_a_replys_classes_orgs_markdowns_the_key_lists_and_titles_have_a_look() {
        use crate::pane::Look;
        use oso_platform::text::FontStyle::{Bold, Italic, Regular};
        let looks: Vec<_> = (FACES.iter())
            .map(|face| (*face, Look::of_face(*face)))
            .filter(|(_, look)| *look != Look::default())
            .map(|(face, look)| (face, look.style, look.underlined, look.struck))
            .collect();
        assert_eq!(
            looks,
            [
                (Face::Key, Bold, false, false),
                (Face::SyntaxHeading, Bold, false, false),
                (Face::MenuKey, Bold, false, false),
                (Face::SessionFront, Bold, false, false),
                (Face::GitSectionHeading, Bold, false, false),
                (Face::SessionHeading, Bold, false, false),
                (Face::SessionStrong, Bold, false, false),
                (Face::SessionStrongCode, Bold, false, false),
                (Face::SessionEmphasis, Italic, false, false),
                (Face::SessionLink, Regular, true, false),
                (Face::SessionThinking, Italic, false, false),
                (Face::OrgStrong, Bold, false, false),
                (Face::OrgEmphasis, Italic, false, false),
                (Face::OrgUnderline, Regular, true, false),
                (Face::OrgStrike, Regular, false, true),
                (Face::OrgTodo, Bold, false, false),
                (Face::SyntaxEmphasis, Italic, false, false),
                (Face::KeyListKey, Bold, false, false),
                (Face::KeyListGroup, Bold, false, false),
                (Face::GitBranchHead, Bold, false, false),
                (Face::HeaderName, Bold, false, false),
                (Face::RequestTitle, Bold, false, false),
                (Face::CompletionName, Bold, false, false),
                (Face::CompletionNameMatch, Bold, false, false),
                (Face::RunPlace, Regular, true, false),
                (Face::InlayHint, Italic, false, false),
                (Face::HeaderDevice, Bold, false, false),
                (Face::TellTitle, Bold, false, false),
                (Face::TellFailed, Bold, false, false),
            ]
        );
    }

    /// Org's faces (ADR 0228), in the order of their classes.
    const ORG: [Face; 24] = [
        Face::OrgHeading1,
        Face::OrgHeading2,
        Face::OrgHeading3,
        Face::OrgHeading4,
        Face::OrgHeading5,
        Face::OrgHeading6,
        Face::OrgHeading7,
        Face::OrgHeading8,
        Face::OrgMeta,
        Face::OrgTitle,
        Face::OrgProperty,
        Face::OrgVerbatim,
        Face::OrgCode,
        Face::OrgStrong,
        Face::OrgEmphasis,
        Face::OrgUnderline,
        Face::OrgStrike,
        Face::OrgBullet,
        Face::OrgTable,
        Face::OrgTodo,
        Face::OrgDone,
        Face::OrgTag,
        Face::OrgDate,
        Face::OrgCheckbox,
    ];

    #[test]
    fn every_org_class_has_its_own_face_and_levels_repeat_past_eight() {
        use oso_core::syntax::Highlight;
        let classes = [
            Highlight::OrgHeading(1),
            Highlight::OrgHeading(2),
            Highlight::OrgHeading(3),
            Highlight::OrgHeading(4),
            Highlight::OrgHeading(5),
            Highlight::OrgHeading(6),
            Highlight::OrgHeading(7),
            Highlight::OrgHeading(8),
            Highlight::OrgMeta,
            Highlight::OrgTitle,
            Highlight::OrgProperty,
            Highlight::Verbatim,
            Highlight::Code,
            Highlight::Strong,
            Highlight::Emphasis,
            Highlight::Underline,
            Highlight::Strike,
            Highlight::Bullet,
            Highlight::Table,
            Highlight::Todo,
            Highlight::Done,
            Highlight::Tag,
            Highlight::Date,
            Highlight::Checkbox,
        ];
        assert_eq!(classes.map(Face::of_highlight), ORG);
        assert_eq!(
            Face::of_highlight(Highlight::OrgHeading(9)),
            Face::OrgHeading1
        );
        assert_eq!(
            Face::of_highlight(Highlight::OrgHeading(16)),
            Face::OrgHeading8
        );
        assert_eq!(
            Face::of_highlight(Highlight::OrgHeading(0)),
            Face::OrgHeading1
        );
    }

    /// Each heading level stands apart from the levels beside it, the eighth from the first that
    /// follows it too, in every theme (ADR 0228). Dusk's pale hues, light enough for 7:1 on its
    /// grey, leave its levels 3 and 4 the nearest.
    #[test]
    fn org_heading_levels_stand_apart_from_their_neighbours() {
        for theme in &themes() {
            let levels = &ORG[..8];
            for (n, pair) in levels
                .iter()
                .chain(&levels[..1])
                .collect::<Vec<_>>()
                .windows(2)
                .enumerate()
            {
                let apart = distance(theme.foreground(*pair[0]), theme.foreground(*pair[1]));
                assert!(
                    apart >= 0.04,
                    "{}: levels {} and {} {apart:.3}",
                    theme.name(),
                    n + 1,
                    n % 8 + 2,
                );
            }
        }
    }

    /// Org's text, quiet or not, is never taken for a question, a mark or an escape, as
    /// highlighted text is not (ADR 0228); but for `light`'s emphasis and an escape, which are
    /// closer: the author's choice by eye (ADR 0351, as amended). It is in prose, where an escape
    /// seldom is.
    const NEAR_AN_ESCAPE: [(&str, Face); 1] = [
        // 0.059: an amber, #6d4802, and the escape's orange.
        ("light", Face::OrgEmphasis),
    ];

    #[test]
    fn org_text_is_in_no_colour_a_question_a_mark_or_an_escape_is_drawn_in() {
        let mut near = Vec::new();
        for theme in &themes() {
            for org in ORG {
                let ink = theme.foreground(org);
                for (face, floor) in [
                    (Face::Question, 0.05),
                    (Face::Whitespace, 0.05),
                    (Face::WrapMark, 0.05),
                    (Face::Escape, 0.10),
                ] {
                    let apart = distance(ink, theme.foreground(face));
                    let may_be_near = org == Face::OrgEmphasis;
                    if face == Face::Escape && apart < floor && may_be_near {
                        near.push((theme.name(), org));
                        continue;
                    }
                    assert!(
                        apart >= floor,
                        "{}: {org:?} and {face:?} {apart:.3}",
                        theme.name()
                    );
                }
            }
        }
        assert_eq!(near, NEAR_AN_ESCAPE);
    }

    #[test]
    fn dusk_keeps_the_colours_of_the_m2_steps_that_meet_their_floors() {
        // The constants `pane.rs` drew with before the themes, in linear RGB. The fills of
        // boxes, the modeline, the region, the selected candidate and the current match, an
        // escape's label and a question's words, are the nearest colours that meet the floors
        // instead (ADR 0089).
        let (bg, fg) = ([0.05, 0.05, 0.07, 1.0], [0.90, 0.90, 0.92, 1.0]);
        let float = [0.063, 0.0666, 0.0999, 1.0];
        let before = [
            (Face::Text, fg, bg),
            (Face::Cursor, bg, fg),
            (Face::Warning, [1.0, 0.72, 0.16, 1.0], bg),
            (Face::Preedit, fg, fg),
            (Face::Float, fg, float),
            // The float's hairline and a completion's border gave way to one derived edge
            // (ADR 0299).
            (Face::Prompt, [0.52, 0.57, 0.74, 1.0], float),
            (Face::Field, [0.159, 0.2384, 0.5089, 1.0], bg),
            // A list's match, annotation and key are the nearest colours that meet their
            // floors on a surface's fill instead (ADR 0299), and its label is quiet (ADR 0354).
            (Face::SearchMatch, fg, [0.12, 0.05, 0.005, 1.0]),
        ];
        let themes = themes();
        let dusk = themes.iter().find(|theme| theme.name() == "dusk").unwrap();
        let close = |got: [f32; 4], want: [f32; 4]| {
            got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.004)
        };
        for (face, fg, bg) in before {
            assert!(close(dusk.foreground(face), fg), "{face:?}'s foreground");
            assert!(close(dusk.background(face), bg), "{face:?}'s background");
        }
        assert!(close(dusk.panel().shadow, [0.0024, 0.0027, 0.0044, 0.55]));
    }

    /// Every pair below its floor in every theme, as `theme: face on behind (ratio < floor)`.
    fn short_pairs() -> Vec<String> {
        themes().iter().flat_map(short_pairs_of).collect()
    }

    /// A window not in use, dimmed the most `[ui] inactive_dim` allows, keeps every pair a face
    /// is read in one tier under its floor, the face mixed toward the paper its glyphs carry,
    /// its own background (ADR 0298, amended). A pair short already is `short_pairs`'s to
    /// report.
    #[test]
    fn a_window_not_in_use_keeps_every_face_one_tier_down() {
        let mut short = Vec::new();
        for theme in &themes() {
            for face in FACES {
                let dim = theme.inactive_cap(face).min(INACTIVE_DIM_MOST);
                let ink = unfocused_ink(theme.foreground(face), theme.background(face), dim);
                for &(behind, floor) in pairs(face) {
                    let floor = borrowed::floor(theme, face, behind, floor);
                    let paper = theme.background(behind);
                    let before = contrast(over(theme.foreground(face), paper), paper);
                    let ratio = contrast(over(ink, paper), paper);
                    let (floor, kept) = (tier_down(floor), floor);
                    if ratio < floor && before >= kept {
                        short.push(format!(
                            "{}: {face:?} on {behind:?} at {dim:.3} ({ratio:.2} < {floor})",
                            theme.name()
                        ));
                    }
                }
            }
        }
        assert!(short.is_empty(), "{short:#?}");
    }

    /// Each pair of `theme` short of its floor.
    fn short_pairs_of(theme: &Theme) -> Vec<String> {
        let mut short = Vec::new();
        for face in FACES {
            for &(behind, floor) in pairs(face) {
                let floor = borrowed::floor(theme, face, behind, floor);
                let ink = over(theme.foreground(face), theme.background(behind));
                let ratio = contrast(ink, theme.background(behind));
                if ratio < floor {
                    short.push(format!(
                        "{}: {face:?} on {behind:?} ({ratio:.2} < {floor})",
                        theme.name()
                    ));
                }
            }
        }
        short
    }

    #[test]
    fn every_pair_meets_its_floor_in_every_theme() {
        assert_eq!(short_pairs(), Vec::<String>::new());
    }

    #[test]
    fn the_default_theme_is_dark_and_light_is_its_pair() {
        let names: Vec<_> = themes()
            .iter()
            .map(|theme| (theme.name(), theme.kind()))
            .collect();
        assert_eq!(
            names,
            [
                ("dark", Kind::Dark),
                ("light", Kind::Light),
                ("dusk", Kind::Dark),
                ("amber", Kind::Dark),
                ("dracula", Kind::Dark),
                ("alucard", Kind::Light),
                ("tokyo-night", Kind::Dark),
                ("catppuccin-mocha", Kind::Dark),
                ("kanagawa-dragon", Kind::Dark),
                ("rose-pine", Kind::Dark),
                ("gruvbox-dark-hard", Kind::Dark),
                ("moonfly", Kind::Dark),
                ("oxocarbon", Kind::Dark),
                ("vague", Kind::Dark),
                ("cyberdream", Kind::Dark),
                ("flexoki-light", Kind::Light),
                ("everforest-dark-hard", Kind::Dark),
            ]
        );
    }

    /// A float's background, as the host measures the lists' icons against it (ADR 0253), is
    /// the palette's, in sRGB bytes.
    #[test]
    fn a_face_s_colours_are_given_in_the_srgb_bytes_its_theme_names() {
        for source in sources() {
            let theme = Theme::resolve(source);
            for face in [Face::Text, Face::Float, Face::Warning, Face::Modeline] {
                let (fg, bg) = (source.faces)(face);
                assert_eq!(
                    theme.face_srgb(face),
                    ((source.palette)(fg).bytes(), (source.palette)(bg).bytes()),
                    "{} {face:?}",
                    source.name
                );
            }
        }
    }

    #[test]
    fn a_float_s_background_is_given_in_srgb_bytes() {
        let backgrounds: Vec<_> = sources().iter().map(Source::float_background).collect();
        assert_eq!(
            backgrounds,
            [
                [0x18, 0x1a, 0x22],
                [0xef, 0xf0, 0xf5],
                [0x47, 0x49, 0x59],
                [0x18, 0x14, 0x0c],
                [0x32, 0x34, 0x3f],
                [0xf0, 0xec, 0xdb],
                [0x16, 0x16, 0x1e],
                [0x18, 0x18, 0x25],
                [0x0d, 0x0c, 0x0c],
                [0x1f, 0x1d, 0x2e],
                [0x31, 0x2d, 0x2b],
                [0x12, 0x12, 0x12],
                [0x26, 0x26, 0x26],
                [0x1c, 0x1c, 0x24],
                [0x1e, 0x21, 0x24],
                [0xf5, 0xf3, 0xe8],
                [0x2e, 0x38, 0x3c],
            ]
        );
    }

    /// The current line's band over an Org block's (ADR 0228, step 13) stands apart in a dark
    /// theme: a light theme's background and current line are too near for a band between them
    /// a whole step from both, and one past the current line's holds syntax under 7:1.
    #[test]
    fn the_current_line_stands_apart_on_an_org_blocks_band_in_a_dark_theme() {
        for theme in themes().iter().filter(|theme| theme.kind() == Kind::Dark) {
            let band = theme.background(Face::OrgBlock);
            let step = (oklab(theme.background(Face::CurrentLine))[0] - oklab(band)[0]).abs();
            assert!(
                step >= 0.02,
                "{}: CurrentLine on OrgBlock {step:.3}",
                theme.name()
            );
        }
    }

    #[test]
    fn fills_stand_apart_from_what_they_sit_on() {
        for theme in &themes() {
            let behind_text = theme.background(Face::Text);
            let float = theme.background(Face::Float);
            for (face, behind) in [
                (Face::Region, behind_text),
                (Face::SearchMatch, behind_text),
                (Face::SearchCurrent, behind_text),
                (Face::CompletionSelected, behind_text),
                (Face::Modeline, behind_text),
                (Face::ModelineInactive, behind_text),
                (Face::Float, behind_text),
                (Face::Request, behind_text),
                (Face::Tell, behind_text),
                (Face::Boxed, behind_text),
                // A question's key's chip and an input field sit on a prompt's panel (ADR 0241).
                (Face::MenuKey, theme.panel().prompt),
                (Face::Field, theme.panel().prompt),
                (Face::Field, float),
                (Face::CurrentLine, behind_text),
                (Face::OrgBlock, behind_text),
                (Face::TrailingWhitespace, behind_text),
                (Face::DictationProvisional, behind_text),
                (Face::Flash, behind_text),
                (Face::JumpLabel, behind_text),
                (Face::JumpLabelNext, behind_text),
                (Face::DiffAdded, behind_text),
                (Face::DiffRemoved, behind_text),
                (Face::DiffFileHeader, behind_text),
                (Face::ReviewCommentPerson, behind_text),
                (Face::DiffFiller, behind_text),
                (Face::DiffChanged, behind_text),
                (Face::DiffAddedCurrent, behind_text),
                (Face::DiffRemovedCurrent, behind_text),
                (Face::DiffChangedCurrent, behind_text),
                (Face::DiffRefineAdded, theme.background(Face::DiffAdded)),
                (Face::DiffRefineRemoved, theme.background(Face::DiffRemoved)),
                // A changed line's refined words, over its band (ADR 0199).
                (Face::DiffRefineAdded, theme.background(Face::DiffChanged)),
                (Face::DiffRefineRemoved, theme.background(Face::DiffChanged)),
                // And over the current hunk's changed band (ADR 0201).
                (
                    Face::DiffRefineAdded,
                    theme.background(Face::DiffChangedCurrent),
                ),
                (
                    Face::DiffRefineRemoved,
                    theme.background(Face::DiffChangedCurrent),
                ),
                // The spaces pane's bands, and point's on a section's or the front's (ADR 0140).
                (Face::SessionHeader, behind_text),
                (Face::SessionFrontTint, behind_text),
                (Face::SessionShown, behind_text),
                (Face::SessionShown, theme.background(Face::SessionFrontTint)),
                (Face::SessionPoint, behind_text),
                // The band of the person's message in a native session (ADR 0327).
                (Face::SessionPrompt, behind_text),
                (Face::SessionPoint, theme.background(Face::SessionHeader)),
                (Face::SessionPoint, theme.background(Face::SessionFrontTint)),
            ] {
                let step = (oklab(theme.background(face))[0] - oklab(behind)[0]).abs();
                assert!(step >= 0.02, "{}: {face:?} {step:.3}", theme.name());
            }
            // An annotation's rows' fills, which only a light theme draws (ADR 0209).
            if theme.kind() == Kind::Light {
                for face in AGE_FILLS {
                    let step = (oklab(theme.background(face))[0] - oklab(behind_text)[0]).abs();
                    assert!(step >= 0.02, "{}: {face:?} {step:.3}", theme.name());
                }
            }
        }
    }

    /// A prompt's panel is lit apart from the text, its words read on it (ADR 0241), and a
    /// question's key chips are marks on it with their letters readable (ADR 0326).
    #[test]
    fn a_prompts_panel_stands_out_and_its_words_and_keys_read_on_it() {
        const STEP: f32 = 0.06;
        const LABEL: f32 = 4.5;
        let lightness = |color: [f32; 4]| oklab(color)[0];
        for theme in &themes() {
            let name = theme.name();
            let fill = theme.panel().prompt;
            let step = (lightness(fill) - lightness(theme.background(Face::Text))).abs();
            assert!(step >= STEP, "{name}: the panel on the text {step:.3}");
            for face in [Face::Float, Face::Prompt, Face::Question] {
                let ratio = contrast(over(theme.foreground(face), fill), fill);
                assert!(ratio >= LABEL, "{name}: {face:?} on the panel {ratio:.2}");
            }
            let chip = theme.background(Face::MenuKey);
            let ratio = contrast(chip, fill);
            assert!(ratio >= 3.0, "{name}: a key's chip on the panel {ratio:.2}");
            let ratio = contrast(over(theme.foreground(Face::MenuKey), chip), chip);
            assert!(ratio >= LABEL, "{name}: a key on its chip {ratio:.2}");
        }
    }

    /// The keys and words on a float's bottom edge read on every fill a float has, as they sit
    /// in a tab of the float's own (ADR 0315).
    #[test]
    fn the_keys_on_a_float_s_edge_read_on_every_fill() {
        const LABEL: f32 = 4.5;
        for theme in &themes() {
            let name = theme.name();
            let fills = [FloatFill::Prompt, FloatFill::Surface, FloatFill::Content];
            for fill in fills {
                let paper = theme.float_fill(fill);
                for face in [Face::Key, Face::Prompt] {
                    let ratio = contrast(over(theme.foreground(face), paper), paper);
                    assert!(ratio >= LABEL, "{name}: {face:?} on {fill:?} {ratio:.2}");
                }
            }
        }
    }

    /// What the composer's float says reads on its fill: the words that warn and its mode's, in
    /// their faces, at 4.5:1, as labels, and the send's mark on its first row at 3:1, as marks
    /// (ADR 0305, ADR 0308). Its keys and dim words are checked on every fill above.
    #[test]
    fn the_composers_warnings_and_marks_read_on_its_fill() {
        for theme in &themes() {
            let name = theme.name();
            let paper = theme.float_fill(FloatFill::Composer);
            for face in [
                Face::Warning,
                Face::SessionCode,
                Face::DiagnosticInfo,
                Face::DiagnosticError,
            ] {
                let ratio = contrast(over(theme.foreground(face), paper), paper);
                assert!(ratio >= 4.5, "{name}: {face:?} {ratio:.2}");
            }
            for face in [Face::Float, Face::Prompt, Face::DiagnosticInfo] {
                let ratio = contrast(over(theme.foreground(face), paper), paper);
                assert!(ratio >= 3.0, "{name}: the mark in {face:?} {ratio:.2}");
            }
        }
    }

    /// A toast's text reads on its panel, and an error toast's mark and edge stand out on it
    /// (ADR 0301): the text at 4.5:1, the mark and the edge at 3:1, as marks.
    #[test]
    fn a_toast_reads_on_its_panel() {
        for theme in &themes() {
            let name = theme.name();
            let paper = theme.float_fill(FloatFill::Surface);
            let text = contrast(over(theme.foreground(Face::Text), paper), paper);
            assert!(text >= 4.5, "{name}: the text on a toast {text:.2}");
            let error = contrast(over(theme.foreground(Face::EchoError), paper), paper);
            assert!(
                error >= 3.0,
                "{name}: an error's mark on a toast {error:.2}"
            );
        }
    }

    /// The key list's words read on its panel (ADR 0117): its titles, its names, what leads to
    /// more keys and its own keys, as labels at 4.5:1.
    #[test]
    fn the_key_list_reads_on_its_panel() {
        for theme in &themes() {
            let paper = theme.float_fill(FloatFill::Surface);
            for face in [
                Face::MenuTitle,
                Face::Text,
                Face::KeyListPrefix,
                Face::KeyListKey,
                Face::KeyListGroup,
                Face::Key,
                Face::Prompt,
            ] {
                let ratio = contrast(over(theme.foreground(face), paper), paper);
                assert!(ratio >= 4.5, "{}: {face:?} {ratio:.2}", theme.name());
            }
        }
    }

    /// The bar at point in the spaces pane is a mark on the point's band and beside the text's
    /// background, at 3:1 (ADR 0140).
    #[test]
    fn the_spaces_bar_stands_out_on_the_points_band() {
        for theme in &themes() {
            let bar = theme.background(Face::SessionPointBar);
            for behind in [Face::SessionPoint, Face::Text] {
                let ratio = contrast(bar, theme.background(behind));
                assert!(ratio >= 3.0, "{}: on {behind:?} {ratio:.2}", theme.name());
            }
        }
    }

    /// A notice waits for no answer, and is not taken for a request at a glance (ADR 0393): its ground and its
    /// title are in other hues. Its mark and its words say so too, where no colour is seen.
    #[test]
    fn a_notice_is_apart_from_a_request() {
        for theme in &themes() {
            let name = theme.name();
            let grounds = distance(
                theme.background(Face::Tell),
                theme.background(Face::Request),
            );
            assert!(grounds >= 0.02, "{name}: the grounds {grounds:.3}");
            let titles = distance(
                theme.foreground(Face::TellTitle),
                theme.foreground(Face::RequestTitle),
            );
            assert!(titles >= 0.09, "{name}: the titles {titles:.3}");
        }
    }

    /// A filled chip is a mark on every panel it is drawn on, at 3:1 (ADR 0326).
    #[test]
    fn a_filled_chip_stands_out_on_its_panel() {
        for theme in &themes() {
            let name = theme.name();
            let filled = theme.background(Face::MenuKey);
            for under in [Face::Text, Face::Float, Face::Request] {
                let ratio = contrast(filled, theme.background(under));
                assert!(ratio >= 3.0, "{name}: on {under:?} {ratio:.2}");
            }
        }
    }

    /// A secondary cursor's outline stands out on the text's background, as WCAG asks of
    /// what is no text, at 3:1, and less than the cursor box, so the primary is the one that
    /// stands out (ADR 0091).
    #[test]
    fn a_secondary_cursor_is_seen_and_dimmer_than_the_primary() {
        for theme in &themes() {
            let behind = theme.background(Face::Text);
            let outline = contrast(theme.background(Face::SecondaryCursor), behind);
            let primary = contrast(theme.background(Face::Cursor), behind);
            assert!(outline >= 3.0, "{}: {outline:.2}", theme.name());
            assert!(
                outline < primary,
                "{}: {outline:.2} {primary:.2}",
                theme.name()
            );
        }
    }

    #[test]
    fn what_fills_a_line_stands_apart_from_the_current_lines_band() {
        for theme in &themes() {
            let band = theme.background(Face::CurrentLine);
            for face in [
                Face::Region,
                Face::SearchMatch,
                Face::SearchCurrent,
                Face::TrailingWhitespace,
                Face::DictationProvisional,
                Face::Flash,
                Face::JumpLabel,
                Face::JumpLabelNext,
            ] {
                let apart = distance(theme.background(face), band);
                assert!(apart >= 0.05, "{}: {face:?} {apart:.3}", theme.name());
            }
        }
    }

    /// The flash is no fill the cursor's row can have for another reason, so it never reads as
    /// a region or a match there.
    #[test]
    fn the_flash_stands_apart_from_every_other_fill() {
        for theme in &themes() {
            let flash = theme.background(Face::Flash);
            for face in [
                Face::Region,
                Face::SearchMatch,
                Face::SearchCurrent,
                Face::TrailingWhitespace,
                Face::DictationProvisional,
                Face::CompletionSelected,
                Face::JumpLabel,
                Face::JumpLabelNext,
            ] {
                let apart = distance(theme.background(face), flash);
                assert!(apart >= 0.05, "{}: {face:?} {apart:.3}", theme.name());
            }
        }
    }

    #[test]
    fn the_current_lines_number_stands_apart_from_the_others() {
        for theme in &themes() {
            let current = theme.foreground(Face::LineNumberCurrent);
            let apart = distance(current, theme.foreground(Face::LineNumber));
            assert!(apart >= 0.05, "{}: {apart:.3}", theme.name());
        }
    }

    #[test]
    fn a_wrap_mark_is_in_no_colour_text_or_a_whitespace_mark_is_drawn_in() {
        for theme in &themes() {
            let mark = theme.foreground(Face::WrapMark);
            let text = [
                Face::Text,
                Face::Preedit,
                Face::Escape,
                Face::Boxed,
                Face::Warning,
                Face::Whitespace,
            ];
            for face in text {
                let apart = distance(mark, theme.foreground(face));
                assert!(apart >= 0.05, "{}: {face:?} {apart:.3}", theme.name());
            }
        }
    }

    #[test]
    fn a_whitespace_mark_is_in_no_colour_text_is_drawn_in() {
        for theme in &themes() {
            let mark = theme.foreground(Face::Whitespace);
            let text = [
                Face::Text,
                Face::Preedit,
                Face::Escape,
                Face::Boxed,
                Face::Warning,
            ];
            for face in text {
                let apart = distance(mark, theme.foreground(face));
                assert!(apart >= 0.05, "{}: {face:?} {apart:.3}", theme.name());
            }
        }
    }

    /// What a session does, above its composer (ADR 0327), is read there: on the text's background and on
    /// the current line's band, in the shadow of the composer's float at its strongest, at the float's edge.
    #[test]
    fn what_a_session_does_is_read_in_its_composers_shadow() {
        for theme in &themes() {
            let (name, panel) = (theme.name(), theme.panel());
            // The shadow's edge is `shadow_down` below the float's, and fades as a normal distribution.
            let x = f64::from(panel.shadow_down / panel.shadow_sigma);
            let steps = 4000;
            let density = |x: f64| (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
            let step = x / f64::from(steps);
            let within: f64 = (0..steps)
                .map(|at| density((f64::from(at) + 0.5) * step) * step)
                .sum();
            #[expect(clippy::cast_possible_truncation, reason = "a share of one")]
            let share = (0.5 - within) as f32;
            let [r, g, b, a] = panel.shadow;
            for behind in [Face::Text, Face::CurrentLine] {
                let paper = over([r, g, b, a * share], theme.background(behind));
                let ratio = contrast(theme.foreground(Face::Prompt), paper);
                assert!(ratio >= 4.5, "{name}: on {behind:?} {ratio:.2}");
            }
        }
    }

    /// The three strengths of text (ADR 0354): the faint one is read where it is drawn, and each is
    /// told from the next.
    #[test]
    fn faint_text_is_read_and_stands_apart_from_the_quiet_text() {
        for theme in &themes() {
            let name = theme.name();
            let faint = theme.foreground(Face::GitHash);
            for face in [Face::HeaderFaint, Face::SessionFaint, Face::CompletionCount] {
                assert_eq!(theme.foreground(face), faint, "{name}: {face:?}");
            }
            for behind in [Face::Text, Face::CurrentLine, Face::Float, Face::Request] {
                let ratio = contrast(faint, theme.background(behind));
                assert!(ratio >= 4.5, "{name}: faint on {behind:?} {ratio:.2}");
            }
            // The quiet text's two colours, in a buffer and in a list.
            for quiet in [Face::GitDetail, Face::CompletionAnnotation] {
                let quiet_ink = theme.foreground(quiet);
                let apart = distance(faint, quiet_ink);
                assert!(apart >= 0.05, "{name}: faint and {quiet:?} {apart:.3}");
                let paper = theme.background(Face::Text);
                let ratios = [Face::Text, quiet, Face::GitHash]
                    .map(|face| contrast(theme.foreground(face), paper));
                assert!(ratios.is_sorted_by(|a, b| a > b), "{name}: {ratios:?}");
            }
            // It has a hue in every theme, and is taken for nothing that a hue says beside it.
            for beside in [
                Face::SessionLink,
                Face::SessionCode,
                Face::CompletionBinding,
                Face::Warning,
                Face::EchoError,
            ] {
                let apart = distance(faint, theme.foreground(beside));
                assert!(apart >= 0.05, "{name}: faint and {beside:?} {apart:.3}");
            }
        }
    }

    /// An inlay hint is quiet, and is read in a selection, a match or a flash (ADR 0369). On the
    /// current match, which a hint is on only where the match goes past it, that is to be noticed,
    /// as a mark is.
    #[test]
    fn an_inlay_hint_is_read_on_every_fill_that_text_is_selected_or_found_on() {
        for theme in &themes() {
            let name = theme.name();
            let ink = theme.foreground(Face::InlayHint);
            for (behind, floor) in [
                (Face::Region, 4.5),
                (Face::SearchMatch, 4.5),
                (Face::SearchCurrent, 3.0),
                (Face::Flash, 4.5),
            ] {
                let ratio = contrast(ink, theme.background(behind));
                assert!(ratio >= floor, "{name}: a hint on {behind:?} {ratio:.2}");
            }
        }
    }

    /// An age in `*Spaces*` is quiet on the row at point (ADR 0354, step 6): its fill is too near the
    /// faint text in some theme, and the quiet text is read on it in each.
    #[test]
    fn an_age_is_read_on_every_row_of_spaces() {
        let on = |theme: &Theme, face, behind| {
            contrast(theme.foreground(face), theme.background(behind))
        };
        for theme in &themes() {
            let name = theme.name();
            for behind in [Face::Text, Face::SessionFrontTint] {
                let ratio = on(theme, Face::SessionFaint, behind);
                assert!(ratio >= 4.5, "{name}: faint on {behind:?} {ratio:.2}");
            }
            let ratio = on(theme, Face::SessionQuiet, Face::SessionPoint);
            assert!(ratio >= 4.5, "{name}: quiet on the row at point {ratio:.2}");
        }
        let near = |theme: &Theme| on(theme, Face::SessionFaint, Face::SessionPoint) < 4.5;
        assert!(
            themes().iter().any(near),
            "the row at point needs no other face"
        );
    }

    #[test]
    fn what_a_completion_matched_stands_apart_from_the_rest_of_its_text() {
        for theme in &themes() {
            let matched = theme.foreground(Face::CompletionMatch);
            let apart = distance(matched, theme.foreground(Face::Text));
            assert!(apart >= 0.05, "{}: {apart:.3}", theme.name());
        }
    }

    #[test]
    fn a_questions_words_are_in_no_colour_buffer_text_is_drawn_in() {
        for theme in &themes() {
            let question = theme.foreground(Face::Question);
            for face in [Face::Text, Face::Escape, Face::Boxed, Face::Warning] {
                let apart = distance(question, theme.foreground(face));
                assert!(apart >= 0.05, "{}: {face:?} {apart:.3}", theme.name());
            }
        }
    }

    /// The syntax faces, in the order of [`index`].
    pub(crate) const SYNTAX: [Face; 12] = [
        Face::SyntaxComment,
        Face::SyntaxString,
        Face::SyntaxKeyword,
        Face::SyntaxType,
        Face::SyntaxFunction,
        Face::SyntaxConstant,
        Face::SyntaxProperty,
        Face::SyntaxMacro,
        Face::SyntaxHeading,
        Face::SyntaxEmphasis,
        Face::SyntaxLink,
        Face::SyntaxMarkup,
    ];

    /// Highlighted text keeps the distances plain text keeps: a question's words, the marks
    /// and an escape's label are never taken for it (ADR 0111). An escape's label has no box,
    /// so a real `^M` in highlighted text must stand further apart from text that reads `^M`.
    #[test]
    fn highlighted_text_is_in_no_colour_a_question_a_mark_or_an_escape_is_drawn_in() {
        for theme in &themes() {
            for syntax in SYNTAX {
                let ink = theme.foreground(syntax);
                for (face, floor) in [
                    (Face::Question, 0.05),
                    (Face::Whitespace, 0.05),
                    (Face::WrapMark, 0.05),
                    (Face::Escape, 0.10),
                ] {
                    let apart = distance(ink, theme.foreground(face));
                    assert!(
                        apart >= floor,
                        "{}: {syntax:?} and {face:?} {apart:.3}",
                        theme.name()
                    );
                }
            }
        }
    }

    /// The syntax colours as the author accepted them (ADR 0111, ADR 0351), in the order of [`SYNTAX`].
    #[test]
    fn the_syntax_faces_keep_the_authors_pick() {
        let picked = [
            (
                "dark",
                [
                    0xb2b0aa, 0xa1a7eb, 0xc695e0, 0x3cbd93, 0xe48eb4, 0x00bbe2, 0xeceef4, 0xfd84bf,
                    0xeceef4, 0xeceef4, 0x0bbcb9, 0x7d8399,
                ],
            ),
            (
                "light",
                [
                    0x444345, 0x3837c0, 0x5536a9, 0x384d6b, 0x882757, 0x002ee0, 0x15161b, 0x900636,
                    0x15161b, 0x15161b, 0x06525e, 0x6f6d60,
                ],
            ),
            (
                "dusk",
                [
                    0xf3f3f6, 0xf3f3f6, 0xf3f3f6, 0x8efede, 0xf3f3f6, 0xb0fdf4, 0xf3f3f6, 0xf3f3f6,
                    0xf3f3f6, 0xf3f3f6, 0x76fffb, 0xb7b9c9,
                ],
            ),
        ];
        for (theme, (name, colours)) in themes().iter().zip(picked) {
            assert_eq!(theme.name(), name);
            for (face, colour) in SYNTAX.iter().zip(colours) {
                assert_eq!(
                    theme.foreground(*face),
                    rgb(colour).linear(),
                    "{name}: {face:?}"
                );
            }
        }
    }

    #[test]
    fn every_highlight_has_its_own_face() {
        use oso_core::syntax::Highlight;
        let all = [
            Highlight::Comment,
            Highlight::String,
            Highlight::Keyword,
            Highlight::Type,
            Highlight::Function,
            Highlight::Constant,
            Highlight::Property,
            Highlight::Macro,
            Highlight::Heading,
            Highlight::PlainEmphasis,
            Highlight::Link,
            Highlight::Markup,
        ];
        assert_eq!(all.map(Face::of_highlight), SYNTAX);
    }

    /// OKLab's hue of a linear colour, in degrees.
    fn hue(color: [f32; 4]) -> f32 {
        let [_, a, b] = oklab(color);
        b.atan2(a).to_degrees()
    }

    /// Faces that must be told apart (ADR 0089). The two search fills were 0.15 apart in
    /// OKLab and still read as one, both amber, so they also differ by hue.
    #[test]
    fn faces_that_must_be_told_apart_are_told_apart() {
        for theme in &themes() {
            let fill = |face| theme.background(face);
            let name = theme.name();
            let current = fill(Face::SearchCurrent);
            let others = fill(Face::SearchMatch);
            let turn = (hue(current) - hue(others)).rem_euclid(360.0);
            assert!(
                turn.min(360.0 - turn) >= 90.0,
                "{name}: the search fills' hues"
            );
            for (a, b) in [
                (Face::SearchCurrent, Face::SearchMatch),
                (Face::SearchMatch, Face::Region),
                (Face::SearchCurrent, Face::Region),
                (Face::JumpLabel, Face::JumpLabelNext),
            ] {
                let apart = distance(fill(a), fill(b));
                assert!(apart >= 0.09, "{name}: {a:?} and {b:?} {apart:.3}");
            }
            // A label is never taken for an escape, a box, a match or the region (ADR 0116). An
            // escape has no box, so its label's own colour is what a label's fill must not be.
            for label in [Face::JumpLabel, Face::JumpLabelNext] {
                let colours = [
                    ("Escape's label", theme.foreground(Face::Escape)),
                    ("Boxed", fill(Face::Boxed)),
                    ("SearchMatch", fill(Face::SearchMatch)),
                    ("SearchCurrent", fill(Face::SearchCurrent)),
                    ("Region", fill(Face::Region)),
                ];
                for (what, colour) in colours {
                    let apart = distance(fill(label), colour);
                    assert!(apart >= 0.09, "{name}: {label:?} and {what} {apart:.3}");
                }
            }
        }
    }

    /// Code a server says is unnecessary is faded, syntax colours kept, and stays read at 4.5:1
    /// on the background and the current line's band (ADR 0138, the author's choice), and so
    /// does a conflict's marker on the headers' band (ADR 0335).
    #[test]
    fn faded_text_is_read_on_the_background_and_the_band() {
        let read = [
            Face::Text,
            Face::SyntaxComment,
            Face::SyntaxString,
            Face::SyntaxKeyword,
            Face::SyntaxType,
            Face::SyntaxFunction,
            Face::SyntaxConstant,
            Face::SyntaxProperty,
            Face::SyntaxMacro,
            Face::SyntaxHeading,
            Face::SyntaxEmphasis,
            Face::SyntaxLink,
        ];
        for theme in &themes() {
            for face in read {
                for behind in [Face::Text, Face::CurrentLine, Face::DiffHunkHeader] {
                    let paper = theme.background(behind);
                    let ratio = contrast(theme.faded(face), paper);
                    let plain = contrast(theme.foreground(face), paper);
                    // A palette of others may have a colour under 4.5:1 on a band (ADR 0376): it is
                    // not faded further.
                    if borrowed::of(theme).is_some() && plain < 5.5 {
                        assert!(ratio >= plain.min(4.5) - 1e-3, "{}: {face:?}", theme.name());
                        continue;
                    }
                    assert!(
                        ratio >= 4.5,
                        "{}: {face:?} faded on {behind:?} {ratio:.2}",
                        theme.name()
                    );
                    // Faded is dimmer than it was, so it reads as faded.
                    assert!(ratio < plain);
                }
            }
        }
    }

    /// An error, a warning and information are told apart by their colour, in the text, the
    /// gutter and the modeline, and an error from the warning face's `lsp!` (ADR 0138).
    #[test]
    fn a_diagnostics_severities_are_told_apart() {
        for theme in &themes() {
            let name = theme.name();
            let ink = |face| theme.foreground(face);
            for (a, b) in [
                (Face::DiagnosticError, Face::DiagnosticWarning),
                (Face::DiagnosticWarning, Face::DiagnosticInfo),
                (Face::DiagnosticError, Face::DiagnosticInfo),
                (Face::DiagnosticError, Face::Warning),
            ] {
                let apart = distance(ink(a), ink(b));
                assert!(apart >= 0.09, "{name}: {a:?} and {b:?} {apart:.3}");
            }
        }
    }

    /// A pane's filler rows are shaded (ADR 0199): the shade is seen on its band, and stays
    /// quieter than a label, so that it never reads as text.
    #[test]
    fn a_fillers_shade_is_seen_and_quiet() {
        for theme in &themes() {
            let ratio = contrast(
                theme.foreground(Face::DiffFiller),
                theme.background(Face::DiffFiller),
            );
            assert!((1.6..3.0).contains(&ratio), "{}: {ratio:.2}", theme.name());
        }
    }

    /// Only a review's bands hold text below the 7:1 of every other fill (ADR 0201): the current
    /// hunk's bands in the two panes 4.5:1, and the other hunks' bands 6:1 for highlighted
    /// text, the text's colour keeping 7:1 on them. The exception is these faces, and no other.
    #[test]
    fn only_a_reviews_bands_hold_text_below_seven() {
        let current = [
            Face::DiffAddedCurrent,
            Face::DiffRemovedCurrent,
            Face::DiffChangedCurrent,
        ];
        let muted = [Face::DiffAdded, Face::DiffRemoved, Face::DiffChanged];
        for (list, syntax) in [(&TEXT[..], false), (&SYNTAX_PAIRS[..], true)] {
            for &(face, floor) in list {
                if current.contains(&face) {
                    assert_eq!(floor, 4.5, "{face:?}");
                } else if syntax && muted.contains(&face) {
                    assert_eq!(floor, 6.0, "{face:?}");
                } else {
                    assert_eq!(floor, 7.0, "{face:?}");
                }
            }
        }
        // And they are told from the other hunks' bands.
        for theme in &themes() {
            for (strong, muted) in [
                (Face::DiffAddedCurrent, Face::DiffAdded),
                (Face::DiffRemovedCurrent, Face::DiffRemoved),
                (Face::DiffChangedCurrent, Face::DiffChanged),
            ] {
                let apart = distance(theme.background(strong), theme.background(muted));
                assert!(apart >= 0.05, "{}: {strong:?} {apart:.3}", theme.name());
            }
        }
    }

    /// A review's person's and agent's labels are told apart by their colour, besides their
    /// words, and the added and removed bands by theirs (ADR 0122).
    #[test]
    fn a_reviews_authors_and_sides_are_told_apart() {
        for theme in &themes() {
            let name = theme.name();
            let labels = distance(
                theme.foreground(Face::ReviewCommentPerson),
                theme.foreground(Face::ReviewCommentAgent),
            );
            assert!(labels >= 0.09, "{name}: the labels {labels:.3}");
            let bands = distance(
                theme.background(Face::DiffAdded),
                theme.background(Face::DiffRemoved),
            );
            assert!(bands >= 0.05, "{name}: the bands {bands:.3}");
            // A changed line's band is told from the others a review's lines have, and less
            // far from the headers' and the cards', whose rows say what they are in their own
            // words (ADR 0199): a light theme's bands are all pale, to keep text at 7:1.
            for (other, floor) in [
                (Face::DiffAdded, 0.035),
                (Face::DiffRemoved, 0.035),
                (Face::DiffFiller, 0.035),
                (Face::DiffFileHeader, 0.02),
                (Face::ReviewCommentPerson, 0.02),
            ] {
                let apart = distance(theme.background(Face::DiffChanged), theme.background(other));
                assert!(apart >= floor, "{name}: changed and {other:?} {apart:.3}");
            }
        }
    }

    /// What only a native session's rows are drawn in (ADR 0165), a tool's name, an agent's mark
    /// and a running mark, is in no colour a reply's text has: not its Markdown's, nor a fence's
    /// code's. And its bands are told apart from a change's.
    /// Each of a session's seven states is told from the others by its mark's colour alone
    /// (ADR 0131, as amended), in every theme. `pairs` holds each to a label's contrast on the
    /// rows it is drawn on.
    #[test]
    fn a_sessions_states_are_told_apart_by_colour() {
        let marks = [
            Face::SessionAlert,
            Face::SessionWorking,
            Face::SessionDone,
            Face::SessionFailed,
            Face::SessionReview,
            Face::SessionIdle,
            Face::SessionQuiet,
        ];
        for theme in &themes() {
            let name = theme.name();
            for (at, a) in marks.iter().enumerate() {
                for b in &marks[at + 1..] {
                    let apart = distance(theme.foreground(*a), theme.foreground(*b));
                    assert!(apart >= 0.05, "{name}: {a:?} and {b:?} {apart:.3}");
                }
            }
        }
    }

    #[test]
    fn a_native_sessions_rows_are_told_from_a_replys_text() {
        for theme in &themes() {
            let name = theme.name();
            let ink = |face| theme.foreground(face);
            let replys = [
                Face::SessionCode,
                Face::SessionBullet,
                Face::SessionTable,
                Face::SessionHeading,
                Face::SessionStrong,
                Face::SessionStrongCode,
                Face::SessionEmphasis,
                Face::SessionLink,
            ];
            for row in [
                Face::SessionTool,
                Face::SessionBriefMark,
                Face::SessionRunning,
            ] {
                for reply in SYNTAX.into_iter().chain(replys) {
                    let apart = distance(ink(row), ink(reply));
                    assert!(apart >= 0.05, "{name}: {row:?} and {reply:?} {apart:.3}");
                }
            }
            let rules = contrast(ink(Face::SessionTable), theme.background(Face::CurrentLine));
            assert!(rules >= 3.0, "{name}: a table's rules {rules:.2}");
            // A table's rules pass for no frame, guide or quiet word of oso's.
            for row in [
                Face::SessionQuiet,
                Face::SessionAlert,
                Face::SessionWorking,
                Face::SessionFailed,
                Face::DiffAdded,
                Face::DiffRemoved,
            ] {
                let apart = distance(ink(Face::SessionTable), ink(row));
                assert!(
                    apart >= 0.05,
                    "{name}: a table's rules and {row:?} {apart:.3}"
                );
            }
            let apart = distance(ink(Face::SessionTool), ink(Face::SessionCode));
            assert!(apart >= 0.09, "{name}: a tool's name and code {apart:.3}");
            // Who said it is never in doubt: the person's bar is in the text's colour (ADR 0327).
            let bars = [Face::SessionPromptMark, Face::SessionBriefMark];
            let [said, brief] = bars.map(ink);
            assert_eq!(said, ink(Face::Text), "{name}");
            let apart = distance(said, brief);
            assert!(
                apart >= 0.09,
                "{name}: the person's bar and an agent's {apart:.3}"
            );
            // Their band is seen at a glance, is in no hue, and passes for no other fill.
            let band = theme.background(Face::SessionPrompt);
            let [_, a, b] = oklab(band);
            assert!(a.hypot(b) < 0.015, "{name}: the person's band is neutral");
            let others = [
                (Face::Text, 0.08),
                (Face::CurrentLine, 0.05),
                (Face::Region, 0.05),
                (Face::OrgBlock, 0.05),
                (Face::Request, 0.03),
                (Face::DiffAdded, 0.05),
                (Face::DiffRemoved, 0.05),
            ];
            for (fill, floor) in others {
                let apart = distance(band, theme.background(fill));
                assert!(
                    apart >= floor,
                    "{name}: the person's band and {fill:?} {apart:.3}"
                );
            }
        }
    }

    /// An escape's label is never taken for a native session's inline code, a bullet, a tool's
    /// name or a brief's heading, which hold text of others' (ADR 0111, ADR 0165).
    #[test]
    fn a_native_sessions_text_is_in_no_colour_an_escape_is_drawn_in() {
        for theme in &themes() {
            for face in [
                Face::SessionCode,
                Face::SessionBullet,
                Face::SessionTool,
                Face::SessionBriefMark,
                Face::SessionHeading,
                Face::SessionStrong,
                Face::SessionStrongCode,
                Face::SessionEmphasis,
                Face::SessionLink,
                Face::SessionThinking,
            ] {
                for (other, floor) in [
                    (Face::Whitespace, 0.05),
                    (Face::WrapMark, 0.05),
                    (Face::Escape, 0.10),
                ] {
                    let apart = distance(theme.foreground(face), theme.foreground(other));
                    assert!(
                        apart >= floor,
                        "{}: {face:?} and {other:?} {apart:.3}",
                        theme.name()
                    );
                }
            }
        }
    }

    /// The icons of a native session's tools are told apart by their colour, besides their
    /// shapes (ADR 0165, ADR 0355).
    #[test]
    fn a_native_sessions_tool_icons_are_told_apart() {
        let icons = [
            Face::SessionIconRead,
            Face::SessionIconWrite,
            Face::SessionIconShell,
            Face::SessionIconSearch,
            Face::SessionIconAgent,
            Face::SessionIconWeb,
            Face::SessionIconTask,
            Face::SessionIconOther,
        ];
        for theme in &themes() {
            for (i, a) in icons.iter().enumerate() {
                for b in &icons[i + 1..] {
                    let apart = distance(theme.foreground(*a), theme.foreground(*b));
                    assert!(
                        apart >= 0.04,
                        "{}: {a:?} and {b:?} {apart:.3}",
                        theme.name()
                    );
                }
            }
        }
    }

    /// A jump's label fills are no other face's, nor near one: whatever else a frame fills or
    /// draws a line in, a label stands apart from it (ADR 0116).
    #[test]
    fn a_labels_fill_is_no_other_faces() {
        for theme in &themes() {
            for label in [Face::JumpLabel, Face::JumpLabelNext] {
                let fill = theme.background(label);
                for face in FACES {
                    if matches!(face, Face::JumpLabel | Face::JumpLabelNext) {
                        continue;
                    }
                    let other = theme.background(face);
                    assert_ne!(fill, other, "{}: {label:?} and {face:?}", theme.name());
                    let apart = distance(fill, other);
                    assert!(
                        apart >= 0.05,
                        "{}: {label:?} and {face:?} {apart:.3}",
                        theme.name()
                    );
                }
            }
        }
    }

    /// A terminal's colours 1 to 6 and 9 to 14 are read on the text's background at 7:1, the
    /// floor highlighted text has there (ADR 0120).
    #[test]
    fn a_terminals_colours_are_read_on_the_text_background() {
        for theme in &themes() {
            let behind = theme.background(Face::Text);
            for n in [1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14] {
                let face = TERMINAL[n];
                let ratio = contrast(over(theme.foreground(face), behind), behind);
                let floor = borrowed::floor(theme, face, Face::Text, 7.0);
                assert!(ratio >= floor, "{}: {face:?} {ratio:.2}", theme.name());
            }
        }
    }

    /// The colours a terminal's engine is given are the faces' (ADR 0120).
    #[test]
    fn a_terminal_palette_is_the_faces_colours() {
        let linear = |[r, g, b]: [u8; 3]| rgb(u32::from_be_bytes([0, r, g, b])).linear();
        for (theme, source) in themes().iter().zip(sources()) {
            let palette = source.terminal_palette();
            let name = theme.name();
            assert_eq!(
                linear(palette.foreground),
                theme.foreground(Face::Text),
                "{name}"
            );
            assert_eq!(
                linear(palette.background),
                theme.background(Face::Text),
                "{name}"
            );
            assert_eq!(
                linear(palette.cursor),
                theme.background(Face::Cursor),
                "{name}"
            );
            for (n, colour) in palette.ansi.iter().enumerate() {
                let face = TERMINAL[n];
                assert_eq!(linear(*colour), theme.foreground(face), "{name}: {face:?}");
            }
        }
        let dark = sources()[0].terminal_palette();
        assert_eq!(dark.background, [0x0d, 0x0e, 0x12]);
        assert_eq!(dark.ansi[1], [0xff, 0x8f, 0x87]);
    }

    #[test]
    fn corrected_coverage_keeps_its_ends_and_follows_the_ink() {
        let full = TextGamma { strength: 1.0 };
        let (light, dark) = (0.80, 0.03);
        for (ink, paper) in [(light, dark), (dark, light)] {
            assert_eq!(corrected_coverage(0.0, ink, paper, full), 0.0);
            assert!((corrected_coverage(1.0, ink, paper, full) - 1.0).abs() < 1e-5);
        }
        // Light text on dark comes out lighter than linear blending gives, dark text on light
        // heavier.
        assert!(corrected_coverage(0.5, light, dark, full) < 0.4);
        assert!(corrected_coverage(0.5, dark, light, full) > 0.6);
        let none = TextGamma { strength: 0.0 };
        assert_eq!(corrected_coverage(0.5, light, dark, none), 0.5);
        assert_eq!(corrected_coverage(0.5, 0.4, 0.4, full), 0.5);
    }

    #[test]
    fn corrected_coverage_gives_what_blending_in_srgb_gives() {
        let full = TextGamma { strength: 1.0 };
        let (ink, paper) = (0.80, 0.03);
        for step in 0..=10 {
            let coverage = step as f32 / 10.0;
            let a = corrected_coverage(coverage, ink, paper, full);
            let linear = a * ink + (1.0 - a) * paper;
            let srgb = coverage * encode(ink) + (1.0 - coverage) * encode(paper);
            assert!((encode(linear) - srgb).abs() < 1e-4, "{coverage}");
        }
    }

    // --- Text dimmed while unfocused (ADR 0260) ---

    /// The dimming at the setting's translucency `t`.
    fn dim_at(t: f32) -> f32 {
        unfocused_dim(1.0 - t)
    }

    #[test]
    fn opaque_frames_are_not_dimmed() {
        assert_eq!(unfocused_dim(1.0), 0.0);
        assert_eq!(unfocused_dim(1.5), 0.0, "out of range is clamped");
    }

    #[test]
    fn the_dimming_is_clear_at_the_default_and_bounded_at_the_most() {
        let close = |got: f32, want: f32| (got - want).abs() < 1e-3;
        assert!(close(dim_at(0.4), 0.3), "the default: {}", dim_at(0.4));
        assert!(close(dim_at(0.9), 0.45), "the most: {}", dim_at(0.9));
        // It rises with the setting, faster first.
        let steps: Vec<f32> = (0..=9).map(|i| dim_at(i as f32 / 10.0)).collect();
        for pair in steps.windows(2) {
            assert!(pair[0] < pair[1], "{steps:?}");
        }
        assert!(steps[1] - steps[0] > steps[9] - steps[8], "{steps:?}");
    }

    #[test]
    fn dimmed_text_stays_readable_at_the_most_in_every_theme() {
        for theme in themes() {
            let (ink, paper) = (theme.foreground(Face::Text), theme.background(Face::Text));
            let at = |t| contrast(unfocused_ink(ink, paper, dim_at(t)), paper);
            assert!(
                at(0.4) < contrast(ink, paper) * 0.7,
                "{}: {}",
                theme.name(),
                at(0.4)
            );
            let floor = borrowed::dimmed_floor(&theme, Face::Text, 5.0);
            assert!(at(0.4) >= floor, "{}: {}", theme.name(), at(0.4));
            assert!(at(0.9) >= 3.5, "{}: {}", theme.name(), at(0.9));
        }
    }

    /// Below ADR 0089's floors while unfocused, but a floor still (ADR 0260): every face drawn on its own
    /// background at 3:1 or more focused, labels such as line numbers among them.
    #[test]
    fn every_face_keeps_a_floor_while_dimmed() {
        for theme in themes() {
            for face in FACES {
                let (ink, paper) = (theme.foreground(face), theme.background(face));
                // A card's edge is a line, which no dim mixes, and every edge is the inactive
                // one while unfocused (ADR 0298).
                let edge = matches!(face, Face::PaneEdge | Face::PaneEdgeFocused);
                if contrast(ink, paper) < 3.0 || edge {
                    continue;
                }
                let at = |t| contrast(unfocused_ink(ink, paper, dim_at(t)), paper);
                let name = theme.name();
                let floor = |floor| borrowed::dimmed_floor(&theme, face, floor);
                assert!(
                    at(0.4) >= floor(2.3),
                    "{name} {face:?} at 0.4: {:.2}",
                    at(0.4)
                );
                assert!(
                    at(0.9) >= floor(1.9),
                    "{name} {face:?} at 0.9: {:.2}",
                    at(0.9)
                );
            }
        }
    }

    #[test]
    fn dimming_mixes_in_srgb_and_keeps_the_alpha() {
        let (white, black) = ([1.0, 1.0, 1.0, 0.5], [0.0, 0.0, 0.0, 1.0]);
        let half = unfocused_ink(white, black, 0.5);
        // Halfway in sRGB, 0.5, is about 0.214 in linear light.
        assert!((half[0] - 0.214).abs() < 1e-3, "{half:?}");
        assert_eq!(half[3], 0.5);
        assert_eq!(unfocused_ink(white, black, 0.0), white);
    }
}
