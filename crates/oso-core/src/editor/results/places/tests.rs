//! Tests of the list of a language server's places (ADR 0368, "References").
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::buffer::{Baseline, BufferId, FileStamp, Mode};
use crate::display_map::TabWidth;
use crate::editor::edit_tests::edit;
use crate::editor::results::{ResultLine, ResultSource, ResultsHeading, ResultsPage};
use crate::editor::servers::{ListedAt, XrefRow, XrefRows};
use crate::load::decode_all;

const ROOT: &str = "/w/oso";

/// A buffer visiting `path`, which holds `text` and leads to `place`.
fn visiting(path: &str, place: &str, text: &str, inode: u64) -> Buffer {
    let mut buffer = Buffer::visiting(path.into());
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(place)]));
    buffer.set_baseline(Baseline {
        location: place.into(),
        file: Some(FileStamp {
            modified: std::time::SystemTime::UNIX_EPOCH,
            len: text.len() as u64,
            mode: 0o644,
            identity: Some((1, inode)),
        }),
    });
    buffer
}

fn row(path: &str, line: usize, at: ListedAt) -> XrefRow {
    XrefRow {
        shown: path.into(),
        path: path.into(),
        line,
        at,
        text: "text".into(),
    }
}

fn in_file(path: &str, line: usize) -> XrefRow {
    let column = VisitColumn::Utf16(2);
    row(path, line, ListedAt::File { column })
}

/// Opens the float of `kind` with `rows`.
fn floated(editor: &mut Editor, kind: XrefKind, rows: Vec<XrefRow>) {
    editor.open_xref_list(kind, 7, ROOT.into()).unwrap();
    editor.xref_listed(XrefRows::new(7, rows, false));
}

/// An editor on `a.rs`, its buffer's revision, and it.
fn on_a() -> (Editor, BufferId, u64) {
    let editor = Editor::with_buffer(visiting("/w/oso/a.rs", "/w/oso/a.rs", "one\ntwo\n", 1));
    let (id, revision) = (editor.window().buffer(), editor.current().1.revision());
    (editor, id, revision)
}

fn asked(editor: &mut Editor) -> ListedPlaces {
    editor.list_search_results().unwrap();
    let search = editor.take_results_searches().pop().unwrap();
    assert!(search.unsaved.is_empty() && search.file.is_none());
    search.places.unwrap()
}

/// The names of the files listed, and their lines.
fn lines(places: &ListedPlaces) -> Vec<(&str, Vec<usize>)> {
    (places.files.iter())
        .map(|file| (&*file.name, file.at.iter().map(|(line, _)| *line).collect()))
        .collect()
}

#[test]
fn the_places_the_input_leaves_are_listed_by_file_moved_with_their_buffers_edits() {
    let (mut editor, id, revision) = on_a();
    let open = |offset| ListedAt::Open {
        buffer: id,
        offset,
        revision,
    };
    let rows = vec![
        row("/w/oso/a.rs", 2, open(5)),
        in_file("/lib/std.rs", 9),
        in_file("/w/oso/src/b.rs", 3),
        in_file("/w/oso/src/b.rs", 1),
    ];
    editor.apply_edits(id, &[edit(0..0, "zero\n")]).unwrap();
    floated(&mut editor, XrefKind::References, rows);
    assert!(editor.lists_server_places());
    let places = asked(&mut editor);
    assert!(editor.prompt().is_none());
    let expected = [
        ("a.rs", vec![3]),
        ("/lib/std.rs", vec![9]),
        ("src/b.rs", vec![3, 1]),
    ];
    assert_eq!(lines(&places), expected);
    assert_eq!(places.files[0].at, [(3, VisitColumn::Utf8(1))]);
    let open = places.files[0].open.as_ref().unwrap();
    assert_eq!(open.text.to_string(), "zero\none\ntwo\n");
    assert!(matches!(open.source, ResultSource::Buffer(of, _) if of == id));
    let buffer = editor.current().1;
    assert_eq!(buffer.name(), "*references: oso*");
    assert_eq!(buffer.mode(), Mode::SearchResults);
    assert!(buffer.withheld_from_agents());

    // Only those the input leaves.
    floated(
        &mut editor,
        XrefKind::References,
        vec![in_file("/w/oso/src/b.rs", 3), in_file("/w/oso/c.rs", 1)],
    );
    let prompt = editor.prompt().unwrap().buffer();
    editor.apply_edits(prompt, &[edit(0..0, "c.rs")]).unwrap();
    assert_eq!(lines(&asked(&mut editor)), [("c.rs", vec![1])]);
}

#[test]
fn places_in_files_that_may_hold_secrets_are_counted_and_not_listed() {
    let (mut editor, _, _) = on_a();
    // Withheld by where its path leads.
    let held = editor.add_buffer(visiting("/w/oso/k", "/home/x/.ssh/id_rsa", "key\n", 9));
    let open = ListedAt::Open {
        buffer: held,
        offset: 0,
        revision: editor.buffer(held).unwrap().revision(),
    };
    let rows = vec![
        row("/w/oso/k", 1, open),
        in_file("/w/oso/.env", 1),
        in_file("/w/oso/b.rs", 1),
    ];
    floated(&mut editor, XrefKind::References, rows);
    let places = asked(&mut editor);
    assert_eq!(lines(&places), [("b.rs", vec![1])]);
    assert_eq!(places.left_out, 2);
    // Told by its device and inode under another name.
    assert!((places.withheld.iter()).any(|file| file.identity == Some((1, 9))));
}

#[test]
fn each_kind_has_its_list_and_a_runs_errors_have_none() {
    let (mut editor, _, _) = on_a();
    for (kind, name) in [
        (XrefKind::References, "*references: oso*"),
        (XrefKind::Definitions, "*definitions: oso*"),
        (XrefKind::Implementations, "*implementations: oso*"),
        (XrefKind::References, "*references: oso*"),
    ] {
        floated(&mut editor, kind, vec![in_file("/w/oso/b.rs", 1)]);
        asked(&mut editor);
        assert_eq!(editor.current().1.name(), name);
    }
    assert_eq!(editor.results.lists.len(), 3);
    floated(&mut editor, XrefKind::Run, vec![in_file("/w/oso/b.rs", 1)]);
    assert!(!editor.lists_server_places());
    assert!(editor.list_search_results().is_err());
    assert!(editor.prompt().is_some());
}

#[test]
fn a_list_with_no_places_yet_stays_a_prompt_and_g_says_how_to_ask_again() {
    let (mut editor, _, _) = on_a();
    (editor.open_xref_list(XrefKind::References, 7, ROOT.into())).unwrap();
    assert_eq!(
        editor.list_search_results(),
        Err("The places have not come yet")
    );
    editor.xref_listed(XrefRows::new(7, vec![in_file("/w/oso/b.rs", 1)], false));
    editor.list_search_results().unwrap();
    let search = editor.take_results_searches().pop().unwrap();
    let heading = ResultsHeading {
        input: None,
        project: &search.name,
        cut: false,
        places: Some((XrefKind::References, 1)),
    };
    let line = |path: &str| ResultLine::new(path.into(), 1, b"text", 0..0, false);
    let page = ResultsPage::new(
        &heading,
        vec![line("/lib/a.rs"), line("z.rs")],
        &search.query,
    );
    editor.results_found(search.buffer, search.generation, page);
    let text = editor.current().1.text().to_string();
    let title = "2 lines in 2 files with references in oso; 1 place left out: \
                 its file may hold secrets";
    assert_eq!(text.lines().next(), Some(title));
    // Those outside the root come last.
    assert!(text.find("z.rs") < text.find("/lib/a.rs"), "{text}");
    let again = editor.search_results_again();
    assert_eq!(again, Err("Ask the server again with M-? at the name"));
    assert!(editor.take_results_searches().is_empty());
}
