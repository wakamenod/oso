//! Tests of how inline images are sized and where their paths lead.
//!
//! Must not depend on: the view helper or a window.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;
use oso_core::display_map::MAX_BLOCK_HEIGHT;

use super::{Places, Room, fit, resolve};

/// A window whose text is 1600 device pixels wide, cells of 20, at a scale of 2.
const ROOM: Room = Room {
    width: 1600.0,
    height: 1200.0,
    cell: 20.0,
    line: 40.0,
    scale: 2.0,
};

#[test]
fn an_org_picture_is_500_logical_pixels_wide_small_or_large() {
    // Enlarged: 40×30 to 1000×750 device pixels.
    assert_eq!(fit((40, 30), Mode::Org, ROOM), Some(((1000, 750), 750)));
    // Shrunk to scale.
    assert_eq!(fit((4000, 1000), Mode::Org, ROOM), Some(((1000, 250), 250)));
    // A tall one is not cut: its block is as tall as it shows.
    assert_eq!(
        fit((100, 1000), Mode::Org, ROOM),
        Some(((1000, 10000), 10000))
    );
}

#[test]
fn a_markdown_picture_shows_at_its_own_size_at_most_700_logical_pixels_wide() {
    // A pixel of the picture a logical pixel: twice as many device pixels.
    assert_eq!(fit((40, 30), Mode::Markdown, ROOM), Some(((80, 60), 60)));
    assert_eq!(
        fit((700, 70), Mode::Markdown, ROOM),
        Some(((1400, 140), 140))
    );
    assert_eq!(
        fit((2800, 280), Mode::Markdown, ROOM),
        Some(((1400, 140), 140))
    );
}

#[test]
fn a_picture_is_at_most_the_text_column_wide_and_its_block_at_most_the_tallest() {
    let narrow = Room {
        width: 420.0,
        ..ROOM
    };
    assert_eq!(fit((40, 30), Mode::Org, narrow), Some(((400, 300), 300)));
    assert_eq!(
        fit((400, 30), Mode::Markdown, narrow),
        Some(((400, 30), 30))
    );
    let tall = fit((1, 1000), Mode::Org, ROOM).unwrap();
    assert_eq!(tall.1, MAX_BLOCK_HEIGHT);
    // None for no room or no pixels.
    let none = Room {
        width: 20.5,
        ..ROOM
    };
    assert_eq!(fit((40, 30), Mode::Org, none), None);
    assert_eq!(fit((0, 30), Mode::Org, ROOM), None);
}

#[test]
fn paths_lead_from_the_files_directory_the_home_or_where_they_say() {
    let places = Places {
        directory: Some(Path::new("/notes")),
        home: Some(Path::new("/home/me")),
    };
    let at = |target| resolve(target, places);
    assert_eq!(at("a.png"), Some(PathBuf::from("/notes/a.png")));
    assert_eq!(at("./img/a.png"), Some(PathBuf::from("/notes/./img/a.png")));
    assert_eq!(at("../a.png"), Some(PathBuf::from("/notes/../a.png")));
    assert_eq!(at("/abs/a.png"), Some(PathBuf::from("/abs/a.png")));
    assert_eq!(at("~/a.png"), Some(PathBuf::from("/home/me/a.png")));
    assert_eq!(at("~other/a.png"), None);
    let nowhere = Places {
        directory: None,
        home: None,
    };
    assert_eq!(resolve("a.png", nowhere), None);
    assert_eq!(resolve("~/a.png", nowhere), None);
    // An absolute path needs no place. On Windows that has a drive: a rooted path without
    // one, `/abs/a.png`, takes the drive of the file's directory, and with none is no file.
    let absolute = if cfg!(windows) {
        r"C:\abs\a.png"
    } else {
        "/abs/a.png"
    };
    assert_eq!(resolve(absolute, nowhere), Some(PathBuf::from(absolute)));
    if cfg!(windows) {
        assert_eq!(resolve("/abs/a.png", nowhere), None);
    }
}
