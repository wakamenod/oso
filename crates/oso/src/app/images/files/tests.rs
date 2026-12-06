//! Tests of choosing the picture `n` and `p` visit: in a listing's order, and on scratch
//! directories in a new listing's.
//!
//! Must not depend on: winit, or a window.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use super::{next_picture, pick};
use crate::dired::Row;

/// A listing's row named `name`, which `RET` enters if `enters`.
fn row(name: &str, enters: bool) -> Row {
    Row {
        name: name.into(),
        enters,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    }
}

fn names<'a>(names: &'a [&'a str]) -> impl Iterator<Item = &'a OsStr> {
    names.iter().map(OsStr::new)
}

#[test]
fn the_picture_n_steps_on_skips_other_files_and_stops_at_the_ends() {
    let listed = ["a.png", "notes.txt", "b.JPG", "c.svg", "d.rs", "e.gif"];
    let picked = |own: &str, steps| pick(names(&listed), OsStr::new(own), steps);
    assert_eq!(picked("a.png", 1), Some(Some("b.JPG".into())));
    assert_eq!(picked("a.png", 2), Some(Some("c.svg".into())));
    assert_eq!(picked("e.gif", -2), Some(Some("b.JPG".into())));
    assert_eq!(picked("e.gif", -3), Some(Some("a.png".into())));
    assert_eq!(picked("e.gif", 1), Some(None), "no going round");
    assert_eq!(picked("a.png", -1), Some(None));
    assert_eq!(picked("a.png", i64::MIN), Some(None));
    assert_eq!(picked("gone.png", 1), None, "its own file is not listed");
    // A picture opened in image-mode by its bytes, whose name gives no mode, is still a place.
    let shot = ["a.png", "shot", "b.png"];
    assert_eq!(
        pick(names(&shot), OsStr::new("shot"), -1),
        Some(Some("a.png".into()))
    );
}

#[test]
fn a_listing_s_order_is_followed_and_its_directories_are_not_pictures() {
    let rows = [
        row(".", true),
        row("..", true),
        row("z.png", false),
        row("dir.png", true),
        row("a.png", false),
    ];
    let next = next_picture(Path::new("/no/such/dir/z.png"), 1, Some(&rows));
    assert_eq!(next, Ok(PathBuf::from("/no/such/dir/a.png")));
    let previous = next_picture(Path::new("/no/such/dir/z.png"), -1, Some(&rows));
    assert_eq!(previous, Err("No prev file in this directory".into()));
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let name = format!("osoimagefiles-{}-{test}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn with_no_listing_the_directory_is_read_in_a_new_listing_s_order() {
    let scratch = Scratch::new("read");
    for name in ["B.png", "a.png", "c.txt", "d.gif"] {
        fs::write(scratch.0.join(name), b"").unwrap();
    }
    fs::create_dir(scratch.0.join("Ab.png")).unwrap();
    let own = scratch.0.join("a.png");
    // By name ignoring case, as dired's default: a.png, B.png, d.gif; the directory is left out.
    assert_eq!(next_picture(&own, 1, None), Ok(scratch.0.join("B.png")));
    assert_eq!(next_picture(&own, 2, None), Ok(scratch.0.join("d.gif")));
    assert_eq!(
        next_picture(&own, 3, None),
        Err("No next file in this directory".into())
    );
    // A listing that does not hold the file yet is passed over for the directory.
    let stale = [row("x.png", false)];
    assert_eq!(
        next_picture(&own, 1, Some(&stale)),
        Ok(scratch.0.join("B.png"))
    );
}

#[test]
fn a_directory_that_cannot_be_read_says_so() {
    let next = next_picture(Path::new("/no/such/dir/a.png"), 1, None);
    assert!(next.is_err_and(|why| why.starts_with("Cannot read /no/such/dir")));
}
