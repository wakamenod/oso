//! The edges' colours that are derived from each theme's own: a card's edge (ADR 0298) is the
//! text's background mixed toward the text's colour, and a float's (ADR 0299) a prompt's fill
//! moved in lightness until it stands apart from every fill and the text. The edge of the card in
//! use is the theme's accent (ADR 0326), checked here beside them.
//!
//! Must not depend on: the GPU or a font backend; colours alone.

use super::palettes::Name;
use super::{Source, contrast, decode, encode};
use crate::pane::Face;

/// How far another card's edge is from the text's background toward its colour, in sRGB.
const EDGE: f32 = 0.15;

/// How far one step moves a float's edge's lightness, in OKLab.
const STEP: f32 = 0.005;

/// The contrast a float's edge keeps on each fill a float has (ADR 0299).
pub(crate) const FLOAT_EDGE_ON_FILL: f32 = 1.6;

/// The contrast a float's edge keeps on the text's background, beside the float (ADR 0299).
pub(crate) const FLOAT_EDGE_ON_TEXT: f32 = 3.0;

/// Another card's edge: the text's background [`EDGE`] of the way toward its colour, in sRGB.
pub(super) fn edge(source: &Source) -> [f32; 4] {
    let (ink, paper) = (source.faces)(Face::Text);
    let (ink, paper) = (
        (source.palette)(ink).linear(),
        (source.palette)(paper).linear(),
    );
    let mix = |i: usize| decode(encode(paper[i]) + (encode(ink[i]) - encode(paper[i])) * EDGE);
    [mix(0), mix(1), mix(2), 1.0]
}

/// A float's edge (ADR 0299): a prompt's fill, its hue and chroma kept, made lighter on a
/// dark text background or darker on a light one until it keeps [`FLOAT_EDGE_ON_FILL`] on
/// every fill, a prompt's, a surface's and the text's, and [`FLOAT_EDGE_ON_TEXT`] on the text's.
pub(super) fn float(source: &Source) -> [f32; 4] {
    let colour = |name| (source.palette)(name).linear();
    let paper = colour((source.faces)(Face::Text).1);
    let fills = [colour(Name::BgPrompt), colour(Name::BgFloat), paper];
    // The prompt's hue, bluer than the surface's (the author, 2026-12-14).
    let prompt = fills[0];
    let [mut lightness, a, b] = oklab(prompt);
    let away = if oklab(paper)[0] < 0.5 { STEP } else { -STEP };
    let mut edge = prompt;
    let short = |edge: [f32; 4]| {
        contrast(edge, paper) < FLOAT_EDGE_ON_TEXT
            || fills
                .iter()
                .any(|&fill| contrast(edge, fill) < FLOAT_EDGE_ON_FILL)
    };
    while short(edge) && (0.0..=1.0).contains(&(lightness + away)) {
        lightness += away;
        edge = linear([lightness, a, b]);
    }
    edge
}

/// OKLab's lightness, a and b of a linear sRGB colour (Björn Ottosson's matrices).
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

/// An OKLab colour in linear sRGB, each channel clamped to what a display shows.
fn linear([lightness, a, b]: [f32; 3]) -> [f32; 4] {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let channel = |v: f32| v.clamp(0.0, 1.0);
    [
        channel(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s),
        channel(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s),
        channel(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::{FLOAT_EDGE_ON_FILL, FLOAT_EDGE_ON_TEXT, linear, oklab};
    use crate::pane::{Face, FloatFill};
    use crate::theme::{contrast, themes};

    /// The hue of a linear colour, in OKLab's a-b plane, in radians.
    fn hue(colour: [f32; 4]) -> f32 {
        let [_, a, b] = oklab(colour);
        b.atan2(a)
    }

    #[test]
    fn an_edge_is_near_the_background_and_the_focused_one_far_from_it() {
        for theme in themes() {
            let name = theme.name();
            let (text, paper) = (theme.foreground(Face::Text), theme.background(Face::Text));
            let edge = theme.foreground(Face::PaneEdge);
            let ratio = contrast(edge, paper);
            assert!(
                ratio > 1.05 && ratio < contrast(text, paper) / 2.0,
                "{name}: {ratio}"
            );
            let apart = contrast(theme.foreground(Face::PaneEdgeFocused), edge);
            assert!(apart >= 4.0, "{name}: the two edges {apart}");
        }
    }

    /// The accent (ADR 0326) is read on every float's fill, as a key is, and is taken for no
    /// error, nothing that waits and nothing that runs.
    #[test]
    fn the_accent_reads_on_every_float_and_is_told_from_the_states() {
        for theme in themes() {
            let name = theme.name();
            let accent = theme.foreground(Face::PaneEdgeFocused);
            let fills = [FloatFill::Prompt, FloatFill::Surface, FloatFill::Content];
            for fill in fills.map(|fill| theme.float_fill(fill)) {
                let ratio = contrast(accent, fill);
                assert!(ratio >= 4.5, "{name}: {ratio} on {fill:?}");
            }
            for state in [Face::EchoError, Face::SessionAlert, Face::SessionWorking] {
                let (a, b) = (oklab(accent), oklab(theme.foreground(state)));
                let square = |i: usize| (a[i] - b[i]).powi(2);
                let apart = (square(0) + square(1) + square(2)).sqrt();
                assert!(apart >= 0.05, "{name}: {state:?} {apart}");
            }
        }
    }

    /// A shell command's pink (ADR 0374) is read as text is, and is taken for neither the edge it
    /// stands in for nor an error.
    #[test]
    fn a_shell_command_s_pink_reads_and_is_told_from_the_accent_and_an_error() {
        for theme in themes() {
            let name = theme.name();
            let pink = theme.foreground(Face::ComposerShell);
            let ratio = contrast(pink, theme.float_fill(FloatFill::Composer));
            assert!(ratio >= 4.5, "{name}: {ratio}");
            for other in [Face::PaneEdgeFocused, Face::EchoError] {
                let (a, b) = (oklab(pink), oklab(theme.foreground(other)));
                let square = |i: usize| (a[i] - b[i]).powi(2);
                let apart = (square(0) + square(1) + square(2)).sqrt();
                assert!(apart >= 0.1, "{name}: {other:?} {apart}");
            }
        }
    }

    #[test]
    fn a_float_s_edge_stands_apart_from_every_fill_and_the_text() {
        for theme in themes() {
            let name = theme.name();
            let edge = theme.foreground(Face::FloatEdge);
            let paper = theme.background(Face::Text);
            let fills = [FloatFill::Prompt, FloatFill::Surface, FloatFill::Content];
            for fill in fills.map(|fill| theme.float_fill(fill)) {
                let ratio = contrast(edge, fill);
                assert!(ratio >= FLOAT_EDGE_ON_FILL, "{name}: {ratio} on {fill:?}");
            }
            let ratio = contrast(edge, paper);
            assert!(ratio >= FLOAT_EDGE_ON_TEXT, "{name}: {ratio} on the text's");
            // A prompt's hue, not grey.
            let prompt = theme.float_fill(FloatFill::Prompt);
            let turn = (hue(edge) - hue(prompt)).abs();
            assert!(turn < 0.2, "{name}: hue moved {turn} rad");
        }
    }

    #[test]
    fn oklab_goes_there_and_back() {
        for colour in [
            [0.2, 0.4, 0.8, 1.0],
            [1.0, 1.0, 1.0, 1.0],
            [0.05, 0.02, 0.01, 1.0],
        ] {
            let back = linear(oklab(colour));
            for i in 0..3 {
                assert!(
                    (back[i] - colour[i]).abs() < 1e-3,
                    "{colour:?} came back {back:?}"
                );
            }
        }
    }
}
