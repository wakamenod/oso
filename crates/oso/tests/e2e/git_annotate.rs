//! A file's annotation in a running instance (ADR 0209): `C-x v g` shows each line of the
//! buffer's text after its commit's columns, with its unsaved and uncommitted lines saying so;
//! `v` hides and shows the columns; `RET` goes to the line in the file; an edit of the file
//! marks the annotation stale, and the person's save reads it again while it is shown. From
//! step 2, `p`, `n`, `a`, `j` and `w` move between the file's revisions, `L` shows a line's
//! commit in the graph and `D` reviews it; from step 3 `f` shows the file as a line's commit
//! holds it; from step 4 `l` shows the file's log from a line's commit.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The reading, the
//! text and the keys have their own tests.

use super::cursor;
use super::git_remote::identity;
use super::git_status::{project, rows_until, trusted_status, untrusted_then_trusted};
use super::harness::{App, Scratch};
use super::review::git;

/// Whether `row` says no commit has its line, in Emacs's shape: no id, then `(uncommitted`.
fn uncommitted(row: &str) -> bool {
    row.starts_with(' ') && row.trim_start().starts_with("(uncommitted ")
}

/// Whether `row` starts with a commit's first 8 hex digits.
fn committed(row: &str) -> bool {
    row.get(..8)
        .is_some_and(|id| id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_annotation_shows_each_lines_commit_goes_to_a_line_and_reads_again_after_a_save() {
    let scratch = Scratch::new("git-annotate");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    // Back in `a.txt`, line 5 edited and not saved.
    app.send_keys("q");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("M-< C-n C-n C-n C-n x");
    app.send_keys("C-x v g");
    app.wait_for("the annotation", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
    });
    let shown = rows_until(&mut app, |rows| rows.len() >= 15);
    assert!(
        committed(&shown[0]) && shown[0].ends_with(" 1) 1"),
        "{shown:?}"
    );
    assert!(shown[0][8..].starts_with(" (e2e "), "{shown:?}");
    // Line 2 changed on disk, line 5 in the buffer: neither is committed.
    assert!(
        uncommitted(&shown[1]) && shown[1].ends_with(" 2) two"),
        "{shown:?}"
    );
    assert!(
        uncommitted(&shown[4]) && shown[4].ends_with(" 5) x5"),
        "{shown:?}"
    );
    // Point is on the line it was on in the file.
    assert_eq!(cursor(&app.state()).0, 4);
    // `v` hides the columns and shows them again.
    app.send_keys("v");
    let hidden = rows_until(&mut app, |rows| rows.first().is_some_and(|row| row == "1"));
    assert_eq!(&hidden[..5], ["1", "two", "3", "4", "x5"]);
    app.send_keys("v");
    rows_until(&mut app, |rows| {
        rows.first().is_some_and(|row| committed(row))
    });
    // Two windows: the annotation beside the file, at its line 5.
    app.send_keys("C-x 2 RET");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    assert_eq!(cursor(&app.state()).0, 4);
    // An edit marks the annotation stale; the person's save reads it again.
    app.send_keys("y");
    app.send_keys("C-x o");
    app.wait_for("the stale mark", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("stale: g reads it again"))
    });
    app.send_keys("C-x o C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    app.send_keys("C-x o");
    app.wait_for("the annotation read again", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| !modeline.contains("stale"))
    });
    let shown = rows_until(&mut app, |rows| {
        rows.get(4).is_some_and(|row| row.ends_with(" 5) yx5"))
    });
    assert!(uncommitted(&shown[4]), "{shown:?}");
}

/// The modeline once it holds `part`.
fn modeline_with(app: &mut App, what: &str, part: &str) -> String {
    app.wait_for(what, |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains(part))
    });
    app.state()["modeline"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// The echo area once it starts with `start`.
fn echo_starting(app: &mut App, what: &str, start: &str) {
    app.wait_for(what, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with(start))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_annotation_moves_between_revisions_and_shows_a_lines_commit() {
    let scratch = Scratch::new("git-annotate-revisions");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    // The changes to lines 2 and 14 committed: the file has two revisions.
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "second"]);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("q");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("M-< C-x v g");
    let shown = rows_until(&mut app, |rows| rows.len() >= 15 && committed(&rows[1]));
    let second = shown[1][..8].to_owned();
    let base = shown[0][..8].to_owned();
    assert_ne!(second, base, "{shown:?}");
    // `p` from the buffer's text: the newest commit that changed the file.
    app.send_keys("p");
    modeline_with(&mut app, "the second revision", &format!("at {second}"));
    // `p` again: the first, where line 2 was `2`.
    app.send_keys("p");
    modeline_with(&mut app, "the first revision", &format!("at {base}"));
    rows_until(&mut app, |rows| {
        rows.get(1).is_some_and(|row| row.ends_with(" 2) 2"))
    });
    // Nothing is older.
    app.send_keys("p");
    echo_starting(&mut app, "the first's refusal", "No earlier revision");
    // `n` comes back, then `w` to the buffer's text.
    app.send_keys("n");
    modeline_with(&mut app, "the second again", &format!("at {second}"));
    app.send_keys("w");
    app.wait_for("the buffer's text", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("Annotate") && !modeline.contains(" at "))
    });
    // On line 2: `a` is the revision before its commit, `j` its commit.
    app.send_keys("M-< C-n a");
    modeline_with(
        &mut app,
        "the line's earlier revision",
        &format!("at {base}"),
    );
    // The buffer's text first: `j` reads the line's commit from the text shown.
    app.send_keys("w");
    app.wait_for("the buffer's text again", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("Annotate") && !modeline.contains(" at "))
    });
    app.send_keys("M-< C-n j");
    modeline_with(&mut app, "the line's revision", &format!("at {second}"));
    // `L` shows the line's commit in the repository's graph.
    app.send_keys("L");
    app.wait_for("the graph", |state| {
        state["buffer"]["name"] == "*graph: proj-git*"
    });
    let graph = rows_until(&mut app, |rows| {
        rows.get(1).is_some_and(|row| row.contains(" second "))
    });
    assert!(graph[0].starts_with("Commits of "), "{graph:?}");
    // `l` shows the file's log from it, in the same buffer.
    app.send_keys("q");
    app.wait_for("the annotation", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
    });
    app.send_keys("M-< C-n l");
    let log = rows_until(&mut app, |rows| {
        rows.first()
            .is_some_and(|row| row.starts_with("Commits of a.txt from "))
    });
    assert!(log[1].contains(" second "), "{log:?}");
    // `D` reviews it.
    app.send_keys("q");
    app.wait_for("the annotation", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
    });
    app.send_keys("M-< C-n D");
    app.wait_for("the review", |state| {
        state["buffer"]["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("*review"))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn f_shows_the_file_as_a_lines_commit_holds_it_at_that_line() {
    let scratch = Scratch::new("git-annotate-find");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "second"]);
    // Line 1 taken out in the work tree: the buffer's line 1 is the file's line 2 in `second`.
    std::fs::write(
        &file,
        std::fs::read_to_string(&file)
            .unwrap()
            .replacen("1\n", "", 1),
    )
    .unwrap();
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("q");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("M-< C-x v g");
    let shown = rows_until(&mut app, |rows| rows.len() >= 14 && committed(&rows[0]));
    assert!(shown[0].ends_with(" 1) two"), "{shown:?}");
    let second = shown[0][..8].to_owned();
    app.send_keys("M-< f");
    let name = format!("*a.txt at {second}*");
    app.wait_for("the file at its revision", |state| {
        state["buffer"]["name"] == name
    });
    // At the line's line there, which `second` still holds first: line 2.
    assert_eq!(super::cursor(&app.state()).0, 1);
    let rows = super::review::rows(&mut app, 3);
    assert_eq!(rows, ["1", "two", "3"]);
    // It is read-only.
    app.send_keys("x");
    rows_until(&mut app, |rows| rows.get(1).is_some_and(|row| row == "two"));
}

/// An annotation whose project's trust was taken back is read again on `g`, on the line point is
/// on, once the project is trusted again from it; annotating the file again takes the same buffer
/// (ADR 0114, as amended).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_annotation_reads_again_on_g_once_its_project_is_trusted_again() {
    let scratch = Scratch::new("git-annotate-trusted-again");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("q");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("M-< C-n C-n C-x v g");
    let second = |rows: &[String], by: fn(&str) -> bool| rows.len() >= 15 && by(&rows[1]);
    let shown = rows_until(&mut app, |rows| second(rows, uncommitted));
    assert!(second(&shown, uncommitted), "{shown:?}");
    let refused =
        "An annotation runs git, which this project is not trusted to run: M-x trust-project";
    untrusted_then_trusted(&mut app, refused, || {
        git(&root, &["commit", "-q", "-a", "-m", "later's"]);
    });
    app.send_keys("g");
    let shown = rows_until(&mut app, |rows| second(rows, committed));
    assert!(second(&shown, committed), "{shown:?}");
    assert_eq!(cursor(&app.state()).0, 2);
    assert_eq!(app.state()["buffer"]["name"], "*annotate: a.txt*");
}
