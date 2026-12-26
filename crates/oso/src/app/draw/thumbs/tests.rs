//! Tests of the blocks' keys and of the pictures a frame puts over them: a grid's tiles in view,
//! with pixels or none, and the line around the one at point (ADR 0325).
//!
//! Must not depend on: the view helper or the renderer; the pictures are made here.

use std::collections::HashMap;
use std::sync::Arc;

use oso_core::buffer::{BufferId, Mode, PictureGrid, PictureTile};
use oso_core::display_map::Block;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, PixelGrid};
use oso_core::selection::SelectionSet;
use oso_core::window::DockSlot;
use oso_render::{PaneImage, RowTile};

use super::super::tiled::WindowCells;
use super::{NoPixels, ThumbDrawn, block_key, grid_key, of_key, rooms_of, row_pictures};

#[test]
fn a_blocks_key_says_its_thumbnail_and_column_and_no_other_key_does() {
    assert_eq!(of_key(block_key(7, 4)), Some((7, 4)));
    assert_eq!(of_key(block_key(0, 3)), Some((0, 3)));
    assert_eq!(of_key(block_key(5, 1000)), Some((5, 255)));
    // A view's picture, a page's icon, a block of another mode's.
    assert_eq!(of_key(1 << 62), None);
    assert_eq!(of_key(1 << 63), None);
    assert_eq!(of_key(12), None);
    assert_eq!(of_key(grid_key(7)), None);
    assert_ne!(grid_key(7), grid_key(8));
}

/// A transcript in a frame of 12 lines of 20 pixels, with a grid of three tiles below its first
/// line, the second with no size and the third 200 pixels down.
fn editor() -> (Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 60,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    let id = editor.add_native_session_buffer("*claude: x*");
    editor.replace_native_rows(id, 0..0, "a\nb\n", &[]);
    editor.show(id);
    // On the label before the block comes: a window at the end would go on past it.
    editor.current_mut().0.selections = SelectionSet::new(0);
    let block = Block {
        line: 0,
        height: 400,
        key: grid_key(3),
    };
    assert!(editor.set_blocks(id, 0..3, &[block]));
    let tile = |picture, left, top| PictureTile {
        picture,
        left,
        top,
        width: 40,
        height: 50,
    };
    let grid = PictureGrid {
        column: 2,
        tiles: vec![
            tile(Some(3), 0, 0),
            tile(None, 50, 0),
            tile(Some(4), 0, 300),
        ],
        at: 1,
    };
    editor.set_picture_grids(id, HashMap::from([(grid_key(3), grid)]));
    (editor, id)
}

fn drawn(shown: (u32, u32)) -> ThumbDrawn {
    ThumbDrawn {
        image: PaneImage {
            id: 9,
            version: 1,
            keep: true,
            width: 1,
            height: 1,
            pixels: Arc::from([0; 4]),
        },
        turns: 1,
        flipped: false,
        shown,
        faded: 0.0,
    }
}

/// A tile as drawn: its picture's id and the size that shows at, its left and top, and whether it
/// is marked.
type Tile = (u64, (u32, u32), [u32; 2], bool);

/// The tiles a frame of `editor` puts over its rows, and the thumbnails it asks pixels of.
fn placed(editor: &Editor) -> (Vec<Tile>, Vec<u64>) {
    let mut cells = WindowCells::default();
    editor.screen_of(editor.window().id(), &mut cells.screen);
    let pixels = HashMap::from([(3, drawn((40, 30)))]);
    let none = NoPixels::default();
    let (mut pictures, mut windows, mut seen) = (Vec::new(), Vec::new(), Vec::new());
    row_pictures(
        editor,
        &[cells],
        (&pixels, &none),
        (&mut pictures, &mut windows),
        &mut seen,
    );
    let tiles = (pictures.iter())
        .map(|picture| {
            let RowTile {
                left, top, marked, ..
            } = picture.tile.expect("a tile");
            assert_eq!((picture.row, picture.column), (1, 2));
            let size = (picture.width, picture.height);
            (picture.image.id, size, [left, top], marked)
        })
        .collect();
    (tiles, seen)
}

#[test]
fn a_grids_tiles_in_view_are_drawn_empty_without_pixels_and_the_one_at_point_marked() {
    let (mut editor, _) = editor();
    let empty = NoPixels::default().0.id;
    let (tiles, seen) = placed(&editor);
    assert_eq!(
        tiles,
        [(9, (40, 30), [0, 0], false), (empty, (0, 0), [50, 0], true)]
    );
    assert_eq!(seen, [3], "the third is below the window");
    // Off the label line no tile is marked.
    editor.current_mut().0.selections = SelectionSet::new(2);
    let (tiles, _) = placed(&editor);
    assert!(tiles.iter().all(|(.., marked)| !marked), "{tiles:?}");
}

#[test]
fn the_rooms_of_one_window_are_the_same() {
    let (editor, id) = editor();
    let rooms = rooms_of(&editor, PixelGrid::new(10.0, 20.0), 2.0, id);
    let [widest, narrowest] = rooms.expect("a window shows it");
    assert_eq!(widest, narrowest);
    assert_eq!((widest.cell, widest.line, widest.scale), (10.0, 20.0, 2.0));
}

/// A transcript's rooms are as high as its text above its composer with an empty draft, whatever
/// the draft (ADR 0200, "A picture above the composer, as amended").
#[test]
fn a_transcripts_room_ends_above_its_composer_and_stays_as_the_draft_grows() {
    let (mut editor, id) = editor();
    let height = |editor: &Editor| {
        let rooms = rooms_of(editor, PixelGrid::new(10.0, 20.0), 2.0, id);
        rooms.expect("a window shows it")[0].height
    };
    let alone = height(&editor);
    let composer = editor.add_internal_buffer("*compose: x*".to_owned(), Mode::Composer);
    editor.set_dock(id, DockSlot::Composer, Some(composer));
    // Its row, its two edges and the blank row above it, of 20 pixels each.
    assert_eq!(height(&editor), alone - 80.0);
    editor.set_internal_text(composer, "one\ntwo\nthree");
    assert_eq!(height(&editor), alone - 80.0);
}
