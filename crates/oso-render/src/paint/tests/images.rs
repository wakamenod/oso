//! Pictures in panes (ADR 0206, B3c), in real pixels: under a float, and dimmed; and a PDF
//! search's marks on a page, its paper in a face's background and its ink in its foreground
//! (ADR 0231, step 6b).
//!
//! Must not depend on: a font backend; no glyph is drawn.

use std::sync::Arc;

use super::*;
use crate::live::LiveFrames;
use crate::pane::{
    DeviceFrame, DeviceView, ImageMark, ImageView, PaneImage, PaneRows, Picture, Placement, Shown,
};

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
        rows: PaneRows::Grid,
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: false,
            placement: Placement::Width,
            marks: &[],
            recolour: None,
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
fn a_devices_picture_has_the_round_corners_of_its_screen() {
    let image = PaneImage {
        pixels: Arc::from(vec![255, 0, 0, 255, 255, 0, 0, 255]),
        ..red_then_blue()
    };
    // Its lower half is past the pane, which is 100 x 100.
    let frame = DeviceFrame {
        screen: [6, 6, 88, 180],
    };
    let device = Pane {
        rows: PaneRows::Grid,
        content: PaneContent::Device(DeviceView {
            frame,
            near_square: false,
            image: Some(&Picture::Still(image)),
            finger: None,
            ring: false,
            words: &[],
            letters: &[],
            agent: None,
        }),
        ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[device]);
    // The pane begins at (8, 8), so the screen at (14, 14).
    let red = [1.0, 0.0, 0.0, 1.0];
    assert_is(&pixels, (58, 60), red, "its middle");
    assert_is(&pixels, (58, 16), red, "its top edge");
    for corner in [(14, 14), (101, 14)] {
        assert_is(&pixels, corner, PAPER(), "outside the frame's corner");
    }
}

/// The next frame of a live picture, 2 x 2 pixels, all `bgra`, its rows padded with white.
fn live(frames: &mut LiveFrames, bgra: [u8; 4]) -> Picture {
    let row = [bgra, bgra, [255; 4], [255; 4]].concat();
    let rows = row.repeat(2);
    // Another test's poll may be about to give the buffer back.
    let written = std::iter::repeat_with(|| frames.write((2, 2), 16, &rows))
        .inspect(|written| {
            if written.is_err() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
        .take(10_000)
        .find_map(Result::ok);
    Picture::Live(written.expect("a buffer"))
}

#[test]
#[ignore = "needs a GPU"]
fn a_live_pictures_next_frame_is_written_over_the_last_in_one_texture() {
    let (device, _) = gpu();
    let mut frames = LiveFrames::new(device, 9, || {});
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (width, height) = (WIDTH as f32, HEIGHT as f32);
    let mut painter = Painter::new(device, format, width, height, theme());
    let mut drawn = |image: Option<&Picture>| {
        let frame = DeviceFrame {
            screen: [6, 6, 88, 88],
        };
        let view = DeviceView {
            frame,
            near_square: false,
            image,
            finger: None,
            ring: false,
            words: &[],
            letters: &[],
            agent: None,
        };
        let pane = Pane {
            rows: PaneRows::Grid,
            content: PaneContent::Device(view),
            ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
        };
        let target = (WIDTH, HEIGHT, format);
        let pixels = render_with(&mut painter, &[pane], &mut Blocks(255), target, 1.0);
        (pixels, painter.image.textures())
    };
    let (red, blue) = ([0, 0, 255, 255], [255, 0, 0, 255]);
    let (pixels, first) = drawn(Some(&live(&mut frames, red)));
    for x in [24, 58, 90] {
        assert_is(
            &pixels,
            (x, 60),
            [1.0, 0.0, 0.0, 1.0],
            "red, and no padding",
        );
    }
    assert_eq!(first.len(), 1);
    let next = live(&mut frames, blue);
    let (pixels, second) = drawn(Some(&next));
    assert_is(&pixels, (58, 60), [0.0, 0.0, 1.0, 1.0], "the next frame");
    assert!(first == second, "the same texture");
    assert!(drawn(None).1.is_empty(), "it goes with its window");
    let (pixels, _) = drawn(Some(&next));
    let blue = [0.0, 0.0, 1.0, 1.0];
    assert_is(&pixels, (58, 60), blue, "again, from the same buffer");
    assert!(drawn(None).1.is_empty(), "it goes with its window");
}

#[test]
#[ignore = "needs a GPU"]
fn a_dimmed_picture_goes_half_way_to_the_background() {
    let image = red_then_blue();
    let picture = Pane {
        rows: PaneRows::Grid,
        content: PaneContent::Image(ImageView {
            image: &image,
            dim: true,
            placement: Placement::Width,
            marks: &[],
            recolour: None,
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
        rows: PaneRows::Grid,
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
        rows: PaneRows::Grid,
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
            marks: &[],
            recolour: None,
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
        rows: PaneRows::Grid,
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
            marks: &[],
            recolour: None,
        }),
        ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[flipped]);
    assert_is(&pixels, (20, 28), [0.0, 0.0, 1.0, 1.0], "blue on the left");
    assert_is(&pixels, (76, 28), [1.0, 0.0, 0.0, 1.0], "red on the right");
}

#[test]
#[ignore = "needs a GPU"]
fn a_mark_shows_its_part_of_the_page_in_its_face_s_colours() {
    // White paper on the left, black ink on the right, shown 80 x 40 from x 8, y 8.
    let page = PaneImage {
        id: 9,
        version: 1,
        keep: false,
        width: 2,
        height: 1,
        pixels: Arc::from(vec![255, 255, 255, 255, 0, 0, 0, 255]),
    };
    let marks = |marks| Pane {
        rows: PaneRows::Grid,
        content: PaneContent::Image(ImageView {
            image: &page,
            dim: false,
            placement: Placement::Shown(Shown {
                width: 80,
                height: 40,
                scroll: (0, 0),
                turns: 0,
                flipped: false,
                inset: (0, 0),
            }),
            marks,
            recolour: None,
        }),
        ..pane(0, (0, 0, 5, 10), 0, Some(Face::Text), &[])
    };
    let white = [1.0, 1.0, 1.0, 1.0];
    let black = [0.0, 0.0, 0.0, 1.0];
    let pixels = draw(&[marks(&[])]);
    assert_is(&pixels, (20, 28), white, "the paper, unmarked");
    assert_is(&pixels, (76, 28), black, "the ink, unmarked");
    // The current match over the paper, another over the ink.
    let both = [
        ImageMark {
            area: [0.0, 0.0, 0.5, 1.0],
            face: Face::SearchCurrent,
        },
        ImageMark {
            area: [0.5, 0.0, 1.0, 1.0],
            face: Face::SearchMatch,
        },
    ];
    let pixels = draw(&[marks(&both)]);
    let theme = theme();
    assert_is(
        &pixels,
        (20, 28),
        theme.background(Face::SearchCurrent),
        "the paper in the current match's background",
    );
    assert_is(
        &pixels,
        (76, 28),
        theme.foreground(Face::SearchMatch),
        "the ink in another match's foreground",
    );
    // Only its part: a mark over x 8..18, the paper's pixel drawn unfiltered to x 28.
    let part = [ImageMark {
        area: [0.0, 0.0, 0.125, 1.0],
        face: Face::SearchCurrent,
    }];
    let pixels = draw(&[marks(&part)]);
    assert_is(
        &pixels,
        (12, 28),
        theme.background(Face::SearchCurrent),
        "within the mark",
    );
    assert_is(&pixels, (24, 28), white, "past it, the paper as it is");
}

#[test]
#[ignore = "needs a GPU"]
fn a_tiles_picture_is_over_its_box_and_the_line_around_the_one_at_point_past_its_edge() {
    use oso_core::buffer::Buffer;
    use oso_core::display_map::{Block, DisplayPoint};
    use oso_core::editor::Editor;
    use oso_core::frame::PixelGrid;
    use oso_core::window::{Screen, ViewSize};

    use crate::pane::{CursorStyle, RowPicture, RowTile, TextMarks, TextView};

    let image = red_then_blue();
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "\n\n"));
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_view_size(ViewSize::new(4, 10));
    let buffer = editor.window().buffer();
    let block = Block {
        line: 0,
        height: 60,
        key: 0,
    };
    editor.set_blocks(buffer, 0..usize::MAX, &[block]);
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    // Row 1 is y 28..88. The tile is x 18..78 and y 38..78, its picture, 40 x 20, centred in it:
    // x 28..68 and y 48..68.
    let pictures = [RowPicture {
        row: 1,
        column: 0,
        image: &image,
        width: 40,
        height: 20,
        turns: 0,
        flipped: false,
        tile: Some(RowTile {
            left: 10,
            top: 10,
            width: 60,
            height: 40,
            marked: true,
        }),
        faded: 0.0,
    }];
    let view = TextView {
        display: editor.current().1.display(),
        buffer,
        revision: 1,
        screen: &screen,
        cursor: DisplayPoint::new(1000, 0),
        cursor_style: CursorStyle::Box,
        others: &[],
        preedit: None,
        fills: &[],
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: None,
        marks: TextMarks::NONE,
        styled: false,
        bold: false,
        sprites: Default::default(),
        pictures: &pictures,
        secret: false,
        looks: &[],
    };
    let text = Pane {
        rows: PaneRows::Grid,
        content: PaneContent::Text(view),
        ..pane(0, (0, 0, 4, 10), 0, Some(Face::Text), &[])
    };
    let pixels = draw(&[text]);
    let theme = theme();
    assert_is(
        &pixels,
        (32, 58),
        [1.0, 0.0, 0.0, 1.0],
        "the picture's left",
    );
    assert_is(&pixels, (64, 58), [0.0, 0.0, 1.0, 1.0], "its right");
    let fill = theme.background(Face::Float);
    assert_is(&pixels, (22, 58), fill, "the tile beside the picture");
    assert_is(&pixels, (48, 42), fill, "the tile above the picture");
    let mark = theme.foreground(Face::SessionPointBar);
    assert_is(&pixels, (15, 58), mark, "the line around the tile");
    assert_is(&pixels, (10, 58), PAPER(), "past the line");
    assert_is(&pixels, (48, 33), PAPER(), "the block above the line");
}
