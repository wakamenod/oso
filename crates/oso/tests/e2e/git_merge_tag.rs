//! Merging from a git status in a running instance (ADR 0127, step 3c): `m m` merges a branch
//! read in a prompt with a merge commit after a question, and `m s` squashes another into the
//! index, committing nothing.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. A merge's plan,
//! arguments, message and refusals have their own tests.

use std::path::Path;

use super::git_remote::identity;
use super::git_status::{has, project, rows_until, trusted_status};
use super::harness::{App, Scratch};
use super::review::git;
use super::typing;

fn wait_echo(app: &mut App, what: &str, said: &str) {
    app.wait_for(what, |state| state["echo"] == said);
}

/// Waits for the prompt or question that starts with `label`.
fn wait_prompt(app: &mut App, label: &str) {
    app.wait_for(label, |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.starts_with(label))
    });
}

/// Makes the branch `name` at `HEAD` with one commit of its own, which adds `file`, and comes
/// back to `main`.
fn branch_with(root: &Path, name: &str, file: &str) {
    git(root, &["switch", "-q", "-c", name]);
    std::fs::write(root.join(file), format!("{name}\n")).unwrap();
    git(root, &["add", file]);
    git(root, &["commit", "-q", "-m", &format!("on {name}")]);
    git(root, &["switch", "-q", "main"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_branch_is_merged_with_a_commit_and_another_squashed_into_the_index() {
    let scratch = Scratch::new("git-merge");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    branch_with(&root, "side", "side.txt");
    branch_with(&root, "other", "other.txt");
    let mut app = trusted_status(&scratch, &file);
    rows_until(&mut app, |rows| has(rows, "Recent commits (1)"));
    // `m m` reads the branch, asks, and makes a merge commit.
    app.send_keys("m m");
    wait_prompt(&mut app, "Branch:");
    app.send_keys(&typing("side"));
    app.send_keys("RET");
    wait_prompt(&mut app, "Merge side (");
    app.send_keys("y");
    wait_echo(&mut app, "the merge", "Merged side");
    // The base, `side`'s commit and the merge.
    rows_until(&mut app, |rows| has(rows, "Recent commits (3)"));
    // `m s` stages `other`'s change and commits nothing.
    app.send_keys("m s");
    wait_prompt(&mut app, "Branch:");
    app.send_keys(&typing("other"));
    app.send_keys("RET");
    wait_prompt(&mut app, "Squash other (");
    app.send_keys("y");
    wait_echo(
        &mut app,
        "the squash",
        "Squashed other into the index: c c commits it",
    );
    let shown = rows_until(&mut app, |rows| has(rows, "Staged changes (1)"));
    assert!(has(&shown, "Recent commits (3)"), "{shown:?}");
}
