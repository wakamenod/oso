//! A picture's colour profile (ADR 0231): its colours turned into sRGB, which oso shows. The
//! profile is a stranger's bytes, read in the sandbox as the picture's are. One that is too long,
//! cannot be read, or is not for red, green and blue leaves the colours as they are.
//!
//! Must not depend on: `serve`, `decode`, `raster`, `vector` or `system`.

use std::sync::Arc;

use moxcms::{
    ColorProfile, DataColorSpace, Layout, ParsingOptions, Transform8BitExecutor, TransformOptions,
};

/// The longest profile read. A display's takes a few kilobytes and a printer's up to a few megabytes.
const MAX_PROFILE: usize = 4 * 1024 * 1024;

/// The bytes turned at once, of 1024 pixels.
const RUN: usize = 4096;

/// The levels of red, green and blue whose colours are tried, to know a profile that is sRGB.
const LEVELS: [u8; 6] = [0, 32, 96, 160, 224, 255];

/// Turns `pixels`, straight RGBA with the colours that the ICC `profile` gives them, into sRGB.
pub(crate) fn to_srgb(profile: &[u8], pixels: &mut [u8]) {
    let Some(transform) = transform(profile) else {
        return;
    };
    let mut before = [0; RUN];
    for run in pixels.chunks_mut(RUN) {
        let before = &mut before[..run.len()];
        before.copy_from_slice(run);
        if transform.transform(before, run).is_err() {
            run.copy_from_slice(before);
            return;
        }
    }
}

/// How `profile`'s colours turn into sRGB. Nothing if they need not, or if it cannot be told.
fn transform(profile: &[u8]) -> Option<Arc<Transform8BitExecutor>> {
    if profile.len() >= MAX_PROFILE {
        return None;
    }
    let options = ParsingOptions {
        max_profile_size: MAX_PROFILE,
        ..ParsingOptions::default()
    };
    let profile = ColorProfile::new_from_slice_with_options(profile, options).ok()?;
    if profile.color_space != DataColorSpace::Rgb {
        return None;
    }
    let transform = profile
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            TransformOptions::default(),
        )
        .ok()?;
    let tried: Vec<u8> = (LEVELS.iter())
        .flat_map(|&r| LEVELS.iter().map(move |&g| (r, g)))
        .flat_map(|(r, g)| LEVELS.iter().flat_map(move |&b| [r, g, b, 255]))
        .collect();
    let mut turned = vec![0; tried.len()];
    transform.transform(&tried, &mut turned).ok()?;
    // Many files carry sRGB's own profile, and rounding must not touch their pixels.
    let same = (tried.iter().zip(&turned)).all(|(before, after)| before.abs_diff(*after) <= 1);
    (!same).then_some(transform)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pink, blue, orange, green and grey, as sRGB and as Display P3 write the same colours.
    const SRGB: [[u8; 4]; 5] = [
        [217, 25, 140, 255],
        [0, 90, 220, 255],
        [230, 120, 30, 255],
        [40, 170, 80, 128],
        [128, 128, 128, 0],
    ];
    const P3: [[u8; 4]; 5] = [
        [199, 50, 137, 255],
        [37, 89, 212, 255],
        [216, 126, 56, 255],
        [84, 168, 90, 128],
        [128, 128, 128, 0],
    ];

    fn turned(profile: &[u8], pixels: &[[u8; 4]]) -> Vec<u8> {
        let mut out = pixels.concat();
        to_srgb(profile, &mut out);
        out
    }

    #[test]
    fn display_p3_becomes_srgb_and_keeps_its_transparency() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        // More than one run, the last of them short.
        let out = turned(&p3, &P3.repeat(500));
        for (got, want) in out.chunks(4).zip(SRGB.iter().cycle()) {
            assert_eq!(got[3], want[3], "transparency");
            let near = got.iter().zip(want).all(|(a, b)| a.abs_diff(*b) <= 2);
            assert!(near, "{got:?}, not {want:?}");
        }
    }

    #[test]
    fn srgbs_own_profile_touches_no_pixel() {
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        assert!(transform(&srgb).is_none());
    }

    #[test]
    fn a_profile_that_cannot_be_used_leaves_the_colours() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let mut long = p3.clone();
        long.resize(MAX_PROFILE, 0);
        let mut grey = p3.clone();
        grey[16..20].copy_from_slice(b"GRAY");
        for profile in [&b""[..], b"not a profile", &p3[..200], &long, &grey] {
            assert_eq!(turned(profile, &P3), P3.concat(), "{}", profile.len());
        }
        for cut in 0..p3.len() {
            turned(&p3[..cut], &P3);
        }
        for at in 0..p3.len() {
            let mut crafted = p3.clone();
            crafted[at] = 0xff;
            turned(&crafted, &P3);
        }
    }
}
