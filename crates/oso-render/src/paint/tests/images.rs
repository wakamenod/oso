//! Pictures in panes (ADR 0206, B3c), in real pixels: under a float, and dimmed.
//!
//! Must not depend on: a font backend; no glyph is drawn.

use std::sync::Arc;

use super::*;
use crate::pane::{ImageView, PaneImage, Placement, Shown};

/// Two pixels side by side: red, then blue.
fn red_then_blue() -> PaneImage {
    PaneImage {
        id: 7,
        version: 1,
        keep: false,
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
            placement: Placement::Width,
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
            placement: Placement::Width,
        }),
        ..pane(0, (0, 0, 4, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[picture]);
    let paper = PAPER();
    let half = [0.5 + 0.5 * paper[0], 0.0, 0.0, 1.0];
    assert_is(&pixels, (20, 40), half, "the picture's red, dimmed");
}

#[test]
#[ignore = "needs a GPU"]
fn icons_are_drawn_a_row_each_to_scale_and_rows_without_one_show_the_background() {
    let image = red_then_blue();
    let icons = [Some(image), None];
    // Rows 0 and 1, columns 0 to 3: x 8..48, y 8..48. The picture, 2 x 1, fits the first row's
    // 40 x 20 pixels as 40 x 20.
    let column = Pane {
        content: PaneContent::Icons(&icons),
        ..pane(0, (0, 0, 2, 4), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[column]);
    assert_is(
        &pixels,
        (14, 18),
        [1.0, 0.0, 0.0, 1.0],
        "the icon's left half",
    );
    assert_is(&pixels, (42, 18), [0.0, 0.0, 1.0, 1.0], "its right half");
    assert_is(&pixels, (20, 38), PAPER(), "the row with none");
}

#[test]
#[ignore = "needs a GPU"]
fn a_shown_picture_is_turned_then_flipped_and_cut_at_the_pane() {
    let image = red_then_blue();
    // A quarter turn clockwise puts red above blue; the flip then changes nothing across. Shown
    // 40 x 80 from x 8, y 8: red over y 8..48, blue over y 48..88, in a pane 30 pixels tall
    // past the picture's bottom (rows 0 to 4 are y 8..108).
    let turned = |flipped| Pane {
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: false,
            placement: Placement::Shown(Shown {
                width: 40,
                height: 80,
                scroll: (0, 0),
                turns: 1,
                flipped,
                inset: (0, 0),
            }),
        }),
        ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
    };
    for flipped in [false, true] {
        let pixels = draw(&[turned(flipped)]);
        assert_is(&pixels, (28, 20), [1.0, 0.0, 0.0, 1.0], "red on top");
        assert_is(&pixels, (28, 76), [0.0, 0.0, 1.0, 1.0], "blue below");
        assert_is(&pixels, (28, 100), PAPER(), "the pane below the picture");
        assert_is(&pixels, (70, 20), PAPER(), "the pane right of the picture");
    }
    // Upright and flipped, blue is on the left.
    let flipped = Pane {
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: false,
            placement: Placement::Shown(Shown {
                width: 80,
                height: 40,
                scroll: (0, 0),
                turns: 0,
                flipped: true,
                inset: (0, 0),
            }),
        }),
        ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[flipped]);
    assert_is(&pixels, (20, 28), [0.0, 0.0, 1.0, 1.0], "blue on the left");
    assert_is(&pixels, (76, 28), [1.0, 0.0, 0.0, 1.0], "red on the right");
}
