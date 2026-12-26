//! Tests of a grid's tiles: where their boxes, marks and pictures go in a text view.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake atlas stands for glyphs.

use oso_core::buffer::Buffer;
use oso_core::display_map::{Block, DisplayPoint};
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;
use oso_core::window::{Screen, ViewSize};

use crate::image::MAX_IMAGES;
use crate::pane::{
    CursorStyle, Face, FloatFill, PaneContent, PaneImage, Panel, RowPicture, RowTile, TextMarks,
    TextView,
};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, id, pane, rect, theme};

/// The scene of a pane of 6 rows of 20 px by 20 cells of 10, past an 8 px margin: `a`, a block
/// `height` px tall with `pictures` over its row, then `b`, scrolled by `wheel` base rows, with
/// a panel in a pane beside it, of the same layer, if `beside`.
fn scene_of(pictures: &[RowPicture<'_>], (height, wheel): (u32, isize), beside: bool) -> Scene {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "a\nb\n"));
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_view_size(ViewSize::new(6, 20));
    let buffer = editor.window().buffer();
    let block = Block {
        line: 0,
        height,
        key: 0,
    };
    editor.set_blocks(buffer, 0..usize::MAX, &[block]);
    let window = editor.window().id();
    editor.scroll_view(window, wheel);
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    let view = TextView {
        display: editor.current().1.display(),
        buffer: id(),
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
        pictures,
        secret: false,
        looks: &[],
    };
    let mut panes = vec![pane(0, rect(0, 0, 6, 20), 0, PaneContent::Text(view))];
    if beside {
        let mut side = pane(1, rect(0, 20, 6, 20), 0, PaneContent::Lines(&[]));
        side.panel = Some(Panel {
            cells: rect(2, 24, 2, 10),
            fill: FloatFill::Prompt,
            edge: Face::FloatEdge,
            field: None,
            field_room: rect(2, 24, 2, 10),
            selected: None,
            marked: None,
            keys: &[],
            chips: &[],
            inside: crate::pane::Inside::NONE,
        });
        panes.insert(0, side);
    }
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, &panes, &mut FakeAtlas::default());
    scene
}

fn image() -> PaneImage {
    PaneImage {
        id: 7,
        version: 1,
        keep: true,
        width: 40,
        height: 30,
        pixels: vec![255; 40 * 30 * 4].into(),
    }
}

/// `image`, 40 by 30 px, over row `row` from column 4, in a tile of 60 by 50 px at `at`.
fn tiled(image: &PaneImage, row: usize, at: (u32, u32), marked: bool) -> RowPicture<'_> {
    RowPicture {
        row,
        column: 4,
        image,
        width: 40,
        height: 30,
        turns: 0,
        flipped: false,
        tile: Some(RowTile {
            left: at.0,
            top: at.1,
            width: 60,
            height: 50,
            marked,
        }),
        faded: 0.0,
    }
}

#[test]
fn tiles_stand_side_by_side_under_their_pictures_centred_in_them() {
    let image = image();
    let pictures = [
        tiled(&image, 1, (0, 10), false),
        tiled(&image, 1, (70, 10), false),
    ];
    let scene = scene_of(&pictures, (70, 0), false);
    // Past the margin and four cells, and past the row of `a` and the block's first 10 px.
    let boxes: Vec<[f32; 4]> = scene.rounded().iter().map(|r| r.rect).collect();
    assert_eq!(boxes, [[48.0, 38.0, 60.0, 50.0], [118.0, 38.0, 60.0, 50.0]]);
    let theme = theme();
    for tile in scene.rounded() {
        assert_eq!(tile.fill, theme.background(Face::Float));
        assert_eq!(tile.outline, theme.foreground(Face::FloatEdge));
        assert_eq!(tile.params[0].to_bits(), 1.0f32.to_bits(), "a device pixel");
    }
    let drawn: Vec<[f32; 4]> = scene.images().iter().map(|d| d.instance.rect).collect();
    assert_eq!(drawn, [[58.0, 48.0, 40.0, 30.0], [128.0, 48.0, 40.0, 30.0]]);
}

#[test]
fn the_tile_at_point_has_a_thick_line_past_its_edge_which_the_row_not_the_column_cuts() {
    let image = image();
    let scene = scene_of(&[tiled(&image, 1, (0, 10), true)], (70, 0), false);
    let [tile, mark] = scene.rounded() else {
        panic!("a tile and its mark, not {:?}", scene.rounded());
    };
    assert_eq!(mark.fill, [0.0; 4]);
    assert_eq!(mark.outline, theme().foreground(Face::SessionPointBar));
    assert!(mark.params[0] >= 2.0 * tile.params[0], "{mark:?}");
    for side in 0..2 {
        assert!(mark.rect[side] < tile.rect[side], "{mark:?}");
        assert!(mark.rect[side + 2] > tile.rect[side + 2], "{mark:?}");
    }
    // Its left side is past the picture's column, 48 px from the surface's edge, and shows.
    assert!(mark.bounds[0] < 48.0, "{mark:?}");
}

#[test]
fn what_the_view_s_top_cuts_of_a_block_cuts_its_tiles_and_pictures() {
    let image = image();
    // Two base rows of the wheel: past `a`, then 20 px into the block of 200.
    let pictures = [
        tiled(&image, 0, (0, 0), false),
        tiled(&image, 0, (0, 60), false),
    ];
    let scene = scene_of(&pictures, (200, 2), false);
    let [first, second] = scene.rounded() else {
        panic!("two tiles, not {:?}", scene.rounded());
    };
    assert_eq!(first.rect, [48.0, -12.0, 60.0, 50.0]);
    assert_eq!(first.bounds[1].to_bits(), 8.0f32.to_bits(), "{first:?}");
    assert_eq!(second.rect, [48.0, 48.0, 60.0, 50.0]);
    let drawn: Vec<([f32; 4], f32)> = (scene.images().iter())
        .map(|d| (d.instance.rect, d.instance.uv[1]))
        .collect();
    // The first picture starts 10 px down its tile: its first 10 px are cut, a third of it.
    assert_eq!(drawn[0].0, [58.0, 8.0, 40.0, 20.0]);
    assert!((drawn[0].1 - 1.0 / 3.0).abs() < 1e-6, "{drawn:?}");
    assert_eq!(drawn[1], ([58.0, 58.0, 40.0, 30.0], 0.0));
}

#[test]
fn a_tile_out_of_the_pane_is_not_drawn() {
    let image = image();
    // Past the pane's right edge, 160 px after column 4, and past its bottom.
    let pictures = [
        tiled(&image, 1, (170, 0), true),
        tiled(&image, 1, (0, 150), true),
    ];
    let scene = scene_of(&pictures, (400, 0), false);
    assert!(scene.rounded().is_empty(), "{:?}", scene.rounded());
    assert!(scene.images().is_empty());
}

#[test]
fn however_many_tiles_show_a_panel_built_after_them_in_their_layer_has_its_box() {
    let image = image();
    let many = vec![tiled(&image, 1, (0, 0), true); 2 * MAX_IMAGES];
    let alone = scene_of(&many, (70, 0), false).rounded().len();
    assert_eq!(alone, 2 * MAX_IMAGES);
    let panel = scene_of(&[], (70, 0), true);
    assert_eq!(panel.rounded().len(), 1);
    let both = scene_of(&many, (70, 0), true);
    assert_eq!(both.layers().len(), 1);
    assert!(both.rounded().contains(&panel.rounded()[0]));
}
