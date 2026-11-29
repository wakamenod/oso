//! The tests of the open reviews: adding and closing one, putting in its text with the cursors
//! carried and waiting under a prompt, what a text or paint leaves for the host to free, the
//! backgrounds of the rows in view, the files marked behind, and the menu's counts by opening.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files.

use std::sync::Arc;

use super::{Count, Editor, ReviewCells, ReviewLeftover, ReviewRequest, ScopeKind};
use crate::buffer::Mode;
use crate::display_map::TabWidth;
use crate::frame::FrameSize;
use crate::load::decode_all;
use crate::project::ProjectId;
use crate::review::{RowKind, Rows, Section, Side};
use crate::selection::SelectionSet;
use crate::syntax::Highlights;
use crate::window::Screen;

/// A review text of `files`, each a path and its added lines, as its header, a hunk's header
/// and the lines, with its rows.
fn review_text(files: &[(&str, usize)]) -> (String, Rows) {
    let mut text = String::new();
    let mut sections = Vec::new();
    for &(path, added) in files {
        text.push_str(&format!("modified  {path}\n@@ -1,0 +1,{added} @@\n"));
        for line in 0..added {
            text.push_str(&format!("+line {line}\n"));
        }
        let mut section = Section::new(path.as_bytes().into());
        section.push(RowKind::File, 1);
        section.push(RowKind::Hunk { hunk: 0 }, 1);
        section.push(
            RowKind::Lines {
                hunk: 0,
                side: Side::New,
                first: 1,
                paired: false,
            },
            added,
        );
        sections.push(Arc::new(section));
    }
    (text, Rows::new(sections))
}

fn put_in(editor: &mut Editor, id: super::ReviewId, files: &[(&str, usize)]) -> ReviewLeftover {
    let buffer = editor.review_buffer(id).unwrap();
    let (text, rows) = review_text(files);
    let old = editor.buffer(buffer).unwrap().text().clone();
    let reloaded = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&old);
    editor.set_review_text(
        id,
        reloaded,
        rows,
        Highlights::new(text.len()),
        &|_, _, number| Some(number),
    )
}

fn editor_with_review() -> (Editor, super::ReviewId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 40,
    });
    let (id, buffer) = editor.add_review(ProjectId(0), "*review: uncommitted p*".into());
    editor.show(buffer);
    (editor, id)
}

#[test]
fn a_review_has_a_read_only_buffer_of_its_own_until_it_closes() {
    let (mut editor, id) = editor_with_review();
    let buffer = editor.review_buffer(id).unwrap();
    let shown = editor.buffer(buffer).unwrap();
    assert!(shown.is_internal());
    assert!(shown.read_only().is_some());
    assert_eq!(shown.mode(), Mode::Review);
    assert!(!shown.wraps(), "a review truncates its lines (Q10)");
    assert_eq!(editor.review_of(buffer), Some(id));
    assert_eq!(editor.reviews().collect::<Vec<_>>(), [(id, ProjectId(0))]);
    assert!(editor.buffers().all(|(other, _)| other != buffer));
    let (second, _) = editor.add_review(ProjectId(0), "*review: staged p*".into());
    assert_ne!(second, id);

    editor.remove_review(id);
    assert!(editor.buffer(buffer).is_none());
    assert_ne!(editor.window().buffer(), buffer);
    assert!(editor.review(id).is_none());
    assert_eq!(editor.take_review_requests(), [ReviewRequest::Close(id)]);
    assert!(editor.take_review_requests().is_empty());
}

#[test]
fn a_closed_reviews_model_goes_to_the_host_once_and_its_kept_mark_with_it() {
    let (mut editor, id) = editor_with_review();
    assert!(!editor.review_kept(id), "kept only once the host says so");
    editor.set_review_kept(id, true);
    assert!(editor.review_kept(id));
    editor.remove_review(id);
    assert!(!editor.review_kept(id));
    assert!(editor.take_closed_review(id).is_some());
    assert!(editor.take_closed_review(id).is_none());
}

#[test]
fn a_new_text_carries_the_cursor_through_what_changed() {
    let (mut editor, id) = editor_with_review();
    let _ = put_in(&mut editor, id, &[("a.rs", 3), ("b.rs", 3)]);
    let buffer = editor.review_buffer(id).unwrap();
    let text = editor.buffer(buffer).unwrap().text().clone();
    // On b.rs's second added line.
    let cursor = text.line_start(8);
    editor.current_mut().0.selections = SelectionSet::new(cursor);
    assert_eq!(editor.review_rows(id).unwrap().at(8).unwrap().path, b"b.rs");

    // a.rs gains two lines above it.
    let _ = put_in(&mut editor, id, &[("a.rs", 5), ("b.rs", 3)]);
    let text = editor.buffer(buffer).unwrap().text().clone();
    let moved = editor.window().selections.primary().cursor;
    assert_eq!(moved, text.line_start(10));
    let row = editor.review_rows(id).unwrap().at(10).unwrap();
    assert_eq!((row.path, row.line()), (&b"b.rs"[..], Some((Side::New, 2))));
    assert!(
        !editor.buffer(buffer).unwrap().is_modified(),
        "no edit of the person's"
    );
}

#[test]
fn what_a_text_or_paint_replaces_comes_back_to_be_freed() {
    let (mut editor, id) = editor_with_review();
    // The first text replaces the empty rows; there were no highlights yet.
    assert_eq!(
        put_in(&mut editor, id, &[("a.rs", 3)]).holds(),
        (true, false, false)
    );
    assert_eq!(
        put_in(&mut editor, id, &[("a.rs", 4)]).holds(),
        (true, true, false)
    );
    // The same text: only the rows and highlights go in, and the text built again comes back.
    assert_eq!(
        put_in(&mut editor, id, &[("a.rs", 4)]).holds(),
        (true, true, true)
    );

    let (text, rows) = review_text(&[("a.rs", 4)]);
    let painted = editor.set_review_paint(id, rows, Highlights::new(text.len()));
    assert_eq!(painted.unwrap().holds(), (true, true, false));
    // Rows that do not cover the text change nothing and come back.
    let (_, short) = review_text(&[("a.rs", 1)]);
    let refused = editor.set_review_paint(id, short, Highlights::new(text.len()));
    assert_eq!(refused.unwrap_err().holds(), (true, true, false));
    assert_eq!(editor.review_rows(id).unwrap().lines(), 6);
    // A closed review takes nothing.
    editor.remove_review(id);
    assert_eq!(put_in_closed(&mut editor, id).holds(), (true, true, true));
}

/// Puts a text in the review `id`, which has closed.
fn put_in_closed(editor: &mut Editor, id: super::ReviewId) -> ReviewLeftover {
    let (text, rows) = review_text(&[("a.rs", 1)]);
    let reloaded =
        decode_all(text.as_bytes(), TabWidth::default()).compared_with(&crate::rope::Rope::new());
    editor.set_review_text(
        id,
        reloaded,
        rows,
        Highlights::new(text.len()),
        &|_, _, number| Some(number),
    )
}

#[test]
fn every_scope_has_a_place_of_its_own_in_the_menus_counts() {
    use ScopeKind::*;
    let all = [
        Session,
        Uncommitted,
        Unstaged,
        Staged,
        Branch,
        Commit,
        Range,
        PullRequest,
    ];
    assert_eq!(all.len(), ScopeKind::COUNT);
    let mut places: Vec<usize> = all.iter().map(|scope| scope.index()).collect();
    places.sort_unstable();
    assert_eq!(places, (0..ScopeKind::COUNT).collect::<Vec<_>>());
}

#[test]
fn a_new_text_waits_while_a_prompt_is_open() {
    let (mut editor, _) = editor_with_review();
    assert!(!editor.review_waits());
    let kind = crate::minibuffer::Kind::Number { history: None };
    editor.open_prompt("Go to line: ", kind).unwrap();
    assert!(editor.review_waits());
}

#[test]
fn a_file_is_marked_behind_per_review_until_cleared_or_the_review_closes() {
    let (mut editor, id) = editor_with_review();
    let (other, _) = editor.add_review(ProjectId(0), "*review: staged p*".into());
    assert!(!editor.review_file_behind(id, b"a.rs"));
    editor.set_review_file_behind(id, b"a.rs", true);
    editor.set_review_file_behind(id, b"a.rs", true);
    assert!(editor.review_file_behind(id, b"a.rs"));
    assert!(!editor.review_file_behind(id, b"b.rs"), "per file");
    assert!(!editor.review_file_behind(other, b"a.rs"), "per review");
    editor.set_review_file_behind(id, b"a.rs", false);
    assert!(!editor.review_file_behind(id, b"a.rs"));
    editor.set_review_file_behind(id, b"b.rs", true);
    editor.remove_review(id);
    assert!(!editor.review_file_behind(id, b"b.rs"), "forgotten with it");
    // A review not open marks nothing.
    editor.set_review_file_behind(id, b"b.rs", true);
    assert!(!editor.review_file_behind(id, b"b.rs"));
}

#[test]
fn only_the_rows_in_view_take_backgrounds() {
    let (mut editor, id) = editor_with_review();
    let _ = put_in(&mut editor, id, &[("a.rs", 40)]);
    let window = editor.window().id();
    let mut screen = Screen::default();
    editor.screen_of(window, &mut screen);
    let mut cells = ReviewCells::default();
    editor.review_cells(window, &screen, &mut cells);
    let text = editor.tiled_regions().text;
    assert_eq!(
        cells.headers.len(),
        1,
        "the file's and the hunk's headers join"
    );
    assert_eq!(cells.headers[0].rows, 2);
    assert_eq!(cells.added.len(), 1);
    assert_eq!(cells.added[0].rows, text.rows - 2);
    assert!(cells.removed.is_empty());

    // Another buffer shows none.
    let scratch = editor.add_buffer(crate::buffer::Buffer::new("other"));
    editor.show(scratch);
    editor.screen_of(window, &mut screen);
    editor.review_cells(window, &screen, &mut cells);
    assert_eq!(cells, ReviewCells::default());
}

#[test]
fn the_menu_keeps_only_its_latest_openings_counts() {
    let mut editor = Editor::default();
    let project = ProjectId(1);
    assert!(editor.scope_menu(project).is_none());
    let first = editor.start_scope_counts(project, &[ScopeKind::Uncommitted, ScopeKind::Staged]);
    let menu = editor.scope_menu(project).unwrap();
    assert_eq!(menu.count(ScopeKind::Uncommitted), Some(Count::Running));
    assert_eq!(menu.count(ScopeKind::Session), None);
    assert!(editor.set_scope_count(project, first, ScopeKind::Staged, Count::Files(3)));

    let second = editor.start_scope_counts(project, &[ScopeKind::Staged]);
    assert_ne!(first, second);
    assert!(!editor.set_scope_count(project, first, ScopeKind::Staged, Count::Files(9)));
    editor.set_branch_base(project, first, Some("origin/main".into()));
    let menu = editor.scope_menu(project).unwrap();
    assert_eq!(menu.count(ScopeKind::Staged), Some(Count::Running));
    assert_eq!(menu.count(ScopeKind::Uncommitted), None);
    assert_eq!(menu.base(), None);
    assert_eq!(menu.generation(), second);

    editor.set_branch_base(project, second, Some("origin/main".into()));
    editor.set_last_scope(project, ScopeKind::Branch);
    editor.set_baseline_taken(project, Some(60));
    let menu = editor.scope_menu(project).unwrap();
    assert_eq!(menu.base(), Some("origin/main"));
    assert_eq!(menu.last(), Some(ScopeKind::Branch));
    // A new opening forgets the base, as the branch may have changed since.
    let third = editor.start_scope_counts(project, &[ScopeKind::Branch]);
    let menu = editor.scope_menu(project).unwrap();
    assert_eq!(menu.base(), None);
    assert_eq!(menu.last(), Some(ScopeKind::Branch));
    assert_eq!(menu.generation(), third);
    let menu = editor.scope_menu(project).unwrap();
    assert_eq!(menu.baseline_taken(), Some(60));
}

#[test]
fn a_new_text_keeps_each_cursor_and_top_on_its_line_by_the_hosts_map() {
    let (mut editor, id) = editor_with_review();
    let _ = put_in(&mut editor, id, &[("a.rs", 3), ("b.rs", 2)]);
    // On `+line 1` of a.rs, its new line 2, the window's top on a.rs's hunk header.
    let buffer = editor.review_buffer(id).unwrap();
    let at = editor.buffer(buffer).unwrap().text().line_start(3);
    editor.current_mut().0.selections = SelectionSet::new(at);
    // The agent put a line in above it: a.rs has one more, and line 2 is line 3 now.
    let (text, rows) = review_text(&[("a.rs", 4), ("b.rs", 2)]);
    let old = editor.buffer(buffer).unwrap().text().clone();
    let reloaded = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&old);
    let moved =
        |path: &[u8], _, number: u32| Some(if path == b"a.rs" { number + 1 } else { number });
    let _ = editor.set_review_text(id, reloaded, rows, Highlights::new(text.len()), &moved);
    let (window, shown) = editor.current();
    let line = shown
        .text()
        .offset_to_point(window.selections.primary().cursor)
        .row;
    assert_eq!(line, 4, "on a.rs's new line 3");
    // A line that went with nothing near stays where the text change carried it.
    let (text, rows) = review_text(&[("a.rs", 1), ("b.rs", 2)]);
    let old = editor.buffer(buffer).unwrap().text().clone();
    let reloaded = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&old);
    let _ = editor.set_review_text(
        id,
        reloaded,
        rows,
        Highlights::new(text.len()),
        &|_, _, _| None,
    );
    let (window, shown) = editor.current();
    let line = shown
        .text()
        .offset_to_point(window.selections.primary().cursor)
        .row;
    assert!(line <= shown.text().max_point().row);
}

#[test]
fn cursors_inside_the_span_a_new_text_changes_each_keep_their_own_line() {
    let (mut editor, id) = editor_with_review();
    let _ = put_in(&mut editor, id, &[("a.rs", 3)]);
    let buffer = editor.review_buffer(id).unwrap();
    // On `+line 1` and `+line 2`, a.rs's new lines 2 and 3, the second primary.
    let text = editor.buffer(buffer).unwrap().text().clone();
    let set = SelectionSet::from_parts(
        vec![
            crate::selection::Selection::at(text.line_start(3)),
            crate::selection::Selection::at(text.line_start(4)),
        ],
        1,
    )
    .unwrap();
    editor.current_mut().0.selections = set;
    // Every line of a.rs is rewritten, one more put in above: the text change meets both
    // cursors at one edge, but each follows its line by the host's map.
    let (text, rows) = review_text(&[("a.rs", 4)]);
    let text = text.replace("+line", "+LINE");
    let old = editor.buffer(buffer).unwrap().text().clone();
    let reloaded = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&old);
    let moved = |_: &[u8], _, number: u32| Some(number + 1);
    let _ = editor.set_review_text(id, reloaded, rows, Highlights::new(text.len()), &moved);
    let (window, shown) = editor.current();
    let lines: Vec<usize> = (window.selections.iter())
        .map(|it| shown.text().offset_to_point(it.cursor).row)
        .collect();
    assert_eq!(lines, [4, 5]);
    let primary = window.selections.primary().cursor;
    assert_eq!(shown.text().offset_to_point(primary).row, 5);
}

#[test]
fn the_modeline_says_how_far_a_reading_is_apart_from_the_encoding() {
    let (mut editor, id) = editor_with_review();
    let _ = put_in(&mut editor, id, &[("a.rs", 1)]);
    editor.set_review_reading(id, Some((1, 3)));
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    // Each field after the state after a gap: once "LF0 of 4 hunks decided" ran together.
    let at = status
        .state
        .find("reading 1/3")
        .expect("the reading is said");
    assert!(status.state[..at].ends_with("  "), "{:?}", status.state);
    assert!(!status.state[..at - 2].ends_with(' '), "{:?}", status.state);
    // The hunk the person is on comes after it (ADR 0201).
    assert!(
        status.state.ends_with("reading 1/3  diff 1 of 1"),
        "{:?}",
        status.state
    );
}

#[test]
fn a_side_built_off_the_ui_thread_replaces_an_internal_buffer_s_whole_text_alone() {
    let mut editor = Editor::default();
    let id = editor.add_internal_buffer("*old: a.rs \u{b7} uncommitted*", Mode::Fundamental);
    editor.set_internal_text(id, "before\nmore\n");
    let window = editor.window().id();
    editor.show_in(window, id);
    let at_end = editor.current().1.text().len();
    editor.restore_positions(SelectionSet::new(at_end), Default::default());
    // Compared with no text, as the review's thread builds a side: the whole text goes.
    let side = decode_all(b"one\n\xff two\nthree\n", TabWidth::default())
        .compared_with(&crate::rope::Rope::new());
    let left = editor.set_internal_reloaded(id, side);
    // The highlights a buffer not of generated text does not take.
    assert_eq!(left.holds(), (false, true, false));
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.text().to_string(), "one\n\u{fffd} two\nthree\n");
    assert!(
        !buffer.invalid_bytes().is_empty(),
        "the invalid byte is kept"
    );
    assert!(!buffer.is_modified());
    assert!(buffer.read_only().is_some());
    let cursor = editor.current().0.selections.primary().cursor;
    assert!(cursor <= editor.current().1.text().len());
    // A buffer of the person's takes nothing: the text comes back.
    let file = editor.add_buffer(crate::buffer::Buffer::new("notes"));
    let side = decode_all(b"x\n", TabWidth::default()).compared_with(&crate::rope::Rope::new());
    let left = editor.set_internal_reloaded(file, side);
    assert_eq!(left.holds(), (false, false, true));
    assert_eq!(editor.buffer(file).unwrap().text().to_string(), "");
    // Nor do `*Messages*` and a review's buffer, whose rows say what each line is.
    let messages = editor.buffer_named("*Messages*").unwrap();
    let side = decode_all(b"x\n", TabWidth::default()).compared_with(&crate::rope::Rope::new());
    assert_eq!(
        editor.set_internal_reloaded(messages, side).holds(),
        (false, false, true)
    );
    let (_, review) = editor.add_review(ProjectId(0), "*review*".into());
    let side = decode_all(b"x\n", TabWidth::default()).compared_with(&crate::rope::Rope::new());
    assert_eq!(
        editor.set_internal_reloaded(review, side).holds(),
        (false, false, true)
    );
}
