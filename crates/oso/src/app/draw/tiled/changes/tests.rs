//! Tests of what a git status draws over its blanks (ADR 0355): how long a bar's parts are, which
//! rows have one, and that a narrow window has none.
//!
//! Must not depend on: the window or the renderer; the cells are read.

use std::collections::HashMap;

use oso_core::buffer::Buffer;
use oso_core::editor::{CompletionPopupAnswer, CompletionPopupItem, Editor, GitShown};
use oso_core::frame::FrameSize;
use oso_core::selection::SelectionSet;
use oso_render::{Face, Icon};

use super::super::sprites;
use super::{BAR, GAP, LEAST, Statuses, WindowCells, fill, parts};
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;
use crate::vcs::layout::{File, Head, Section, View, lay_out};
use crate::vcs::status::Counts;

#[test]
fn a_bar_is_as_long_as_the_root_of_its_share_of_the_largest_change() {
    // The largest one takes all twelve cells, with the gap in them.
    assert_eq!(parts((500, 0), 500), Some([96, 0]));
    assert_eq!(parts((250, 250), 500), Some([48, 47]));
    // A quarter of the lines, half the length.
    assert_eq!(parts((0, 125), 500), Some([0, 48]));
    assert_eq!(parts((0, 0), 500), None);
}

#[test]
fn the_smallest_change_still_shows_both_of_its_parts() {
    assert_eq!(parts((1, 0), 1_000_000), Some([LEAST, 0]));
    assert_eq!(parts((1, 1), 1_000_000), Some([LEAST, LEAST]));
    let [added, removed] = parts((1, 9_999), 10_000).unwrap();
    assert_eq!((added, added + 1 + removed), (LEAST, 96));
    // Counts no repository has overflow nothing.
    assert!(parts((u64::MAX, u64::MAX), 1).is_some());
}

fn file(path: &str, counts: Option<Counts>) -> File {
    File {
        path: path.as_bytes().to_vec(),
        from: None,
        letters: [b'M', b' '],
        counts,
        whole_only: None,
        reads: true,
        deleted: false,
    }
}

/// A status in an editor `columns` wide, and what its window draws.
fn shown(columns: usize) -> (Editor, WindowCells) {
    let files = vec![
        file("a.rs", Some(Some((9, 0)))),
        file("b.png", Some(None)),
        file("c.rs", Some(Some((0, 0)))),
        file("d.rs", Some(Some((1, 3)))),
    ];
    shown_with(files, None, columns)
}

/// A status of `files` in an editor `columns` wide, laid out for lines of `laid_for` columns.
fn shown_with(files: Vec<File>, laid_for: Option<usize>, columns: usize) -> (Editor, WindowCells) {
    let (mut editor, project) = crate::commands::review::tests::in_project(false);
    editor.set_frame_size(FrameSize { rows: 20, columns });
    let buffer = editor.add_git_status(project, "*git: p*");
    let mut view = View::default();
    view.icons = Some(|_| (Icon::Rust, Face::IconOrange));
    view.columns = laid_for;
    let sections = vec![(Section::Unstaged, files)];
    let laid = lay_out(&Head::default(), &[], sections, &HashMap::new(), &view);
    let text = GitShown {
        highlights: laid.highlights,
        outline: laid.outline,
        line: 0,
        lines: Vec::new(),
    };
    editor.set_git_text(buffer, laid.text, text);
    editor.show(buffer);
    let statuses: Statuses = vec![(buffer, laid.built)];
    let mut cells = Vec::new();
    let (bands, terminals) = (SpaceBands::default(), Terminals::default());
    super::super::fill(&editor, (&bands, &terminals), &mut cells);
    fill(&editor, (&statuses, false), &mut cells);
    let first = cells.swap_remove(0);
    (editor, first)
}

#[test]
fn each_counted_change_has_its_bar_past_the_numbers_on_its_own_row() {
    let (editor, cells) = shown(60);
    let window = editor.window().id();
    let area = editor.regions(window).unwrap().text;
    let built = cells.status.built.as_deref().unwrap();
    let column = area.column + built.numbers.unwrap().end() + GAP;
    // The head, a blank, the heading, then the files: `a.rs`, and `d.rs` three rows on. The
    // binary file and the one with no line changed have none.
    let at: Vec<_> = (cells.status.bars.iter())
        .map(|(cells, _)| (cells.row - area.row, cells.column, cells.columns))
        .collect();
    assert_eq!(at, [(3, column, BAR), (6, column, BAR)]);
    let sprites = sprites(false, &cells);
    assert_eq!(sprites.icons.len(), 6, "the branch, the heading, the files");
    assert_eq!(sprites.changes.len(), 2);
}

#[test]
fn a_window_too_narrow_for_a_whole_bar_has_none_and_keeps_its_icons() {
    let (_, cells) = shown(26);
    assert!(cells.status.bars.is_empty());
    assert_eq!(sprites(false, &cells).icons.len(), 6);
}

#[test]
fn a_file_too_long_for_the_column_has_no_bar_and_the_others_keep_theirs() {
    let files = || {
        vec![
            file("a.rs", Some(Some((9, 0)))),
            file(&"long/".repeat(6), Some(Some((5, 5)))),
            file("d.rs", Some(Some((1, 3)))),
        ]
    };
    let rows = |laid_for| {
        let (editor, cells) = shown_with(files(), laid_for, 70);
        let area = editor.regions(editor.window().id()).unwrap().text;
        let rows = cells
            .status
            .bars
            .iter()
            .map(|(cells, _)| cells.row - area.row);
        rows.collect::<Vec<_>>()
    };
    assert_eq!(rows(None), [3, 4, 5]);
    // As a narrower window beside this one has it laid out.
    assert_eq!(rows(Some(36)), [3, 5]);
}

#[test]
fn marks_as_text_draw_neither() {
    let (_, cells) = shown(60);
    let sprites = sprites(true, &cells);
    assert!(sprites.icons.is_empty() && sprites.changes.is_empty());
}

/// ADR 0379: agents see no stops, so a frame drawn for one has none.
#[test]
fn the_stops_of_a_call_are_framed_for_the_person_and_not_for_an_agent() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t.cpp", "ad"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(2);
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items: vec![CompletionPopupItem {
            label: "add".into(),
            annotation: "".into(),
            filter: None,
            text: "add(a, b)".into(),
            stops: [4..5, 7..8, 9..9].map(|stop| Vec::from([stop])).into(),
            choices: Box::default(),
            kind: Default::default(),
            as_is: true,
            own: false,
            range: None,
            extra: Vec::new(),
        }],
    };
    editor.open_completion_popup(answer).unwrap();
    editor.completion_popup_insert().unwrap();
    let (bands, terminals) = (SpaceBands::default(), Terminals::default());
    let mut cells = Vec::new();
    for (for_agent, columns) in [(false, &[1][..]), (true, &[]), (false, &[1])] {
        super::super::fill(&editor, (&bands, &terminals), &mut cells);
        fill(&editor, (&Statuses::default(), for_agent), &mut cells);
        for as_text in [false, true] {
            let stops = sprites(as_text, &cells[0]).stops.iter();
            let shown: Vec<usize> = stops.map(|stop| stop.columns).collect();
            assert_eq!(shown, columns, "for an agent: {for_agent}");
        }
    }
}
