//! Tests of the directory editor's glue that need no window.
//!
//! Must not depend on: winit.

use std::path::{Path, PathBuf};

use oso_core::buffer::FileStamp;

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

#[test]
fn j_and_angle_brackets_scroll_to_a_row_out_of_view() {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, Listing, ListingShown};
    use oso_core::load::decode_all;
    use oso_core::syntax::Highlights;
    use oso_core::window::ViewSize;

    use super::visit::move_cursors;

    // A header and 40 rows, in a window of 10.
    let mut text = String::from("  /tmp/d/:\n");
    for i in 0..40 {
        text.push_str(&format!("  -rw-  f{i:02}\n"));
    }
    let mut editor = Editor::with_buffer(Buffer::from_text("other", ""));
    editor.set_view_size(ViewSize::new(10, 40));
    let other = editor.window().buffer();
    let id = editor.add_listing(PathBuf::from("/tmp/d"));
    editor.show(id);
    let record = Listing {
        directory: PathBuf::from("/tmp/d"),
        header_lines: 1,
        name_column: 8,
        rows: 40,
        details: true,
        order: oso_core::editor::ListingOrder::Name,
        note: String::new(),
        switches: String::new(),
        marked: 0,
        flagged: 0,
    };
    let shown = ListingShown {
        record: record.clone(),
        highlights: Highlights::new(text.len()),
        resolved: Some(vec![PathBuf::from("/tmp/d")]),
        line: 1,
        lines: Vec::new(),
    };
    editor.set_listing_text(id, decode_all(text.as_bytes(), Default::default()), shown);
    editor.follow_cursor();
    let in_view = |editor: &Editor, row: usize| {
        let rope = editor.buffer(id).unwrap().text();
        let top = rope.offset_to_point(editor.window().scroll().start).row;
        let cursor = editor.window().selections.primary().cursor;
        assert_eq!(rope.offset_to_point(cursor).row, row);
        (top..top + 10).contains(&row)
    };
    assert!(in_view(&editor, 1));
    // `j` to the last row, which was below the view.
    let found = move_cursors(&mut editor, id, |text, _| Some(record.name_start(text, 40)));
    assert_eq!(found, Some(true));
    assert!(in_view(&editor, 40));
    assert_eq!(
        editor.window().selections.primary().cursor,
        text.find("f39").unwrap()
    );
    // `<` back up to a row above it.
    let found = move_cursors(&mut editor, id, |text, _| Some(record.name_start(text, 2)));
    assert_eq!(found, Some(true));
    assert!(in_view(&editor, 2));
    // No row to go to leaves the cursor and the view.
    let start = editor.window().scroll().start;
    assert_eq!(move_cursors(&mut editor, id, |_, _| None), Some(false));
    assert!(in_view(&editor, 2));
    assert_eq!(editor.window().scroll().start, start);
    // Nor does the listing, once the window shows another buffer.
    editor.show(other);
    assert_eq!(move_cursors(&mut editor, id, |_, _| Some(0)), None);
}

#[test]
fn a_new_listing_keeps_each_window_on_its_name_or_on_the_header() {
    let row = |name: &str| Row {
        name: name.into(),
        enters: false,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    };
    let rows = |names: &[&str]| -> Vec<Row> { names.iter().map(|name| row(name)).collect() };
    let old = rows(&[".", "..", "b.md", "c.md"]);
    let new = rows(&[".", "..", "a.md", "b.md"]);
    let window = oso_core::editor::Editor::default().window().id();
    let sort = crate::dired::Sort::default();
    let kept = |line: usize, old_header: usize, header: usize| {
        super::show::kept_lines(&[(window, line)], (&old, old_header), (&new, header), sort)
    };
    // The header stays the header, as dired's revert keeps point there.
    assert_eq!(kept(0, 1, 1), vec![(window, 0)]);
    // A row keeps its name, found again; one whose name is gone keeps none.
    assert_eq!(kept(3, 1, 1), vec![(window, 4)]);
    assert_eq!(kept(4, 1, 1), vec![]);
    // A header that lost a note line keeps point on its last line; one that grew one, on the
    // line it was on.
    assert_eq!(kept(1, 2, 1), vec![(window, 0)]);
    assert_eq!(kept(0, 1, 2), vec![(window, 0)]);
}

/// The app's record of a listing of `/tmp/d` showing `names` under a one-line header.
fn shown_listing(names: &[&str]) -> super::Listing {
    let rows: Vec<Row> = (names.iter())
        .map(|name| Row {
            name: (*name).into(),
            enters: false,
            modified: None,
            len: 0,
            face: None,
            name_len: name.len(),
            target_len: None,
        })
        .collect();
    super::Listing {
        directory: PathBuf::from("/tmp/d"),
        options: crate::dired::Options::default(),
        generation: 0,
        rows: rows.into(),
        rows_of: PathBuf::from("/tmp/d"),
        header_lines: 1,
        icon_column: None,
        icons: true,
        point: None,
        line: None,
        stamp: None,
        seen: None,
        identity: None,
        real: None,
        whole: true,
        marked: std::sync::Arc::default(),
        flagged: std::sync::Arc::default(),
        remarks: Vec::new(),
        listed_after_editing: false,
    }
}

#[test]
fn w_on_the_header_copies_the_directory_as_dired_does() {
    let listing = shown_listing(&[".", "..", "a.md", "b.md"]);
    let copied = |lines: &[usize], absolute| super::names_to_copy(&listing, lines, absolute);
    // Ending in the platform's separator, and joined with it.
    let directory = format!("/tmp/d{}", std::path::MAIN_SEPARATOR);
    let a_md = Path::new("/tmp/d").join("a.md").display().to_string();
    assert_eq!(copied(&[0], false), Ok(directory.clone()));
    assert_eq!(copied(&[0], true), Ok(directory));
    assert_eq!(copied(&[3, 4], false), Ok("a.md b.md".to_owned()));
    assert_eq!(copied(&[3], true), Ok(a_md));
    // A row's name wins over the header among several cursors; `.` names nothing to copy.
    assert_eq!(copied(&[0, 3], false), Ok("a.md".to_owned()));
    assert_eq!(copied(&[1], false), Err("No file on this line"));
    let mut root = shown_listing(&[".", ".."]);
    root.directory = PathBuf::from("/");
    assert_eq!(super::names_to_copy(&root, &[0], false), Ok("/".to_owned()));
}

#[test]
fn the_header_names_no_row_for_ret_or_an_operation() {
    let listing = shown_listing(&[".", "..", "a.md"]);
    // `RET`, `o`, `C-o` and `W` find no row there, and say `No file on this line`.
    assert!(listing.row_at(0).is_none());
    assert_eq!(
        listing.row_at(3).map(|row| row.name.clone()),
        Some("a.md".into())
    );
    // `C`, `R` and `D` with nothing marked act on none, and say `No files specified`.
    let chosen = |lines: &[usize]| {
        super::ops::chosen_rows(&listing, super::ops::Chosen::MarkedOr(lines)).len()
    };
    assert_eq!(chosen(&[0]), 0);
    assert_eq!(chosen(&[1]), 0);
    assert_eq!(chosen(&[3]), 1);
}

/// A listing of a directory whose metadata says `now`, as the app asks for it and takes in the
/// lister's answers and the watcher's looks.
struct Listed {
    listing: super::Listing,
    now: Option<FileStamp>,
    asked: u64,
}

impl Listed {
    fn new(now: Option<FileStamp>) -> Self {
        let listing = shown_listing(&[".", ".."]);
        let mut listed = Self {
            listing,
            now,
            asked: 0,
        };
        listed.ask();
        assert_eq!(listed.answers(), 0);
        listed
    }

    /// As `list_again` asks.
    fn ask(&mut self) {
        self.asked += 1;
        self.listing.asked(self.asked);
    }

    /// The whole listing of the newest request comes, read with `stamp`: whether it is asked for
    /// again.
    fn answer(&mut self, stamp: Option<FileStamp>) -> bool {
        let again = super::show::whole_listing_in(&mut self.listing, None, stamp);
        if again {
            self.ask();
        }
        again
    }

    /// Answers until none asks again, and says how many did.
    fn answers(&mut self) -> usize {
        let again = (0..100).take_while(|_| self.answer(self.now)).count();
        assert!(again < 100, "its own answers ask for it without end");
        again
    }

    /// The watcher looks: whether it is asked for again.
    fn look(&mut self) -> bool {
        let again = self.listing.looked(self.now);
        if again {
            self.ask();
        }
        again
    }
}

/// What the metadata of a directory changed `at` seconds in says.
fn changed(at: u64) -> Option<FileStamp> {
    Some(FileStamp {
        modified: std::time::UNIX_EPOCH + std::time::Duration::from_secs(at),
        len: 64,
        mode: 0o755,
        identity: Some((1, 2)),
    })
}

/// Hidden, or shown between two of the watcher's looks: the last look is older than the change.
#[test]
fn a_directory_changed_since_the_last_look_is_listed_once_when_asked_for() {
    let mut listed = Listed::new(changed(1));
    assert!(!listed.look());
    for at in 2..5 {
        listed.now = changed(at);
        listed.ask();
        assert_eq!(listed.answers(), 0);
    }
    // Looked at again, as once a window shows it: nothing is new.
    assert!(!listed.look());
    // Gone, or no longer readable, and back.
    for now in [None, changed(9)] {
        listed.now = now;
        listed.ask();
        assert_eq!(listed.answers(), 0);
        assert!(!listed.look());
    }
}

#[test]
fn a_change_seen_while_a_listing_is_read_lists_it_once_more() {
    let mut listed = Listed::new(changed(1));
    listed.ask();
    listed.now = changed(2);
    assert!(listed.look(), "the one shown is old");
    // Read before the change, and looked at after it.
    listed.now = changed(3);
    assert!(!listed.look(), "one is on its way");
    assert!(listed.answer(changed(2)));
    assert_eq!(listed.answers(), 0);
    assert!(!listed.look());
}

#[test]
fn a_directory_that_changes_all_the_time_is_listed_once_a_look() {
    let mut listed = Listed::new(changed(0));
    let before = listed.asked;
    for look in 1..=20 {
        // Every answer finds it changed since the last.
        listed.now = changed(10 * look);
        listed.look();
        for answer in 1..=5 {
            if !listed.answer(changed(10 * look + answer)) {
                break;
            }
        }
    }
    assert_eq!(listed.asked - before, 20);
}
