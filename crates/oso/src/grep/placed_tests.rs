//! Tests of the lines taken by their places (ADR 0368, step 6).
//!
//! Must not depend on: `app`, winit or the GPU.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use oso_core::buffer::{Baseline, Buffer};
use oso_core::diagnostic::Severity;
use oso_core::editor::{
    Editor, LineHasher, ListedAt, Neighbours, ProjectSearchRequest, XrefKind, XrefRow, XrefRows,
};
use oso_core::project::{BLOCK, LineQuery};

use super::*;
use crate::grep::Grep;
use crate::grep::tests::{Scratch, leads};

/// The lines of `text` at `places`, and whether the search says that it left some out.
fn taken(text: &[u8], places: &[PlaceAt], hasher: &LineHasher) -> (Vec<ResultLine>, bool) {
    let request = ProjectSearchRequest {
        generation: 1,
        root: PathBuf::new(),
        query: Arc::new(LineQuery::parse("")),
        live: Arc::new(AtomicU64::new(1)),
        narrow: None,
    };
    let whole = Whole::alone(hasher.clone(), |_| Err(io::Error::other("no file here")));
    let search = Search::whole(request, whole);
    let (lines, _) = Searcher::default().run_places(
        &search,
        (Arc::from("a.rs"), ResultSource::Unknown),
        places.to_vec(),
        (&mut &text[..], text.len() as u64),
    );
    (lines, search.incomplete.load(Ordering::Relaxed))
}

#[test]
fn a_column_leads_to_its_byte_as_its_giver_counts() {
    let line = "é𝕏z".as_bytes();
    for (column, at) in [
        (VisitColumn::Chars(1), 2),
        (VisitColumn::Chars(2), 6),
        (VisitColumn::Utf8(2), 2),
        (VisitColumn::Utf8(6), 6),
        (VisitColumn::Utf16(1), 2),
        (VisitColumn::Utf16(3), 6),
        // Within a character, and past the end.
        (VisitColumn::Utf8(4), 2),
        (VisitColumn::Utf16(2), 2),
        (VisitColumn::Chars(9), 7),
    ] {
        assert_eq!(byte_at(2, line, column), at, "{column:?}");
    }
    assert_eq!(
        byte_at(1, "\u{feff}ab".as_bytes(), VisitColumn::Utf16(1)),
        4
    );
    assert_eq!(byte_at(2, b"\xff\xffa", VisitColumn::Chars(2)), 2);
}

#[test]
fn the_places_are_looked_for_in_order_and_end() {
    let chars = VisitColumn::Chars;
    let mut places = Places::new(vec![(4, chars(1)), (2, chars(3)), (2, chars(1))]);
    assert_eq!(places.look(1, b"abcd"), Wanted::No);
    assert_eq!(places.look(2, b"abcd"), Wanted::At(1..1));
    // The empty third line did not come.
    assert_eq!(places.look(4, b"abcd"), Wanted::At(1..1));
    assert_eq!(places.look(5, b"abcd"), Wanted::Over);
    // One on an empty line is passed.
    let mut places = Places::new(vec![(2, chars(0))]);
    assert_eq!(places.look(3, b"abcd"), Wanted::Over);
}

#[test]
fn only_the_lines_at_the_places_are_taken_whole_with_those_around_them() {
    let hasher = LineHasher::default();
    let text = b"one\n  two two\n\nfour\nfive\n";
    let chars = VisitColumn::Chars;
    let places = [(4, chars(0)), (2, chars(6)), (2, chars(2)), (99, chars(0))];
    let (lines, incomplete) = taken(text, &places, &hasher);
    assert!(!incomplete);
    let near: Vec<Neighbours> = lines.iter().map(ResultLine::neighbours).collect();
    let around = |before: &[u8], after: &[u8]| Neighbours {
        before: Some(hasher.of(before)),
        after: Some(hasher.of(after)),
    };
    assert_eq!(near, [around(b"one", b""), around(b"", b"five")]);
    let kept: Vec<usize> = lines.iter().map(ResultLine::cost).collect();
    assert_eq!(kept, ["  two two".len(), "four".len()]);
}

#[test]
fn a_place_at_a_blocks_end_has_the_line_after_it() {
    let hasher = LineHasher::default();
    let text = "0123456\n".repeat(BLOCK / 4);
    let last = BLOCK / 8;
    for line in [last - 1, last, last + 1] {
        let (lines, _) = taken(text.as_bytes(), &[(line, VisitColumn::Utf8(1))], &hasher);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].neighbours().after.is_some(), "{line}");
    }
}

/// The list of `rows`, each a path and a line, of a server at `root`, as the host fills it.
fn listed(editor: Editor, root: &Path, rows: &[(PathBuf, usize)]) -> String {
    listed_as(editor, root, rows, XrefKind::References)
}

/// The same of `kind`: a run says `it broke N` of each place, on line `N`.
fn listed_as(mut editor: Editor, root: &Path, rows: &[(PathBuf, usize)], kind: XrefKind) -> String {
    let said = (kind == XrefKind::Run).then_some(Severity::Error);
    let rows = (rows.iter())
        .map(|(path, line)| XrefRow {
            shown: "shown".into(),
            path: path.clone(),
            line: *line,
            at: ListedAt::File {
                column: VisitColumn::Utf16(0),
            },
            text: if said.is_some() {
                format!("it broke {line}").into()
            } else {
                "cut".into()
            },
            said,
        })
        .collect();
    editor.open_xref_list(kind, 1, root.to_path_buf()).unwrap();
    editor.xref_listed(XrefRows::new(1, rows, false));
    editor.list_search_results().unwrap();
    let search = editor.take_results_searches().pop().unwrap();
    let (send, found) = mpsc::channel();
    let send = Mutex::new(send);
    let grep = Grep::new(None, leads, |_| true).with_results(
        |_| Err(io::Error::other("no stamp")),
        move |found| send.lock().unwrap().send(found).is_ok(),
    );
    grep.list(search);
    let found = found.recv_timeout(Duration::from_secs(30)).unwrap();
    let buffer = found.buffer;
    editor.results_found(buffer, found.generation, found.page);
    editor.buffer(buffer).unwrap().text().to_string()
}

#[test]
fn a_servers_places_are_read_whole_also_outside_the_root_and_never_from_a_secret_file() {
    let scratch = Scratch::new("placed");
    let long = format!("    let {} = 1;", "x".repeat(600));
    scratch.file("proj/a.rs", format!("one\n{long}\nthree\n"));
    scratch.file("proj/.env", "KEY=1\n");
    scratch.file("proj/held.rs", "secret here\n");
    scratch.file("lib/std.rs", "pub fn it() {}\n");
    let root = scratch.0.join("proj");
    let outside = scratch.0.join("lib/std.rs");
    // Another path to the file is open in a buffer that withholds it.
    let mut held = Buffer::visiting("/w/key".into());
    held.judge_secret(None);
    held.set_baseline(Baseline {
        location: root.join("held.rs"),
        file: None,
    });
    let withholds = held.verdict().is_withheld();
    assert!(withholds, "a buffer with no place known is withheld");
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.add_buffer(held);
    let rows = [
        (root.join("a.rs"), 2),
        (root.join(".env"), 1),
        (root.join("held.rs"), 1),
        (outside.clone(), 1),
        (root.join("gone.rs"), 1),
    ];
    let page = listed(editor, &root, &rows);
    let title = page.lines().next().unwrap();
    assert_eq!(
        title,
        "2 lines in 2 files with references in proj; 2 places left out: their files may hold \
         secrets; not every place could be read"
    );
    assert!(page.contains(&long), "{page}");
    assert!(page.contains(outside.to_str().unwrap()), "{page}");
    assert!(page.contains("pub fn it() {}"), "{page}");
    assert!(
        !page.contains("KEY") && !page.contains("secret here"),
        "{page}"
    );
}

#[test]
fn what_a_run_says_is_under_its_lines_an_empty_one_or_one_past_the_end_too() {
    let scratch = Scratch::new("placed-said");
    scratch.file("proj/a.rs", "one\n\nthree\nfour\n");
    scratch.file("proj/.env", "KEY=1\n");
    let root = scratch.0.join("proj");
    let rows: Vec<(PathBuf, usize)> = [
        ("a.rs", 2),
        ("a.rs", 3),
        ("a.rs", 3),
        ("a.rs", 9),
        (".env", 1),
    ]
    .map(|(name, line)| (root.join(name), line))
    .to_vec();
    let editor = || Editor::with_buffer(Buffer::from_text("t", ""));
    let page = listed_as(editor(), &root, &rows, XrefKind::Run);
    assert_eq!(
        page,
        "3 lines in 1 file with errors in proj; 1 place left out: its file may hold secrets\n\n\
         a.rs\n    2  \n       it broke 2\n    3  three\n       it broke 3\n    9  \n       \
         it broke 9"
    );
    // With no more places after it, the reading stops, and an empty line is still told.
    let page = listed_as(editor(), &root, &rows[..1], XrefKind::Run);
    assert!(page.ends_with("a.rs\n    2  \n       it broke 2"), "{page}");
    // Past a NUL nothing is known of a line.
    scratch.file("proj/b", "one\0\ntwo\n");
    let page = listed_as(editor(), &root, &[(root.join("b"), 2)], XrefKind::Run);
    assert!(
        page.starts_with("No lines with errors in proj; not every place"),
        "{page}"
    );
}
