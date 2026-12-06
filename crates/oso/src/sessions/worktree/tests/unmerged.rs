//! Check 5 on a branch: merged by a pull request, or not merged for want of a remote, and what a
//! removal's question then says of it (ADR 0220): its commits counted against a remote's main
//! line, never read from its reflog, or why there is none to count against.
//!
//! Must not depend on: `app`, `dispatch` or winit; these read the repository as a job does.

use std::fs;

use super::super::checks::{Held, Removal};
use super::super::merged::{self, Merged};
use super::Scratch;

/// What a branch holds is counted, not read from its reflog, which may be gone.
#[test]
fn a_branch_with_work_and_no_reflog_is_counted() {
    let s = Scratch::new("no-reflog");
    s.with_origin();
    let made = s.create("gone-log").unwrap();
    fs::write(made.path.join("b.txt"), "b\n").unwrap();
    s.git_in(&made.path, &["add", "b.txt"]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    fs::remove_file(s.root.join(".git/logs/refs/heads/gone-log")).unwrap();
    let asks = s.removal(&made.path, &Held::default(), None);
    assert!(
        matches!(&asks, Ok(Removal::Unmerged(unmerged))
            if unmerged.words == "has 1 commit not merged into \"origin/main\""),
        "{asks:?}"
    );
}

#[test]
fn a_branch_with_no_main_line_to_count_against_says_why() {
    let s = Scratch::new("no-remote-words");
    let made = s.create("lone").unwrap();
    fs::write(made.path.join("b.txt"), "b\n").unwrap();
    s.git_in(&made.path, &["add", "b.txt"]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    let asks = s.removal(&made.path, &Held::default(), None);
    assert!(
        matches!(&asks, Ok(Removal::Unmerged(unmerged))
            if unmerged.words == "is not merged: the repository has no remote"),
        "{asks:?}"
    );
}

#[test]
fn a_squash_merge_is_found_by_its_pull_request() {
    let s = Scratch::new("squash");
    s.with_origin();
    let made = s.create("sq").unwrap();
    fs::write(made.path.join("b.txt"), "b\n").unwrap();
    s.git_in(&made.path, &["add", "b.txt"]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    s.git(&["push", "-q", "origin", "sq"]);
    s.git(&["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    let repo = s.repo();
    let facts = s.facts();
    let tip = merged::tip(&repo, "sq").unwrap();
    let answer = |head: &str, base: &str| {
        format!(r#"[{{"number":7,"headRefOid":"{head}","baseRefName":"{base}"}}]"#)
    };
    let gh = s.fake_gh(&answer(&tip, "main"), 0);
    match merged::merged(&repo, Some(&gh), &facts, "sq", &tip) {
        Merged::PullRequest(pull) => assert_eq!((pull.number, pull.head.as_str()), (7, &*tip)),
        other => panic!("not merged by its pull request: {other:?}"),
    }
    assert_eq!(s.refusal(&made.path, &Held::default(), Some(&gh)), None);
    for (gh, why) in [
        (
            s.fake_gh(&answer(&"0".repeat(40), "main"), 0),
            "no merged pull request",
        ),
        (
            s.fake_gh(&answer(&tip, "feature"), 0),
            "no merged pull request",
        ),
        (s.fake_gh("not json", 0), "unexpected answer"),
        (s.fake_gh("[]", 1), "gh failed"),
    ] {
        let found = merged::merged(&repo, Some(&gh), &facts, "sq", &tip);
        assert!(
            matches!(&found, Merged::No(said) if said.contains(why)),
            "{found:?}"
        );
    }
    let found = merged::merged(&repo, None, &facts, "sq", &tip);
    assert!(matches!(&found, Merged::No(said) if said.contains("gh is not found")));
}

#[test]
fn no_remote_is_not_merged() {
    let s = Scratch::new("no-remote");
    let repo = s.repo();
    let tip = merged::tip(&repo, "main").unwrap();
    let found = merged::merged(&repo, None, &s.facts(), "main", &tip);
    assert!(
        matches!(&found, Merged::No(said) if said.contains("no remote")),
        "{found:?}"
    );
}
