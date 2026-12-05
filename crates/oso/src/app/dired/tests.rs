//! Tests of the directory editor's glue that need no window.
//!
//! Must not depend on: winit.

use std::path::{Path, PathBuf};

use super::{entry_named, lexically_clean};
use crate::dired::Row;

#[test]
fn a_directory_is_cleaned_by_its_words() {
    let start = Path::new("/start");
    assert_eq!(
        lexically_clean(Path::new("/a/./b/../c/"), start),
        PathBuf::from("/a/c")
    );
    assert_eq!(
        lexically_clean(Path::new("sub"), start),
        PathBuf::from("/start/sub")
    );
    assert_eq!(lexically_clean(Path::new("/.."), start), PathBuf::from("/"));
}

#[test]
fn j_finds_an_entry_of_the_directory_listed_by_its_name() {
    let row = |name: &str| Row {
        name: name.into(),
        enters: name == "sub",
        modified: None,
        face: None,
        name_len: name.len(),
    };
    let rows: Vec<Row> = [".", "..", "a.md", "a.md~", "b.md", "sub"]
        .into_iter()
        .map(row)
        .collect();
    let directory = Path::new("/tmp/d");
    let find = |path: &str| entry_named(directory, &rows, Path::new(path));
    assert_eq!(find("/tmp/d/b.md"), Some(4));
    assert_eq!(find("b.md"), Some(4));
    assert_eq!(find("a.md~"), Some(3));
    assert_eq!(find("/tmp/d/sub/"), Some(5));
    assert_eq!(find("/tmp/d/x/../b.md"), Some(4));
    // As in Emacs: no listed row for the directory itself, the one above, a name in another
    // case or a path below.
    for none in [
        "/tmp/d/",
        "/tmp/d/.",
        "/tmp/d/..",
        "/tmp/d/B.MD",
        "/tmp/d/b",
        "/tmp/d/nope",
        "/tmp/d/sub/inner.txt",
        "/tmp/b.md",
        "/",
    ] {
        assert_eq!(find(none), None, "{none}");
    }
}
