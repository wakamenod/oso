//! Tests of judging the files of a list's changes (ADR 0368). The whole way, with files and a
//! window, is an e2e flow's.
//!
//! Must not depend on: a window, threads or the file system.

use oso_core::buffer::{Baseline, FileStamp};
use oso_core::editor::{
    ListedAt, PlacesKind, ResultLine, ResultsHeading, ResultsPage, VisitColumn, XrefKind, XrefRow,
    XrefRows,
};
use oso_core::rope::Rope;

use super::job::question_of;
use super::saving::Said;
use super::*;

/// An editor with a buffer for each of `files`: its path, where that leads and its inode.
fn open(files: &[(&str, &str, u64)]) -> (Editor, Vec<BufferId>) {
    let mut editor = Editor::default();
    let ids = (files.iter())
        .map(|&(path, place, inode)| {
            let mut buffer = Buffer::visiting(PathBuf::from(path));
            buffer.apply_carried(
                oso_core::load::decode_all(b"text\n", oso_core::display_map::TabWidth::default()),
                oso_core::buffer::FileFacts::default(),
            );
            buffer.set_baseline(Baseline {
                location: PathBuf::from(place),
                file: Some(FileStamp {
                    modified: std::time::UNIX_EPOCH,
                    len: 5,
                    mode: 0,
                    identity: Some((1, inode)),
                }),
            });
            buffer.judge_secret(Some(&[PathBuf::from(place)]));
            editor.add_buffer(buffer)
        })
        .collect();
    (editor, ids)
}

#[test]
fn a_file_is_refused_by_its_path_before_it_is_opened() {
    let root = Path::new("/w/oso");
    let why = |path: &str| refused_by_path(root, Path::new(path));
    assert_eq!(why("/w/oso/src/a.rs"), None);
    assert_eq!(why("/w/oso/.github/a.yml"), None);
    for path in [
        "/w/other/a.rs",
        "/w/oso/../other/a.rs",
        "/w/oso/.git/config",
        "/w/oso/x/.git/hooks/a",
        "/w/oso/.env",
    ] {
        assert!(why(path).is_some(), "{path}");
    }
}

#[test]
fn a_link_leads_to_the_buffer_of_its_file_and_another_name_of_it_is_refused() {
    let (editor, ids) = open(&[
        ("/w/a.rs", "/w/a.rs", 1),
        ("/w/link.rs", "/w/a.rs", 1),
        ("/w/b.rs", "/w/b.rs", 2),
        ("/w/hard.rs", "/w/hard.rs", 2),
    ]);
    let judged = |at: usize, path: &str| judge(&editor, Path::new(path), (ids[at], true));
    assert_eq!(judged(1, "/w/link.rs"), Ok(ids[0]));
    assert_eq!(
        judged(3, "/w/hard.rs"),
        Err("its file is open under another name")
    );
    // One that was open already is taken as it is.
    assert_eq!(
        judge(&editor, Path::new("/w/hard.rs"), (ids[3], false)),
        Ok(ids[3])
    );
}

#[test]
fn a_question_comes_only_when_some_can_be_changed_and_some_cannot() {
    let (yes, no) = (ResultOutcome::Changed, ResultOutcome::Refused("why"));
    let asked = |outcomes: &[ResultOutcome]| {
        question_of(
            &outcomes.iter().copied().enumerate().collect::<Outcomes>(),
            false,
        )
    };
    assert_eq!(asked(&[yes, ResultOutcome::Done]), None);
    assert_eq!(asked(&[no, no]), None);
    assert_eq!(
        asked(&[yes, no, yes]).as_deref(),
        Some("2 of 3 lines can be changed, 1 cannot: apply the 2 lines?")
    );
    let back = question_of(&vec![(0, yes), (1, no)], true);
    assert_eq!(
        back.as_deref(),
        Some("1 of 2 lines can be taken back, 1 cannot: take the 1 line back?")
    );
}

#[test]
fn a_file_a_window_showed_is_the_persons_from_then_on() {
    let (mut editor, ids) = open(&[("/w/a.rs", "/w/a.rs", 1), ("/w/b.rs", "/w/b.rs", 2)]);
    let mut applying = Applying {
        running: None,
        begun: 0,
        unshown: ids.iter().copied().collect(),
    };
    assert!(!applying.forget_shown(&editor));
    editor.show(ids[0]);
    assert!(applying.forget_shown(&editor));
    // Hidden again, it stays the person's; the other is still the apply's.
    editor.show(ids[1]);
    editor.show(ids[0]);
    assert_eq!(applying.unshown, HashSet::from([ids[1]]));
}

#[test]
fn a_file_and_a_link_to_it_both_opened_are_one_target() {
    let (editor, ids) = open(&[("/w/a.rs", "/w/a.rs", 1), ("/w/link.rs", "/w/a.rs", 1)]);
    // Each is held by the other.
    let judged = |at: usize, path: &str| judge(&editor, Path::new(path), (ids[at], true));
    assert_eq!(judged(0, "/w/a.rs"), Ok(ids[1]));
    assert_eq!(judged(1, "/w/link.rs"), Ok(ids[0]));
    let target = |id: BufferId, file: usize| ResultsTarget {
        buffer: id,
        revision: 0,
        text: Rope::default(),
        stamp: None,
        files: vec![file],
    };
    let mut targets = Vec::new();
    group(&mut targets, target(ids[1], 0), "/w/a.rs".into());
    group(&mut targets, target(ids[0], 1), "/w/a.rs".into());
    group(&mut targets, target(ids[0], 2), "/w/b.rs".into());
    let found: Vec<_> = (targets.iter())
        .map(|(target, _)| (target.buffer, target.files.clone()))
        .collect();
    assert_eq!(found, [(ids[1], vec![0, 1]), (ids[0], vec![2])]);
}

#[test]
fn a_step_of_an_apply_that_was_stopped_is_not_the_next_ones() {
    let mut applying = Applying::default();
    assert!(!applying.takes(0));
    let (mut editor, _) = open(&[("/w/a.rs", "/w/a.rs", 1)]);
    applying.begun = 2;
    applying.running = Some(Running {
        job: Job::Apply(typed_in_a_list(&mut editor)),
        outcomes: Vec::new(),
        opened: Vec::new(),
        stage: Stage::Placing,
    });
    assert!(!applying.takes(1));
    assert!(applying.takes(2));
}

#[test]
fn an_apply_that_asks_or_saves_is_said_to_and_nothing_else_begins() {
    let (mut editor, _) = open(&[("/w/a.rs", "/w/a.rs", 1)]);
    let mut applying = Applying::default();
    assert_eq!(applying.busy(), None);
    let job = Job::Apply(typed_in_a_list(&mut editor));
    let question = editor.ask("Apply?", "search-results-apply-confirm");
    for (stage, why) in [
        (Stage::Placing, "being applied"),
        (
            Stage::Asking(question.unwrap(), Vec::new()),
            "answer it first",
        ),
        (Stage::Saving(Saving::default()), "still being saved"),
    ] {
        applying.running = Some(Running {
            job: job.clone(),
            outcomes: Vec::new(),
            opened: Vec::new(),
            stage,
        });
        assert!(
            applying.busy().is_some_and(|said| said.contains(why)),
            "{why}"
        );
    }
}

/// The changes of a list of one line of `/w/a.rs`, in which `x` was typed.
fn typed_in_a_list(editor: &mut Editor) -> ResultsApply {
    editor
        .open_project_search("/w".into(), "w", "project-search")
        .unwrap();
    typed_in_the_searchs_list(editor)
}

/// The changes of the list of the search whose prompt is open.
fn typed_in_the_searchs_list(editor: &mut Editor) -> ResultsApply {
    let prompt = editor.prompt().unwrap().buffer();
    let typed = |at: usize, text: &'static str| oso_core::buffer::Replacement {
        range: at..at,
        text,
    };
    editor.apply_edits(prompt, &[typed(0, "text")]).unwrap();
    editor.match_completion();
    editor.list_search_results().unwrap();
    let search = editor.take_results_searches().pop().unwrap();
    let heading = ResultsHeading {
        input: search.input.as_deref(),
        project: &search.name,
        cut: false,
        places: None,
    };
    let line = ResultLine::new("a.rs".into(), 1, b"text", 0..4, false);
    let page = ResultsPage::new(&heading, vec![line], &search.query);
    editor.results_found(search.buffer, search.generation, page);
    editor.edit_results().unwrap();
    let end = editor.current().1.text().to_string().rfind("text").unwrap();
    editor
        .apply_edits(search.buffer, &[typed(end, "x")])
        .unwrap();
    editor.results_to_apply().unwrap().unwrap()
}

#[test]
fn a_files_own_list_changes_its_buffer_wherever_it_is_or_what_is_at_its_place_still() {
    // Opened through a link to another directory.
    let (mut editor, ids) = open(&[("/w/a.rs", "/real/a.rs", 1)]);
    let target = |buffer| ResultsTarget {
        buffer,
        revision: 0,
        text: Rope::default(),
        stamp: None,
        files: vec![0],
    };
    let (listed, later) = (target(ids[0]), target(editor.window().buffer()));
    assert_ne!(listed.buffer, later.buffer);
    let project = typed_in_a_list(&mut editor);
    let why = |apply: &ResultsApply, target, place: &str| {
        refused_by_place(apply, None, (target, Path::new(place)))
    };
    assert_eq!(why(&project, &listed, "/real/a.rs"), Some(OUTSIDE));
    editor.show(ids[0]);
    editor.open_line_search("consult-line").unwrap();
    let own = typed_in_the_searchs_list(&mut editor);
    assert_eq!(why(&own, &listed, "/real/a.rs"), None);
    // Saved under another name since, it is the same buffer.
    assert_eq!(why(&own, &listed, "/else/b.rs"), None);
    // Closed and opened again, by its place.
    assert_eq!(why(&own, &later, "/real/a.rs"), None);
    assert_eq!(why(&own, &later, "/w/a.rs"), Some(MOVED));
}

#[test]
fn a_buffer_with_unsaved_changes_from_before_is_not_saved() {
    assert_eq!(left_unsaved(false), None);
    assert!(left_unsaved(true).is_some_and(|why| why.contains("unsaved changes before")));
}

#[test]
fn the_message_counts_apart_what_changed_what_read_so_already_and_what_was_refused() {
    use ResultOutcome::{Changed, Done, Refused};
    let said = |outcomes: &[ResultOutcome]| {
        saving::said(
            &outcomes.iter().copied().enumerate().collect::<Outcomes>(),
            &[],
            &Said::applied(false),
        )
    };
    assert_eq!(
        said(&[Done, Done, Done]),
        "Nothing changed; 3 read so already"
    );
    assert_eq!(said(&[Done]), "Nothing changed; 1 reads so already");
    assert_eq!(
        said(&[Done, Refused("why")]),
        "Nothing changed; 1 reads so already; 1 refused, as the list says"
    );
    assert_eq!(said(&[Changed]), "Changed 1 line in 0 files");
    let back = |outcomes: &[ResultOutcome]| {
        let outcomes: Outcomes = outcomes.iter().copied().enumerate().collect();
        saving::said(&outcomes, &[], &Said::TAKEN_BACK)
    };
    assert_eq!(back(&[Changed, Changed]), "Took back 2 lines in 0 files");
    assert_eq!(
        back(&[Refused("why")]),
        "Nothing taken back; 1 refused, as the list says"
    );
}

#[test]
fn a_servers_place_outside_its_root_is_refused_open_or_not_and_where_links_lead() {
    let (mut editor, ids) = open(&[("/lib/std.rs", "/lib/std.rs", 1)]);
    editor
        .open_xref_list(XrefKind::References, 1, "/w".into())
        .unwrap();
    let column = VisitColumn::Utf8(0);
    let row = XrefRow {
        shown: "/lib/std.rs".into(),
        path: "/lib/std.rs".into(),
        line: 1,
        at: ListedAt::File { column },
        text: "text".into(),
        said: None,
    };
    editor.xref_listed(XrefRows::new(1, vec![row], false));
    editor.list_search_results().unwrap();
    let search = editor.take_results_searches().pop().unwrap();
    let heading = ResultsHeading {
        input: None,
        project: "w",
        cut: false,
        places: Some((PlacesKind::Xrefs(XrefKind::References), 0)),
    };
    let line = ResultLine::new("/lib/std.rs".into(), 1, b"text", 0..0, false);
    let page = ResultsPage::new(&heading, vec![line], &search.query);
    editor.results_found(search.buffer, search.generation, page);
    // The list lets it be typed in: the host refuses it.
    editor.edit_results().unwrap();
    let end = editor.current().1.text().to_string().rfind("text").unwrap();
    let typed = oso_core::buffer::Replacement {
        range: end..end,
        text: "x",
    };
    editor.apply_edits(search.buffer, &[typed]).unwrap();
    let apply = editor.results_to_apply().unwrap().unwrap();
    assert!(apply.listed_file().is_none());
    let file = apply.files().pop().unwrap();
    assert_eq!(file.path, Path::new("/lib/std.rs"));
    // Before any buffer of it is looked for, and again by its place.
    assert_eq!(refused_by_path(apply.root(), &file.path), Some(OUTSIDE));
    let target = ResultsTarget {
        buffer: ids[0],
        revision: 0,
        text: Rope::default(),
        stamp: None,
        files: vec![0],
    };
    let why = |place: &str| refused_by_place(&apply, None, (&target, Path::new(place)));
    assert_eq!(why("/lib/std.rs"), Some(OUTSIDE));
    assert_eq!(why("/w/a.rs"), None);
}
