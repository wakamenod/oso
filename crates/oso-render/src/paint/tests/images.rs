//! Pictures in panes (ADR 0206, B3c), in real pixels: under a float, and dimmed.
//!
//! Must not depend on: a font backend; no glyph is drawn.

use std::sync::Arc;

use super::*;
use crate::pane::{ImageView, PaneImage};

/// Two pixels side by side: red, then blue.
fn red_then_blue() -> PaneImage {
    PaneImage {
        id: 7,
        version: 1,
        width: 2,
        height: 1,
        pixels: Arc::from(vec![255, 0, 0, 255, 0, 0, 255, 255]),
    }
}

#[test]
#[ignore = "needs a GPU"]
fn a_picture_fills_its_panes_width_to_scale_under_what_is_in_front() {
    let image = red_then_blue();
    // Rows 0 to 3 and columns 0 to 9 are x 8..108 and y 8..88: the picture, 2 x 1, is drawn
    // 100 x 50 from the top left, and the pane's background shows below it. Its pixels are
    // filtered, so each is looked at away from where they meet.
    let picture = Pane {
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: false,
        }),
        ..pane(0, (0, 0, 4, 10), 0, Some(Face::Text), &[])
    };
    let panes = [pane(1, (0, 0, 1, 2), 1, Some(Face::Text), &[]), picture];
    let pixels = draw(&panes);
    assert_is(
        &pixels,
        (20, 40),
        [1.0, 0.0, 0.0, 1.0],
        "the picture's left half",
    );
    assert_is(&pixels, (100, 40), [0.0, 0.0, 1.0, 1.0], "its right half");
    assert_is(
        &pixels,
        (40, 70),
        PAPER(),
        "below it, the pane's background",
    );
    assert_is(&pixels, (12, 12), PAPER(), "the pane in front");
}

#[test]
#[ignore = "needs a GPU"]
fn a_dimmed_picture_goes_half_way_to_the_background() {
    let image = red_then_blue();
    let picture = Pane {
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: true,
        }),
        ..pane(0, (0, 0, 4, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[picture]);
    let paper = PAPER();
    let half = [0.5 + 0.5 * paper[0], 0.0, 0.0, 1.0];
    assert_is(&pixels, (20, 40), half, "the picture's red, dimmed");
}
