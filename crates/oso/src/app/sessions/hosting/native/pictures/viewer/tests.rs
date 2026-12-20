//! Tests of the picture viewer (ADR 0325): how large its float is, where a turn ends, and what
//! its edges say.
//!
//! Must not depend on: a window, files or the view helper.

use super::{LEAST, UNKNOWN, says_of, size_for, turned};

/// The most columns and rows, and a cell's pixels.
const ROOM: (usize, usize) = (160, 40);
const CELL: (f64, f64) = (10.0, 20.0);

#[test]
fn its_size_is_the_largest_pictures_at_a_pixel_to_a_logical_pixel() {
    // 800 by 400 pixels: 80 cells and the sides' four, by 20.
    assert_eq!(size_for(&[(800, 400)], ROOM, CELL, 1.0), (84, 20));
    // The widest and the tallest of several.
    let sizes = [(800, 400), (300, 600), (900, 100)];
    assert_eq!(size_for(&sizes, ROOM, CELL, 1.0), (94, 30));
    // On a 2x screen, two device pixels to each of a picture's.
    let cell = (20.0, 40.0);
    assert_eq!(size_for(&[(800, 400)], ROOM, cell, 2.0), (84, 20));
}

#[test]
fn a_picture_too_large_is_fitted_and_the_float_is_no_larger_than_it_needs() {
    // 1560 by 800 pixels of room: half of 3120 by 800, so 20 rows of the 40.
    assert_eq!(size_for(&[(3120, 800)], ROOM, CELL, 1.0), (160, 20));
    // As tall as the room: a quarter of 1600 by 3200.
    assert_eq!(size_for(&[(1600, 3200)], ROOM, CELL, 1.0), (52, 40));
}

#[test]
fn a_small_picture_s_float_still_holds_its_words_where_there_is_room() {
    assert_eq!(size_for(&[(16, 16)], ROOM, CELL, 1.0), LEAST);
    assert_eq!(size_for(&[(16, 16)], (40, 5), CELL, 1.0), (40, 5));
    assert_eq!(size_for(&[], ROOM, CELL, 1.0), UNKNOWN);
    assert_eq!(size_for(&[], (0, 0), CELL, 1.0), (1, 1));
}

#[test]
fn it_stops_at_the_first_and_the_last_and_says_so() {
    let (next, previous) = (Some("No next picture"), Some("No previous picture"));
    assert_eq!(turned(0, 1, 3), (1, None));
    assert_eq!(turned(0, 2, 3), (2, None));
    assert_eq!(turned(0, 9, 3), (2, next), "as far as there are");
    assert_eq!(turned(2, 1, 3), (2, next));
    assert_eq!(turned(2, -2, 3), (0, None));
    assert_eq!(turned(0, -1, 3), (0, previous));
    assert_eq!(turned(1, i64::MIN, 3), (0, previous));
}

#[test]
fn its_edges_name_the_picture_and_its_place_and_its_sides_turn_where_there_is_one() {
    let names: Vec<String> = ["a.png", "b.png", "c.png"].map(Into::into).into();
    let says = says_of(&names, 1);
    assert_eq!((&*says.name, &*says.place), ("b.png", "2 / 3"));
    assert_eq!(says.beside, [true, true]);
    assert_eq!(says_of(&names, 0).beside, [false, true]);
    assert_eq!(says_of(&names, 2).beside, [true, false]);
}
