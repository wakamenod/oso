//! Tests of what the editor keeps of runs (ADR 0361).
//!
//! Must not depend on: the host's threads, files or processes.

use std::path::Path;

use super::*;
use crate::buffer::Buffer;
use crate::editor::KillRefused;
use crate::frame::FrameSize;
use crate::project::{Found, RootIdentity};

fn place(range: Range<usize>, severity: RunSeverity) -> RunPlace {
    RunPlace {
        range: Some(range),
        severity,
        path: "a.rs".into(),
        directory: None,
        trace: None,
        line: 1,
        column: None,
    }
}

/// `text` with a place at each `a.rs:N`, a warning's where `warning` follows it.
fn wrote(text: &str) -> RunText {
    let places = (text.match_indices("a.rs:"))
        .map(|(at, _)| {
            let bad = if text[at..].starts_with("a.rs:1 warning") {
                RunSeverity::Warning
            } else {
                RunSeverity::Error
            };
            place(at..at + 6, bad)
        })
        .collect();
    RunText {
        text: text.into(),
        places,
        words: Vec::new(),
    }
}

fn begun(editor: &mut Editor, root: &str) -> BufferId {
    editor.begin_run(Path::new(root), Path::new(root), "just ci", false)
}

/// What each kept place's range covers in the buffer.
fn covered(editor: &Editor, id: BufferId) -> Vec<Option<String>> {
    let text = editor.buffer(id).unwrap().text();
    (editor.run_places(id).iter())
        .map(|place| Some(text.slice(place.range.clone()?).to_string()))
        .collect()
}

#[test]
fn a_run_s_buffer_is_withheld_named_after_its_root_and_used_again() {
    let mut editor = Editor::default();
    let id = begun(&mut editor, "/work/shop");
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.name(), "*run: shop*");
    assert!(buffer.withheld_from_agents());
    let other = begun(&mut editor, "/old/shop");
    assert_eq!(editor.buffer(other).unwrap().name(), "*run: shop*<2>");
    editor.append_run_text(id, wrote("a.rs:1\n"));
    assert_eq!(begun(&mut editor, "/work/shop"), id);
    assert_eq!(editor.buffer(id).unwrap().text().len(), 0);
    assert!(editor.run_places(id).is_empty());
    // A run's buffer is for its own root, wherever it was made from.
    assert_eq!(editor.run_root(id), Path::new("/work/shop"));
    let odd = begun(&mut editor, "/work/a\nb");
    assert_eq!(editor.buffer(odd).unwrap().name(), "*run: ab*");
}

#[test]
fn while_it_runs_its_buffer_asks_before_it_goes_and_is_named() {
    let mut editor = Editor::default();
    let id = begun(&mut editor, "/work/shop");
    editor.set_shell_running(id, true);
    assert_eq!(editor.shell_runs().collect::<Vec<_>>(), [id]);
    assert_eq!(editor.kill_by_person(id, false), Err(KillRefused::Running));
    assert_eq!(editor.kill_by_person(id, true), Ok(()));
    assert_eq!(editor.run_buffer(Path::new("/work/shop")), None);
    // Its command is still there to run again.
    let (_, command, _) = editor.run_command(Path::new("/work/shop")).unwrap();
    assert_eq!(command, "just ci");
}

#[test]
fn the_root_is_the_project_s_and_a_buffer_in_none_has_its_directory() {
    let mut editor = Editor::default();
    let id = editor.window().buffer();
    editor.set_buffer_directory(id, "/notes".into());
    assert_eq!(editor.run_root(id), Path::new("/notes"));
    assert!(!editor.is_project_root(Path::new("/notes")));
    let found = Found {
        root: RootIdentity {
            path: "/work/shop".into(),
            identity: None,
        },
        worktree_of: None,
        checked_main: None,
    };
    editor.set_buffer_project(id, Some(found));
    assert_eq!(editor.run_root(id), Path::new("/work/shop"));
    assert!(editor.is_project_root(Path::new("/work/shop")));
}

#[test]
fn errors_go_by_the_run_of_the_root_else_by_the_one_started_last() {
    let mut editor = Editor::default();
    let here = editor.window().buffer();
    assert_eq!(editor.run_for(here), None);
    let shop = begun(&mut editor, "/work/shop");
    let blog = begun(&mut editor, "/work/blog");
    assert_eq!(editor.run_for(here), Some(blog));
    begun(&mut editor, "/work/shop");
    assert_eq!(editor.run_for(here), Some(shop));
    editor.set_buffer_directory(here, "/work/blog".into());
    assert_eq!(editor.run_for(here), Some(blog));
}

#[test]
fn places_move_as_text_comes_and_an_error_stays_when_its_text_is_gone() {
    let mut editor = Editor::default();
    let id = begun(&mut editor, "/w");
    editor.append_run_text(id, wrote("$ just ci\n"));
    editor.append_run_text(id, wrote("at a.rs:1 and a.rs:2\n"));
    editor.append_run_text(id, wrote("a.rs:3\n"));
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        covered(&editor, id),
        [some("a.rs:1"), some("a.rs:2"), some("a.rs:3")]
    );
    let faces: Vec<Range<usize>> = {
        let highlights = editor.buffer(id).unwrap().highlights().unwrap();
        (highlights.runs(0..highlights.len()))
            .filter(|(_, face)| *face == Some(Highlight::RunPlace))
            .map(|(range, _)| range)
            .collect()
    };
    let ranges: Vec<_> = (editor.run_places(id).iter())
        .filter_map(|place| place.range.clone())
        .collect();
    assert_eq!(faces, ranges);
    // The oldest lines go, with the text of the first two errors.
    let filler = "x".repeat(MAX_OUTPUT - 20) + "\n";
    editor.append_run_text(id, wrote(&filler));
    assert_eq!(covered(&editor, id), [None, None, some("a.rs:3")]);
    // A text past the whole keeps its end.
    let whole = format!("a.rs:4\n{}a.rs:5\n", "y\n".repeat(MAX_OUTPUT / 2));
    editor.append_run_text(id, wrote(&whole));
    assert_eq!(
        covered(&editor, id),
        [None, None, None, None, some("a.rs:5")]
    );
}

#[test]
fn many_warnings_leave_room_for_errors() {
    let mut editor = Editor::default();
    let id = begun(&mut editor, "/w");
    editor.append_run_text(id, wrote(&"a.rs:1 warning\n".repeat(MAX_PLACES + 9)));
    editor.append_run_text(id, wrote(&"a.rs:2\n".repeat(MAX_PLACES + 9)));
    let errors = (editor.run_places(id).iter())
        .filter(|place| place.severity == RunSeverity::Error)
        .count();
    assert_eq!(errors, MAX_PLACES);
    assert_eq!(editor.run_places(id).len(), 2 * MAX_PLACES);
}

#[test]
fn lines_with_places_are_gone_by_and_a_place_is_the_cursor_s_or_its_line_s_first() {
    let mut editor = Editor::default();
    let id = begun(&mut editor, "/w");
    let text = "one\nat a.rs:1, a.rs:2\ntwo\na.rs:3\n";
    editor.append_run_text(id, wrote(text));
    let first = text.find("a.rs:1").unwrap();
    let second = text.find("a.rs:2").unwrap();
    let last = text.find("a.rs:3").unwrap();
    assert_eq!(editor.run_place_near(id, 0, true), Some(first));
    assert_eq!(editor.run_place_near(id, first, true), Some(last));
    assert_eq!(editor.run_place_near(id, last, true), None);
    assert_eq!(editor.run_place_near(id, text.len(), false), Some(last));
    assert_eq!(editor.run_place_near(id, last, false), Some(first));
    assert_eq!(editor.run_place_near(id, first, false), None);
    assert_eq!(editor.run_place_at(id, first - 1), Some(0));
    assert_eq!(editor.run_place_at(id, second + 2), Some(1));
    assert_eq!(editor.run_place_at(id, 0), None);
    assert_eq!(editor.run_place_at(id, usize::MAX), None);
}

#[test]
fn going_to_a_place_moves_the_windows_that_show_the_run_and_leaves_them_in_view() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 200,
    });
    let code = editor.window().id();
    let id = begun(&mut editor, "/w");
    editor.append_run_text(id, wrote(&("line\n".repeat(200) + "a.rs:1\n")));
    let shown = editor.display_buffer(id, |_, _| false, false).unwrap();
    editor.go_to_run_place(id, 0);
    assert_eq!(editor.run_at(id), Some(0));
    let window = editor.window_by_id(shown).unwrap();
    assert_eq!(window.selections.primary().cursor, 1000);
    assert_eq!(editor.window().id(), code);
    // From the run's own window, the file opens in the other one.
    editor.select_window(shown);
    editor.leave_run_window();
    assert_eq!(editor.window().id(), code);
    // A place there is none of moves nothing.
    editor.go_to_run_place(id, 7);
    assert_eq!(editor.run_at(id), Some(0));
}

#[test]
fn text_for_another_buffer_and_roots_past_the_limit_go_nowhere() {
    let mut editor = Editor::default();
    let other = editor.window().buffer();
    editor.append_run_text(other, wrote("a.rs:1\n"));
    assert_eq!(editor.buffer(other).unwrap().text().len(), 0);
    let first = begun(&mut editor, "/first");
    editor.set_shell_running(first, true);
    for n in 0..MAX_RUNS + 3 {
        begun(&mut editor, &format!("/w{n}"));
    }
    assert!(editor.runs.kept.len() <= MAX_RUNS);
    assert!(editor.run_command(Path::new("/first")).is_some(), "it runs");
    assert!(editor.run_command(Path::new("/w0")).is_none());
}

#[test]
fn a_run_that_failed_leads_in_its_root_until_the_next_or_it_is_let_go() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let here = editor.window().buffer();
    editor.set_buffer_directory(here, "/w/a".into());
    let run = begun(&mut editor, "/w/a");
    editor.end_run(run, true);
    assert_eq!(editor.leading_run(here), None, "it named no error");
    let error = || RunText {
        text: "a.c:1\n".into(),
        places: vec![place(0..5, RunSeverity::Error)],
        words: Vec::new(),
    };
    editor.append_run_text(run, error());
    assert_eq!(editor.leading_run(here), None, "it goes on");
    editor.end_run(run, true);
    assert_eq!(editor.leading_run(here), Some(run));
    assert_eq!(editor.leading_run(run), Some(run), "in its own buffer too");
    editor.let_run_go(run);
    assert_eq!(editor.leading_run(here), None);
    editor.end_run(run, true);
    let again = begun(&mut editor, "/w/a");
    assert_eq!(editor.leading_run(here), None, "while it runs again");
    editor.append_run_text(again, error());
    editor.end_run(again, false);
    assert_eq!(editor.leading_run(here), None, "it passed");
    let other = begun(&mut editor, "/w/b");
    editor.append_run_text(other, error());
    editor.end_run(other, true);
    assert_eq!(editor.leading_run(here), None, "another root's");
}

#[test]
fn a_run_has_a_number_of_its_own_in_the_buffer_it_shares_with_the_one_before() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    assert_eq!(editor.run_number(editor.window().buffer()), None);
    let first = begun(&mut editor, "/w/a");
    let number = editor.run_number(first);
    assert_eq!(editor.run_number(first), number, "while it goes on");
    let other = begun(&mut editor, "/w/b");
    assert_ne!(editor.run_number(other), number);
    let again = begun(&mut editor, "/w/a");
    assert_eq!(again, first);
    assert_ne!(editor.run_number(again), number);
}

/// What the selected window's header says of a run, and whether as an error.
fn said_of_run(editor: &Editor) -> (String, bool) {
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert!(status.modeline().contains(&status.run));
    (status.run.trim_end().to_owned(), status.run_failed)
}

#[test]
fn a_header_says_how_a_run_does_until_its_output_was_looked_at() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let here = editor.window().buffer();
    assert_eq!(said_of_run(&editor), (String::new(), false));
    let run = begun(&mut editor, "/w/a");
    let mut says = |state| {
        editor.set_run_state(run, state);
        editor.note_runs_seen();
        said_of_run(&editor)
    };
    let silent = |seconds, quiet| Some(RunState::Goes { seconds, quiet });
    let goes = |seconds| silent(seconds, 0);
    let failed = |errors| Some(RunState::Failed { errors });
    for (state, text, error) in [
        (goes(0), "run 0:00", false),
        (goes(42), "run 0:42", false),
        (goes(3599), "run 59:59", false),
        (goes(3723), "run 1:02:03", false),
        (silent(299, 4), "run 4:59", false),
        (silent(762, 5), "run 12:42, no output for 5 min", false),
        (silent(7384, 75), "run 2:03:04, no output for 75 min", false),
        (failed(0), "✗ failed", true),
        (failed(1), "✗ 1 error", true),
        (failed(3), "✗ 3 errors", true),
        (None, "", false),
    ] {
        assert_eq!(says(state), (text.to_owned(), error), "{state:?}");
    }
    editor.set_run_state(run, goes(1));
    editor.show(run);
    editor.note_runs_seen();
    assert_eq!(said_of_run(&editor).0, "run 0:01", "seen, it still goes on");
    editor.set_run_state(run, failed(3));
    editor.note_runs_seen();
    editor.show(here);
    assert_eq!(said_of_run(&editor), (String::new(), false), "looked at");
    editor.set_run_state(run, failed(3));
    begun(&mut editor, "/w/a");
    assert_eq!(said_of_run(&editor), (String::new(), false), "a new run");
}

/// A save's reload that fails shows its log where the tests of the same save failed a moment before (ADR 0343).
#[test]
fn a_failure_is_said_again_once_what_came_by_itself_covers_its_output() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    let here = editor.window().id();
    let log = editor.add_buffer(Buffer::from_text("log", ""));
    let other = editor.add_buffer(Buffer::from_text("other", ""));
    let run = begun(&mut editor, "/w/a");
    let beside = editor.display_buffer(run, |_, _| false, false).unwrap();
    let ends = |editor: &mut Editor, state| {
        editor.show_in(beside, run);
        editor.set_run_state(run, state);
        editor.note_runs_seen();
        assert_eq!(said_of_run(editor), (String::new(), false), "in view");
    };
    let failed = Some(RunState::Failed { errors: 0 });

    ends(&mut editor, failed);
    let shown = editor.display_buffer_beside(log, |_, _| false);
    assert_eq!(shown, Ok(beside), "in its place");
    editor.note_runs_seen();
    assert_eq!(said_of_run(&editor), ("✗ failed".to_owned(), true));

    // Looked at, it is said no more, also once the person shows something else there.
    editor.show_in(beside, run);
    editor.note_runs_seen();
    editor.show_in(beside, other);
    editor.note_runs_seen();
    assert_eq!(said_of_run(&editor), (String::new(), false), "looked at");

    // Nor where it stays in view in another window, or where the run did not fail.
    ends(&mut editor, failed);
    editor.show_in(here, run);
    editor.display_buffer_beside(log, |_, _| false).unwrap();
    assert_eq!(said_of_run(&editor), (String::new(), false), "still shown");
    editor.show_in(here, other);
    ends(&mut editor, None);
    editor.display_buffer_beside(log, |_, _| false).unwrap();
    assert_eq!(said_of_run(&editor), (String::new(), false), "no failure");
}

#[test]
fn the_end_of_a_run_is_a_notice_that_agents_are_not_told() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "t"));
    editor.notice_withheld_text("make: finished.");
    assert!(editor.echo_withheld());
    let count = editor.notice_said().expect("it goes after its while");
    editor.notice_over(count);
    assert!(!editor.echo_withheld(), "the line is gone");
}
