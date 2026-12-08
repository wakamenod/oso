//! An icon's plate: the measure against a background, and the picture baked on a plate.
//!
//! Must not depend on: the app or CEF; pixels made here.

use super::{Measure, baked, plate_colour};

/// The dark theme's float background, and the light one's.
const DARK: [u8; 3] = [0x18, 0x1a, 0x22];
const LIGHT: [u8; 3] = [0xef, 0xf0, 0xf5];

/// A `side` x `side` icon all of `rgba`, premultiplied.
fn filled(side: u32, rgba: [u8; 4]) -> Vec<u8> {
    (0..side * side).flat_map(|_| rgba).collect()
}

/// A `side` x `side` icon whose first `dark` percent of pixels are black and the rest white.
fn mixed(side: u32, dark: u32) -> Vec<u8> {
    let count = side * side;
    (0..count)
        .flat_map(|at| {
            if at * 100 < count * dark {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        })
        .collect()
}

#[test]
fn a_black_icon_needs_a_plate_on_a_dark_theme_and_not_on_a_light_one() {
    let measure = Measure::of(32, 32, &filled(32, [0, 0, 0, 255]));
    assert!(measure.needs_plate(DARK));
    assert!(!measure.needs_plate(LIGHT));
}

#[test]
fn a_white_icon_needs_a_plate_on_a_light_theme_and_not_on_a_dark_one() {
    let measure = Measure::of(32, 32, &filled(32, [255, 255, 255, 255]));
    assert!(measure.needs_plate(LIGHT));
    assert!(!measure.needs_plate(DARK));
}

#[test]
fn a_coloured_icon_reads_on_both() {
    // A mid blue, as many sites' icons are.
    let measure = Measure::of(16, 16, &filled(16, [0x20, 0x70, 0xe0, 0xff]));
    assert!(!measure.needs_plate(DARK));
    assert!(!measure.needs_plate(LIGHT));
}

#[test]
fn only_more_than_sixty_percent_of_the_opaque_pixels_put_an_icon_on_a_plate() {
    assert!(!Measure::of(10, 10, &mixed(10, 60)).needs_plate(DARK));
    assert!(Measure::of(10, 10, &mixed(10, 61)).needs_plate(DARK));
    assert!(!Measure::of(10, 10, &mixed(10, 61)).needs_plate(LIGHT));
}

#[test]
fn pixels_less_than_half_opaque_are_not_counted() {
    // Faint black, premultiplied: it would not stand out, but it is not counted.
    let mut pixels = filled(8, [0, 0, 0, 100]);
    // One opaque white pixel, which reads on dark.
    pixels[..4].copy_from_slice(&[255, 255, 255, 255]);
    assert!(!Measure::of(8, 8, &pixels).needs_plate(DARK));
    assert!(!Measure::of(8, 8, &filled(8, [0, 0, 0, 0])).needs_plate(DARK));
}

#[test]
fn a_half_opaque_pixel_is_measured_by_its_own_colour() {
    // White at alpha 128, premultiplied: its colour is white, not grey.
    let measure = Measure::of(4, 4, &filled(4, [128, 128, 128, 128]));
    assert!(measure.needs_plate(LIGHT));
    assert!(!measure.needs_plate(DARK));
}

#[test]
fn the_steps_decide_as_the_ratio_does_away_from_the_line() {
    // Greys against the dark background, decided from the steps, as the ratio decides them.
    let linear = |c: u8| {
        let v = f32::from(c) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = |[r, g, b]: [u8; 3]| 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    let back = lum(DARK);
    for grey in (0..=255u8).step_by(5) {
        let ratio = {
            let (a, b) = (lum([grey; 3]) + 0.05, back + 0.05);
            a.max(b) / a.min(b)
        };
        if (ratio - 1.5).abs() < 0.05 {
            continue;
        }
        let measure = Measure::of(2, 2, &filled(2, [grey, grey, grey, 255]));
        assert_eq!(
            measure.needs_plate(DARK),
            ratio < 1.5,
            "grey {grey}, ratio {ratio}"
        );
    }
}

#[test]
fn the_plate_is_an_eighth_wider_on_each_side_with_the_icon_in_its_middle() {
    let icon = filled(32, [0, 0, 0, 255]);
    let colour = plate_colour(true);
    let (side, pixels) = baked(32, 32, &icon, colour);
    assert_eq!(side, 40);
    assert_eq!(pixels.len(), 40 * 40 * 4);
    let at = |x: usize, y: usize| &pixels[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4];
    // The icon, from 4 to 36 on both axes.
    assert_eq!(at(4, 4), [0, 0, 0, 255]);
    assert_eq!(at(35, 35), [0, 0, 0, 255]);
    // The plate around it, whole along its edges' middles.
    assert_eq!(at(2, 20), [colour[0], colour[1], colour[2], 255]);
    assert_eq!(at(20, 0), [colour[0], colour[1], colour[2], 255]);
    // Rounded: the very corner is clear.
    assert_eq!(at(0, 0), [0, 0, 0, 0]);
    assert_eq!(at(39, 39), [0, 0, 0, 0]);
}

#[test]
fn a_clear_pixel_of_the_icon_shows_the_plate_and_a_narrow_icon_is_centred() {
    let mut icon = filled(8, [0, 0, 0, 255]);
    icon[..4].copy_from_slice(&[0, 0, 0, 0]);
    let colour = plate_colour(false);
    let (side, pixels) = baked(8, 8, &icon, colour);
    assert_eq!(side, 10);
    // The icon's first pixel, clear, at (1, 1): the plate's colour.
    let at = (10 + 1) * 4;
    assert_eq!(pixels[at..at + 4], [colour[0], colour[1], colour[2], 255]);
    // A 4 x 8 icon sits in the middle of an 8 wide room.
    let (side, pixels) = baked(4, 8, &filled(4, [255, 0, 0, 255])[..64].repeat(2), colour);
    assert_eq!(side, 10);
    let red = |x: usize| pixels[(5 * 10 + x) * 4..(5 * 10 + x) * 4 + 4] == [255, 0, 0, 255];
    assert!(!red(2) && red(3) && red(6) && !red(7));
}

#[test]
fn the_plates_are_light_on_dark_and_dark_on_light() {
    let lum = |c: [u8; 3]| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
    assert!(lum(plate_colour(true)) > 3 * 160);
    assert!(lum(plate_colour(false)) < 3 * 120);
}
