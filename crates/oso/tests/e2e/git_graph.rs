//! The graph of a repository's commits in a running instance (ADR 0127, step 4): `l l` from a
//! git status shows the branch's commits with their lanes and labels, a merge forking and
//! joining, `w` copies a commit's id, `a` shows another branch too, and `RET` reviews a commit;
//! from step 4b `V` refuses a merge, `t` tags, two `m` and `RET` review a range, and `C` picks a
//! commit after a question; from step 4c `/` filters by message, the filter menu's switch and
//! `-S` narrow it under their badges, down to none, and `f x` clears them.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The lanes, the
//! records and the text have their own tests.

use super::git_remote::identity;
use super::git_status::{project, rows_until, trusted_status, untrusted_then_trusted};
use super::harness::{App, Scratch};
use super::review::{git, rows};
use super::typing;
use super::worktrees::keys;

fn wait_echo_starting(app: &mut App, what: &str, start: &str) {
    app.wait_for(what, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with(start))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_graph_shows_a_merge_s_lanes_copies_an_id_shows_every_ref_and_reviews_a_commit() {
    let scratch = Scratch::new("git-graph");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    // A side branch merged into main, and another branch left apart.
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "main's"]);
    git(&root, &["checkout", "-q", "-b", "side", "HEAD~"]);
    std::fs::write(root.join("side.txt"), "side\n").unwrap();
    git(&root, &["add", "side.txt"]);
    git(&root, &["commit", "-q", "-m", "side's"]);
    git(&root, &["checkout", "-q", "main"]);
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "Merge side", "side"],
    );
    git(&root, &["branch", "apart", "HEAD~"]);
    git(&root, &["checkout", "-q", "apart"]);
    std::fs::write(root.join("apart.txt"), "apart\n").unwrap();
    git(&root, &["add", "apart.txt"]);
    git(&root, &["commit", "-q", "-m", "apart's"]);
    git(&root, &["checkout", "-q", "main"]);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("l l");
    app.wait_for("the graph", |state| {
        state["buffer"]["name"] == "*graph: proj-git*"
    });
    let shown = rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains(" base "))
    });
    assert!(shown[0].starts_with("Commits of HEAD"), "{shown:?}");
    let merge = shown
        .iter()
        .find(|row| row.contains(" Merge side "))
        .expect("the merge");
    assert!(merge.starts_with("●─╮"), "{merge}");
    assert!(merge.contains(" HEAD main Merge side "), "{merge}");
    assert!(
        shown
            .iter()
            .any(|row| row.starts_with("│ ●") && row.contains(" side side's ")),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|row| row.contains("apart's")),
        "{shown:?}"
    );
    // `w` on the merge's row copies its id.
    app.send_keys("M-< C-n");
    app.send_keys("w");
    wait_echo_starting(&mut app, "the copy", "Copied ");
    // `a` shows every ref: the branch left apart too.
    app.send_keys("a");
    let shown = rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains("apart's"))
    });
    assert!(shown[0].starts_with("Commits of every branch"), "{shown:?}");
    // `RET` reviews the commit at point.
    app.send_keys("M-< C-n RET");
    app.wait_for("the review", |state| {
        state["buffer"]["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("*review"))
    });
    assert!(!rows(&mut app, 5).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_graph_tags_marks_a_range_picks_after_a_question_and_refuses_a_merge_s_revert() {
    let scratch = Scratch::new("git-graph-acts");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "main's"]);
    git(&root, &["checkout", "-q", "-b", "side", "HEAD~"]);
    std::fs::write(root.join("side.txt"), "side\n").unwrap();
    git(&root, &["add", "side.txt"]);
    git(&root, &["commit", "-q", "-m", "side's"]);
    git(&root, &["checkout", "-q", "main"]);
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "Merge side", "side"],
    );
    git(&root, &["branch", "-q", "apart", "HEAD~"]);
    git(&root, &["checkout", "-q", "apart"]);
    std::fs::write(root.join("apart.txt"), "apart\n").unwrap();
    git(&root, &["add", "apart.txt"]);
    git(&root, &["commit", "-q", "-m", "apart's"]);
    git(&root, &["checkout", "-q", "main"]);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("l a");
    let shown = rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains(" base "))
    });
    let line =
        |shown: &[String], text: &str| shown.iter().position(|row| row.contains(text)).unwrap();
    let at = |line: usize| format!("M-< {}", "C-n ".repeat(line));
    // `V` on the merge is refused.
    let merge = line(&shown, " Merge side ");
    app.send_keys(&at(merge));
    app.send_keys("V");
    app.wait_for("the refusal", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(" is a merge: git revert -m 1 "))
    });
    // `t` tags the merge.
    app.send_keys("t");
    app.wait_for("the tag's prompt", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|p| p.starts_with("Name of the tag:"))
    });
    app.send_keys(&typing("v9"));
    app.send_keys("RET");
    // The echo names the commit tagged, then the tag.
    app.wait_for("the tag", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("Tagged ") && echo.ends_with(" as v9"))
    });
    let shown = rows_until(&mut app, |rows| rows.iter().any(|row| row.contains(" v9 ")));
    // `m` on two commits and `RET` reviews the range between them.
    app.send_keys(&format!("{}m", at(line(&shown, " base "))));
    wait_echo_starting(&mut app, "the first mark", "Marked ");
    app.send_keys(&format!("{}m", at(line(&shown, " Merge side "))));
    wait_echo_starting(&mut app, "the second mark", "Marked ");
    app.send_keys("RET");
    app.wait_for("the range's review", |state| {
        state["buffer"]["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("*review"))
    });
    // Back in the graph, `C` on `apart`'s commit, the marks taken off, picks it after a question.
    app.send_keys(&format!("C-x b {} RET", keys("*graph: proj-git*")));
    app.wait_for("the graph", |state| {
        state["buffer"]["name"] == "*graph: proj-git*"
    });
    let shown = rows(&mut app, 12);
    app.send_keys(&format!("{}m", at(line(&shown, " base "))));
    wait_echo_starting(&mut app, "the unmark", "Unmarked ");
    app.send_keys(&format!("{}m", at(line(&shown, " Merge side "))));
    wait_echo_starting(&mut app, "the unmark", "Unmarked ");
    app.send_keys(&format!("{}C", at(line(&shown, " apart's "))));
    app.wait_for("the question", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|p| p.starts_with("Cherry-pick "))
    });
    app.send_keys("y");
    wait_echo_starting(&mut app, "the pick", "Picked the commit");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_graph_filters_by_message_ignores_case_searches_changes_and_clears() {
    let scratch = Scratch::new("git-graph-filters");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "fix the bug"]);
    std::fs::write(root.join("n.txt"), "needle\n").unwrap();
    git(&root, &["add", "n.txt"]);
    git(&root, &["commit", "-q", "-m", "add the needle"]);
    std::fs::write(root.join("n.txt"), "thread\n").unwrap();
    git(&root, &["add", "n.txt"]);
    git(&root, &["commit", "-q", "-m", "Fix again"]);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("l l");
    rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains(" base "))
    });
    // `/` filters by message, case kept: one commit, in one lane, under its badge.
    app.send_keys("/");
    app.wait_for("the message's prompt", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|p| p.starts_with("Commits whose message matches:"))
    });
    app.send_keys(&format!("{} RET", keys("fix")));
    let shown = rows_until(&mut app, |rows| {
        rows.first()
            .is_some_and(|row| row.contains("  message fix") && !row.contains("ignore"))
            && !rows.iter().any(|row| row.contains(" base "))
    });
    assert!(
        shown.iter().any(|row| row.contains(" fix the bug ")),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|row| row.contains("Fix again")),
        "{shown:?}"
    );
    // The menu's `c` ignores case, and stays open until `C-g`.
    app.send_keys("f c C-g");
    let shown = rows_until(&mut app, |rows| {
        rows.first()
            .is_some_and(|row| row.contains("message fix · ignore case"))
            && rows.iter().any(|row| row.contains("Fix again"))
    });
    assert!(
        shown.iter().any(|row| row.contains(" fix the bug ")),
        "{shown:?}"
    );
    // `-S` with it leaves none: a line says so.
    app.send_keys("f s");
    app.wait_for("the string's prompt", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|p| p.starts_with("Commits that add or remove:"))
    });
    app.send_keys(&format!("{} RET", keys("needle")));
    let shown = rows_until(&mut app, |rows| {
        rows.iter()
            .any(|row| row.starts_with("No commit matches the filters"))
    });
    assert!(shown[0].contains(" · -S needle"), "{shown:?}");
    // `f x` clears them all: every commit again, under the plain heading.
    app.send_keys("f x");
    let shown = rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains(" base "))
    });
    assert_eq!(shown[0].trim_end(), "Commits of HEAD", "{shown:?}");
    assert!(
        shown.iter().any(|row| row.contains("add the needle")),
        "{shown:?}"
    );
}

/// A graph whose project's trust was taken back is read again on `g`, with what it showed, once the
/// project is trusted again from it (ADR 0114, as amended).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_graph_reads_again_on_g_once_its_project_is_trusted_again() {
    let scratch = Scratch::new("git-graph-trusted-again");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    let mut app = trusted_status(&scratch, &file);
    app.send_keys("l l");
    rows_until(&mut app, |rows| {
        rows.iter().any(|row| row.contains(" base "))
    });
    app.send_keys("a");
    let every = |rows: &[String], commit: &str| {
        rows.first()
            .is_some_and(|row| row.starts_with("Commits of every branch"))
            && rows.iter().any(|row| row.contains(commit))
    };
    let shown = rows_until(&mut app, |rows| every(rows, " base "));
    assert!(every(&shown, " base "), "{shown:?}");
    let refused = "The graph runs git, which this project is not trusted to run: M-x trust-project";
    untrusted_then_trusted(&mut app, refused, || {
        git(&root, &["commit", "-q", "--allow-empty", "-m", "later's"]);
    });
    app.send_keys("g");
    let shown = rows_until(&mut app, |rows| every(rows, " later's "));
    assert!(every(&shown, " later's "), "{shown:?}");
}
