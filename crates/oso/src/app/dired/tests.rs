//! Tests of the directory editor's glue that need no window.
//!
//! Must not depend on: winit.

use std::path::{Path, PathBuf};

use super::lexically_clean;
use super::visit::{Displayed, displayed, entry_named, nth_dirline};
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
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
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

#[test]
fn angle_brackets_count_directory_rows_and_no_links() {
    use oso_core::syntax::Highlight;
    let row = |name: &str, face| Row {
        name: name.into(),
        enters: false,
        modified: None,
        len: 0,
        face,
        name_len: name.len(),
        target_len: None,
    };
    let dir = Some(Highlight::DiredDirectory);
    // Header on line 0; rows from line 1.
    let rows = [
        row(".", dir),
        row("..", dir),
        row("adir", dir),
        row("b.md", None),
        row("dlink", Some(Highlight::DiredSymlink)),
        row("zdir", dir),
    ];
    // `from` is the first line looked at going down: the cursor's next, or its own at its start.
    assert_eq!(nth_dirline(&rows, 1, 0, 1), Some(1), "from the header, `.`");
    assert_eq!(nth_dirline(&rows, 1, 4, 1), Some(6), "past the link, zdir");
    assert_eq!(nth_dirline(&rows, 1, 1, 3), Some(3));
    assert_eq!(nth_dirline(&rows, 1, 7, 1), None, "none below zdir");
    assert_eq!(nth_dirline(&rows, 1, 1, 9), None, "too many: none");
    // Going up, `from` is the cursor's line plus one: rows before the cursor's.
    assert_eq!(
        nth_dirline(&rows, 1, 7, -1),
        Some(3),
        "from zdir, past the link, adir"
    );
    assert_eq!(nth_dirline(&rows, 1, 7, -3), Some(1));
    assert_eq!(nth_dirline(&rows, 1, 2, -1), None, "none above `.`");
    assert_eq!(nth_dirline(&rows, 1, 1, -1), None, "none above the header");
    assert_eq!(
        nth_dirline(&rows, 1, 5, 0),
        Some(4),
        "0: the cursor's own row"
    );
    assert_eq!(nth_dirline(&rows, 1, 1, 0), None, "0 on the header: none");
    assert_eq!(nth_dirline(&rows, 1, 1, isize::MIN), None);
    assert_eq!(nth_dirline(&rows, 1, usize::MAX, 1), None);
}

#[test]
fn c_o_shows_a_file_or_a_listing_and_dot_dot_the_one_above() {
    let row = |name: &str, enters: bool| Row {
        name: name.into(),
        enters,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    };
    let directory = Path::new("/home/me/src");
    assert_eq!(
        displayed(directory, &row("a.rs", false)),
        Some(Displayed::File(PathBuf::from("/home/me/src/a.rs")))
    );
    assert_eq!(
        displayed(directory, &row("sub", true)),
        Some(Displayed::Listing(PathBuf::from("/home/me/src/sub"), None))
    );
    assert_eq!(
        displayed(directory, &row(".", true)),
        Some(Displayed::Listing(PathBuf::from("/home/me/src"), None))
    );
    assert_eq!(
        displayed(directory, &row("..", true)),
        Some(Displayed::Listing(
            PathBuf::from("/home/me"),
            Some("src".into())
        ))
    );
    assert_eq!(displayed(Path::new("/"), &row("..", true)), None);
}

/// `C-x C-q` edits only the names a row shows exactly: never `.` or `..`, nor one written
/// escaped or not UTF-8.
#[cfg(unix)]
#[test]
fn names_shown_exactly_are_the_ones_edited() {
    use super::names::name_fields;
    use std::os::unix::ffi::OsStringExt;
    let row = |name: std::ffi::OsString, name_len: usize| Row {
        name,
        enters: false,
        modified: None,
        len: 0,
        face: None,
        name_len,
        target_len: None,
    };
    let rows = [
        row(".".into(), 1),
        row("..".into(), 2),
        row("a.md".into(), 4),
        row("two\nlines".into(), 11),
        row("back\\slash".into(), 11),
        row(std::ffi::OsString::from_vec(b"bad\xff".to_vec()), 6),
        row("日本.txt".into(), "日本.txt".len()),
    ];
    let lines: Vec<(usize, usize)> = (name_fields(1, &rows).iter())
        .map(|field| (field.line, field.len))
        .collect();
    assert_eq!(lines, [(3, 4), (7, "日本.txt".len())]);
}

/// `C-c C-c` refuses a new name that leaves the directory, and two rows to one name, before
/// anything runs; an emptied name leaves its row, and an emptied target means `/dev/null`.
#[test]
fn what_was_typed_is_checked_before_anything_runs() {
    use super::names::planned;
    use oso_core::editor::EditedName;
    let row = |name: &str| Row {
        name: name.into(),
        enters: false,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    };
    let edited = |line: usize, name: Option<&str>, target: Option<&str>| EditedName {
        line,
        name: name.map(str::to_owned),
        target: target.map(str::to_owned),
    };
    let directory = Path::new("/d");
    let (a, b, l) = (row("a"), row("b"), row("l"));
    for refused in ["../x", "/tmp/x", "sub//x", "sub/", "./x", "x/./y", "x\0y"] {
        let why = planned(directory, None, &[(&a, &edited(1, Some(refused), None))]);
        assert!(
            why.unwrap_err().contains("below this directory"),
            "{refused:?}"
        );
    }
    let twice = [
        (&a, &edited(1, Some("c"), None)),
        (&b, &edited(2, Some("c"), None)),
    ];
    assert_eq!(
        planned(directory, None, &twice).unwrap_err(),
        "Trying to rename 2 files to the same name"
    );
    let emptied = [(&a, &edited(1, Some(""), None))];
    assert_eq!(planned(directory, None, &emptied), Ok(None));
    let plan = planned(
        directory,
        None,
        &[
            (&a, &edited(1, Some("sub/new/a"), None)),
            (&b, &edited(2, Some(""), None)),
            (&l, &edited(3, None, Some(""))),
        ],
    )
    .unwrap()
    .unwrap();
    assert_eq!(plan.names, ["a", "l"]);
    assert_eq!(plan.changes[0].to, Some(PathBuf::from("sub/new/a")));
    assert_eq!(plan.changes[1].to, None);
    assert_eq!(plan.changes[1].link, Some(PathBuf::from("/dev/null")));
}
