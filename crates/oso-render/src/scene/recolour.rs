//! The colours a PDF's page is coloured again in (ADR 0231, step 5e-2), as `image.wgsl` takes
//! them, and the shader's two mappings on the CPU, which the tests hold to pdf-tools' results.
//!
//! Must not depend on: `capture`, `paint` or the GPU; this gives an instance its colours.
//!
//! - Midnight mode takes pdf-tools' default colours, `#839496` on `#002b36`, and keeps each
//!   colour's hue, turning its OKLab lightness round between theirs: white is the background
//!   and black the foreground.
//! - Themed mode takes the theme's text colours each frame, so it follows a change of theme at
//!   once, and puts each colour on the line from the foreground to the background in sRGB by
//!   its lightness, `0.30 R + 0.59 G + 0.11 B`, as pdf-tools does; its hue is lost.

use oso_core::editor::Recolour;

use crate::pane::Face;
use crate::theme::{Theme, decode};

/// pdf-tools' `pdf-view-midnight-colors`, foreground and background, in sRGB.
const MIDNIGHT: (u32, u32) = (0x0083_9496, 0x0000_2b36);

/// The mode the shader reads from the foreground's alpha.
const THEMED: f32 = 1.0;
const MIDNIGHT_MODE: f32 = 2.0;

/// The foreground and background, linear, `recolour` colours a page in under `theme`, the
/// mode in the foreground's alpha and none in the background's; nothing for none.
pub(super) fn colours(recolour: Option<Recolour>, theme: &Theme) -> ([f32; 4], [f32; 4]) {
    match recolour {
        None => ([0.0; 4], [0.0; 4]),
        Some(Recolour::Midnight) => {
            let [r, g, b] = linear(MIDNIGHT.0);
            let [br, bg, bb] = linear(MIDNIGHT.1);
            ([r, g, b, MIDNIGHT_MODE], [br, bg, bb, 0.0])
        }
        Some(Recolour::Themed) => {
            let [r, g, b, _] = theme.foreground(Face::Text);
            let [br, bg, bb, _] = theme.background(Face::Text);
            ([r, g, b, THEMED], [br, bg, bb, 0.0])
        }
    }
}

/// `0xRRGGBB`, in sRGB, as linear light.
fn linear(rgb: u32) -> [f32; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b].map(|byte| decode(f32::from(byte) / 255.0))
}

#[cfg(test)]
mod tests {
    use super::{MIDNIGHT, linear};
    use crate::theme::decode;

    /// Linear sRGB to OKLab's LMS, then OKLab, and back, as `image.wgsl` has them.
    const TO_LMS: [[f32; 3]; 3] = [
        [0.412_221_47, 0.536_332_55, 0.051_445_995],
        [0.211_903_5, 0.680_699_5, 0.107_396_96],
        [0.088_302_46, 0.281_718_85, 0.629_978_7],
    ];
    const TO_LAB: [[f32; 3]; 3] = [
        [0.210_454_26, 0.793_617_8, -0.004_072_047],
        [1.977_998_5, -2.428_592_2, 0.450_593_7],
        [0.025_904_037, 0.782_771_77, -0.808_675_77],
    ];
    const FROM_LAB: [[f32; 3]; 3] = [
        [1.0, 0.396_337_78, 0.215_803_76],
        [1.0, -0.105_561_346, -0.063_854_17],
        [1.0, -0.089_484_18, -1.291_485_5],
    ];
    const FROM_LMS: [[f32; 3]; 3] = [
        [4.076_741_7, -3.307_711_6, 0.230_969_94],
        [-1.268_438, 2.609_757_4, -0.341_319_38],
        [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
    ];

    fn times(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
        m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
    }

    fn to_oklab(rgb: [f32; 3]) -> [f32; 3] {
        times(TO_LAB, times(TO_LMS, rgb).map(f32::cbrt))
    }

    fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
        times(FROM_LMS, times(FROM_LAB, lab).map(|c| c * c * c))
    }

    fn encode(value: f32) -> f32 {
        if value <= 0.003_130_8 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        }
    }

    /// Midnight mode's mapping of `straight`, linear, as the shader makes it.
    fn midnight(straight: [f32; 3]) -> [f32; 3] {
        let (lab, ink, paper) = (
            to_oklab(straight),
            to_oklab(linear(MIDNIGHT.0)),
            to_oklab(linear(MIDNIGHT.1)),
        );
        let light = lab[0];
        let turned = [
            paper[0] * light + ink[0] * (1.0 - light),
            lab[1] + paper[1] * light + ink[1] * (1.0 - light),
            lab[2] + paper[2] * light + ink[2] * (1.0 - light),
        ];
        from_oklab(turned).map(|c| c.clamp(0.0, 1.0))
    }

    /// Themed mode's mapping of `straight` onto `fore` to `back`, all linear.
    fn themed(straight: [f32; 3], fore: [f32; 3], back: [f32; 3]) -> [f32; 3] {
        let shown = straight.map(encode);
        let light = 0.30 * shown[0] + 0.59 * shown[1] + 0.11 * shown[2];
        let (fore, back) = (fore.map(encode), back.map(encode));
        [0, 1, 2].map(|i| decode(fore[i] + (back[i] - fore[i]) * light))
    }

    fn close(got: [f32; 3], want: [f32; 3], within: f32) -> bool {
        got.iter().zip(want).all(|(a, b)| (a - b).abs() <= within)
    }

    /// The hue of an OKLab colour, in radians.
    fn hue(lab: [f32; 3]) -> f32 {
        lab[2].atan2(lab[1])
    }

    #[test]
    fn midnight_takes_white_to_its_background_black_to_its_foreground_and_keeps_hues() {
        let (fore, back) = (linear(MIDNIGHT.0), linear(MIDNIGHT.1));
        assert!(
            close(midnight([1.0; 3]), back, 0.002),
            "{:?}",
            midnight([1.0; 3])
        );
        assert!(
            close(midnight([0.0; 3]), fore, 0.002),
            "{:?}",
            midnight([0.0; 3])
        );
        // A mid grey stays between the two, its lightness turned round.
        let grey = to_oklab(midnight([decode(0.5); 3]));
        let (dark, light) = (to_oklab(back)[0], to_oklab(fore)[0]);
        assert!(grey[0] > dark && grey[0] < light, "{grey:?}");
        // Red stays reddish and blue bluish: their hue moves less than a sixth of a turn.
        for colour in [[0.8, 0.05, 0.05], [0.05, 0.1, 0.8]] {
            let (before, after) = (hue(to_oklab(colour)), hue(to_oklab(midnight(colour))));
            let turned = (after - before + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            assert!(
                turned.abs() < std::f32::consts::FRAC_PI_3,
                "{colour:?}: {turned}"
            );
        }
        // Dark ink on white paper ends light on dark: the page is dark.
        let paper = to_oklab(midnight([1.0; 3]))[0];
        let ink = to_oklab(midnight([0.02; 3]))[0];
        assert!(paper < ink, "{paper} {ink}");
    }

    #[test]
    fn themed_puts_each_colour_on_the_line_from_the_foreground_to_the_background() {
        let (fore, back) = (linear(0x00ab_b2bf), linear(0x0028_2c34));
        assert!(close(themed([1.0; 3], fore, back), back, 1e-5));
        assert!(close(themed([0.0; 3], fore, back), fore, 1e-5));
        // Half way in sRGB by its lightness: pure red's is 0.30.
        let red = themed([1.0, 0.0, 0.0], fore, back);
        let want = [0, 1, 2].map(|i| {
            let (f, b) = (encode(fore[i]), encode(back[i]));
            decode(f + (b - f) * 0.30)
        });
        assert!(close(red, want, 1e-5), "{red:?}");
        // Its hue is lost: pure red and a grey as light map to the same colour.
        let grey = decode(0.30);
        assert!(close(themed([grey; 3], fore, back), red, 1e-4));
    }

    /// The numbers between `// OKLAB BEGIN` and `// OKLAB END` in `image.wgsl`, in order.
    fn shader_numbers() -> Vec<f32> {
        let shader = include_str!("../image.wgsl");
        let start = shader.find("// OKLAB BEGIN").unwrap();
        let end = shader.find("// OKLAB END").unwrap();
        let body = &shader[start..end];
        let body = &body[body.find('\n').unwrap()..];
        body.split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|word| word.contains('.') && word.len() > 4)
            .map(|word| word.parse().unwrap())
            .collect()
    }

    #[test]
    fn the_shader_s_matrices_are_these() {
        let ours: Vec<f32> = [TO_LMS, TO_LAB, FROM_LAB, FROM_LMS]
            .iter()
            .flat_map(|m| m.iter().flatten().copied())
            .filter(|&c| c != 1.0)
            .map(f32::abs)
            .collect();
        let shader = shader_numbers();
        assert_eq!(shader.len(), ours.len(), "{shader:?}");
        for (a, b) in shader.iter().zip(&ours) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
    }
}
