//! Tests of diff mode's commands: moves, what `diff-goto-source` asks the host to look for, and
//! `C-x C-q`.
//!
//! Must not depend on: `app` or the disk.

use std::path::PathBuf;

use oso_core::buffer::ReadOnly;
use oso_core::command::{Args, Prefix};
use oso_core::editor::{Editor, FirstVisit};
use oso_core::selection::SelectionSet;

use crate::commands::tests::{cursor, editor, run};

const PATCH: &str = "\
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -10,3 +20,4 @@
 one
-two
+deux
+trois
 four
--- /abs/x.c
+++ /abs/x.c
@@ -1 +1 @@
-a
+b
";

/// An editor showing `PATCH` in diff mode, from `/w/d`, with the cursor at line `row`'s
/// column `column`.
fn diff_at(row: usize, column: usize) -> Editor {
    let mut editor = editor(PATCH);
    editor.set_start_directory(PathBuf::from("/w/d"));
    assert_eq!(run(&mut editor, "diff-mode", Args::NONE).0, Ok(()));
    let offset = editor.current().1.text().line_start(row) + column;
    editor.current_mut().0.selections = SelectionSet::new(offset);
    editor
}

fn row(editor: &Editor) -> usize {
    editor
        .current()
        .1
        .text()
        .offset_to_point(cursor(editor))
        .row
}

#[test]
fn n_and_p_move_by_hunks_and_say_where_there_is_none() {
    let mut editor = diff_at(0, 0);
    assert_eq!(run(&mut editor, "diff-hunk-next", Args::NONE).0, Ok(()));
    assert_eq!(row(&editor), 3);
    assert_eq!(run(&mut editor, "diff-hunk-next", Args::NONE).0, Ok(()));
    assert_eq!(row(&editor), 11);
    let said = run(&mut editor, "diff-hunk-next", Args::NONE).0;
    assert_eq!((said, row(&editor)), (Err("No next hunk".to_owned()), 11));
    assert_eq!(
        run(&mut editor, "diff-hunk-prev", Args::numeric(1)).0,
        Ok(())
    );
    assert_eq!(row(&editor), 3);
}

#[test]
fn n_and_p_by_file_go_to_each_file_s_first_header_line() {
    let mut editor = diff_at(5, 0);
    assert_eq!(run(&mut editor, "diff-file-next", Args::NONE).0, Ok(()));
    assert_eq!(row(&editor), 9);
    assert_eq!(
        run(&mut editor, "diff-file-prev", Args::numeric(1)).0,
        Ok(())
    );
    assert_eq!(row(&editor), 0);
    let said = run(&mut editor, "diff-file-prev", Args::NONE).0;
    assert_eq!(said, Err("No previous file".to_owned()));
}

#[test]
fn goto_source_asks_to_look_under_the_directory_with_git_s_prefix_off_first() {
    // `+trois`, the new side's line 22; the column loses the `+`.
    let mut editor = diff_at(7, 3);
    assert_eq!(run(&mut editor, "diff-goto-source", Args::NONE).0, Ok(()));
    let window = editor.window().id();
    assert_eq!(
        editor.take_first_visits(),
        vec![FirstVisit {
            candidates: vec![
                PathBuf::from("/w/d/src/a.rs"),
                PathBuf::from("/w/d/b/src/a.rs"),
            ],
            line: 22,
            column: 2,
            missing: "No file b/src/a.rs in /w/d".to_owned(),
            window,
        }]
    );
}

#[test]
fn goto_source_takes_the_other_side_with_c_u_and_an_absolute_path_as_written() {
    // `-two`, with C-u: the new side, where line 21 follows it.
    let mut editor = diff_at(5, 0);
    let universal = Args::with_prefix(Some(Prefix::Universal(4)));
    assert_eq!(run(&mut editor, "diff-goto-source", universal).0, Ok(()));
    let visit = editor.take_first_visits().remove(0);
    assert_eq!(
        (visit.line, visit.candidates[0].clone()),
        (21, PathBuf::from("/w/d/src/a.rs"))
    );
    // An absolute path is the only place, as written (the author's choice, ADR 0334).
    let mut editor = diff_at(13, 0);
    assert_eq!(run(&mut editor, "diff-goto-source", Args::NONE).0, Ok(()));
    let visit = editor.take_first_visits().remove(0);
    assert_eq!(visit.candidates, vec![PathBuf::from("/abs/x.c")]);
    assert_eq!(visit.missing, "No file /abs/x.c");
}

#[test]
fn goto_source_outside_a_hunk_says_so_and_asks_nothing() {
    let mut editor = editor("Subject: a mail\n\nNo diff here.\n");
    assert_eq!(run(&mut editor, "diff-mode", Args::NONE).0, Ok(()));
    let said = run(&mut editor, "diff-goto-source", Args::NONE).0;
    assert!(said.is_err(), "{said:?}");
    assert!(editor.take_first_visits().is_empty());
}

#[test]
fn c_x_c_q_lets_a_diff_take_typing_and_takes_it_back() {
    let mut editor = diff_at(0, 0);
    assert_eq!(editor.current().1.read_only(), Some(ReadOnly::Diff));
    assert_eq!(
        run(&mut editor, "diff-toggle-read-only", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.current().1.read_only(), None);
    assert_eq!(
        run(&mut editor, "diff-toggle-read-only", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.current().1.read_only(), Some(ReadOnly::Diff));
    // Another mode forgets it: back in diff mode, the diff is read-only again.
    assert_eq!(
        run(&mut editor, "diff-toggle-read-only", Args::NONE).0,
        Ok(())
    );
    assert_eq!(run(&mut editor, "fundamental-mode", Args::NONE).0, Ok(()));
    assert_eq!(editor.current().1.read_only(), None);
    assert_eq!(run(&mut editor, "diff-mode", Args::NONE).0, Ok(()));
    assert_eq!(editor.current().1.read_only(), Some(ReadOnly::Diff));
}
