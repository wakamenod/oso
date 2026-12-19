//! Tests of where a grid's pictures go (ADR 0325): the row's height, its growing, the tiles'
//! shapes and the rows they make, and the sizes no picture passes.
//!
//! Must not depend on: files, the transcript's rows or the UI; the sizes are made here.

use oso_core::buffer::PictureTile;

use super::{Arranged, arranged};
use crate::app::draw::Room;

/// A 2x screen's window: a line 40 device pixels tall, and past column 4 and the mark's room,
/// text 1400 wide, so that a row is 240 tall, a grown one 560, and a gap is 20.
const ROOM: Room = Room {
    width: 1400.0 + 5.0 * 16.0 + 16.0,
    height: 1700.0,
    cell: 16.0,
    line: 40.0,
    scale: 2.0,
};

fn fit(sizes: &[(u32, u32)], room: Room) -> (Arranged, u32) {
    let sizes: Vec<_> = (1..).zip(sizes.iter().map(|size| Some(*size))).collect();
    arranged(&sizes, 4, room).expect("a grid")
}

/// The tiles' left, top, width and height.
fn places(tiles: &Arranged) -> Vec<[u32; 4]> {
    (tiles.iter())
        .map(|(tile, _)| [tile.left, tile.top, tile.width, tile.height])
        .collect()
}

#[test]
fn a_row_is_six_lines_tall_and_the_next_starts_where_the_room_ends() {
    // 16:10, 384 wide each: three and their gaps take 1192 of 1400, and a fourth would not fit.
    let (tiles, height) = fit(&[(1600, 1000); 5], ROOM);
    assert_eq!(
        places(&tiles),
        [
            [8, 8, 384, 240],
            [412, 8, 384, 240],
            [816, 8, 384, 240],
            [8, 268, 384, 240],
            [412, 268, 384, 240],
        ]
    );
    // The mark's room above, and a gap below.
    assert_eq!(height, 8 + 240 + 20 + 240 + 20);
    assert!(tiles.iter().all(|(_, shown)| *shown == Some((384, 240))));
    let serials: Vec<_> = tiles.iter().map(|(tile, _)| tile.picture).collect();
    assert_eq!(serials, [Some(1), Some(2), Some(3), Some(4), Some(5)]);
}

#[test]
fn one_row_grows_to_the_rooms_width_or_fourteen_lines() {
    // Three of 16:10 fill 1400 at 283 tall.
    let (tiles, _) = fit(&[(1600, 1000); 3], ROOM);
    let [.., last] = places(&tiles)[..] else {
        panic!("three tiles");
    };
    assert_eq!(last[3], 283);
    assert!((1395..=1408).contains(&(last[0] + last[2])), "{last:?}");
    // Two tall ones would be taller than 14 lines: 560.
    let (tiles, _) = fit(&[(900, 1600); 2], ROOM);
    assert_eq!(places(&tiles)[0], [8, 8, 315, 560]);
    // Four that fit do not shrink below six lines, and go on to a second row.
    let (tiles, _) = fit(&[(1600, 1000); 4], ROOM);
    assert_eq!(places(&tiles)[3], [8, 268, 384, 240]);
}

#[test]
fn a_wide_and_a_tall_picture_are_whole_in_a_tile_of_bounded_shape() {
    let (tiles, _) = fit(
        &[(4000, 400), (400, 4000), (1600, 1000), (1600, 1000)],
        ROOM,
    );
    let shown: Vec<_> = tiles.iter().map(|(_, shown)| shown.unwrap()).collect();
    assert_eq!(places(&tiles)[0][2..], [528, 240], "2.2 times as wide");
    assert_eq!(shown[0], (528, 53));
    assert_eq!(places(&tiles)[1][2..], [120, 240], "half as wide");
    assert_eq!(shown[1], (24, 240));
}

#[test]
fn no_picture_is_larger_than_a_pixel_to_a_logical_pixel_nor_a_row_than_the_tallest() {
    // 50 and 30 pixels tall: 100 and 60 on this screen.
    let (tiles, height) = fit(&[(60, 50), (60, 30)], ROOM);
    assert_eq!(places(&tiles), [[8, 8, 120, 100], [148, 8, 200, 100]]);
    let shown: Vec<_> = tiles.iter().map(|(_, shown)| shown.unwrap()).collect();
    assert_eq!(shown, [(120, 100), (120, 60)]);
    assert_eq!(height, 128);
}

#[test]
fn a_tile_is_no_wider_than_a_narrow_room_nor_a_row_taller_than_a_low_one() {
    let narrow = Room {
        width: 200.0 + 5.0 * 16.0 + 16.0,
        ..ROOM
    };
    let (tiles, _) = fit(&[(1600, 1000); 2], narrow);
    assert_eq!(
        places(&tiles),
        [[8, 8, 200, 240], [8, 268, 200, 240]],
        "one a row"
    );
    assert_eq!(tiles[0].1, Some((200, 125)), "whole in it");
    let low = Room {
        height: 200.0,
        ..ROOM
    };
    let (tiles, _) = fit(&[(1600, 1000); 2], low);
    assert_eq!(places(&tiles)[0][3], 120, "the text but two lines");
}

#[test]
fn taller_lines_and_a_larger_scale_make_larger_rows() {
    let zoomed = Room {
        line: 60.0,
        cell: 24.0,
        width: 1400.0 + 5.0 * 24.0 + 16.0,
        ..ROOM
    };
    let (tiles, _) = fit(&[(1600, 1000); 4], zoomed);
    assert_eq!(places(&tiles)[0][3], 360);
}

#[test]
fn one_whose_size_could_not_be_read_has_an_empty_square_and_none_at_all_no_grid() {
    let sizes = [(1, Some((1600, 1000))), (2, None), (3, Some((1600, 1000)))];
    let (tiles, _) = arranged(&sizes, 4, ROOM).unwrap();
    let (tile, shown) = tiles[1];
    assert_eq!((tile.picture, shown), (None, None));
    assert_eq!(tile.width, tile.height);
    assert_ne!(tile, PictureTile::default());
    assert!(arranged(&[(1, None), (2, None)], 4, ROOM).is_none());
    let no_room = Room {
        width: 90.0,
        ..ROOM
    };
    assert!(arranged(&sizes, 4, no_room).is_none());
}
