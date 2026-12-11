//! What a worktree holds on this machine only (ADR 0275, section 3): commits on no remote,
//! whether its branch has an upstream, the stashes made on its branch, a repository with no
//! remote, and what git ignores there, read as a listing's job reads them.
//!
//! Must not depend on: `app`, `dispatch` or winit; these read the repository as a job does.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::checks::{self, Depth, Held};
use super::super::leftovers::{self, Leftovers};
use super::Scratch;

/// A worktree on `branch` with one commit of its own.
fn worked(s: &Scratch, branch: &str) -> PathBuf {
    let made = s.create(branch).unwrap();
    fs::write(made.path.join(format!("{branch}.txt")), "b\n").unwrap();
    s.git_in(&made.path, &["add", "."]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    made.path
}

/// What a listing reads of the worktree at `path` on this machine only.
fn left(s: &Scratch, path: &Path) -> Leftovers {
    let repo = s.repo();
    let stashes = leftovers::stashes(&repo);
    leftovers::read(&repo, &s.facts(), &s.listed(path), &stashes)
}

#[test]
fn commits_on_no_remote_are_counted_until_a_remote_holds_them() {
    let s = Scratch::new("leftovers-unpushed");
    s.with_origin();
    let path = worked(&s, "feat");
    assert_eq!(
        left(&s, &path),
        Leftovers {
            unpushed: Some(1),
            upstream: Some(false),
            stashes: 0,
            no_remote: false,
        }
    );
    // One more commit, then pushed with an upstream: nothing is on this machine only.
    fs::write(path.join("more.txt"), "m\n").unwrap();
    s.git_in(&path, &["add", "."]);
    s.git_in(&path, &["commit", "-q", "-m", "more"]);
    assert_eq!(left(&s, &path).unpushed, Some(2));
    s.git_in(&path, &["push", "-q", "-u", "origin", "feat"]);
    let pushed = left(&s, &path);
    assert_eq!((pushed.unpushed, pushed.upstream), (Some(0), Some(true)));
    // A commit after the push is counted, the upstream still there.
    fs::write(path.join("later.txt"), "l\n").unwrap();
    s.git_in(&path, &["add", "."]);
    s.git_in(&path, &["commit", "-q", "-m", "later"]);
    let later = left(&s, &path);
    assert_eq!((later.unpushed, later.upstream), (Some(1), Some(true)));
    assert!(
        later
            .words(&[])
            .unwrap()
            .starts_with("1 commit on no remote"),
        "{later:?}"
    );
}

#[test]
fn a_stash_counts_for_the_branch_it_was_made_on_only() {
    let s = Scratch::new("leftovers-stash");
    s.with_origin();
    let feat = worked(&s, "feat");
    let other = worked(&s, "other");
    // The stash is the repository's, so one made in another worktree is seen from every one.
    fs::write(feat.join("feat.txt"), "changed\n").unwrap();
    s.git_in(&feat, &["stash", "push", "-q", "-m", "kept aside"]);
    fs::write(feat.join("feat.txt"), "again\n").unwrap();
    s.git_in(&feat, &["stash", "push", "-q"]);
    assert_eq!(left(&s, &feat).stashes, 2);
    assert_eq!(left(&s, &other).stashes, 0);
}

#[test]
fn a_repository_with_no_remote_counts_no_commits_and_says_so() {
    let s = Scratch::new("leftovers-no-remote");
    let path = worked(&s, "feat");
    assert_eq!(
        left(&s, &path),
        Leftovers {
            unpushed: None,
            upstream: Some(false),
            stashes: 0,
            no_remote: true,
        }
    );
}

#[test]
fn a_listings_look_reads_what_git_ignores() {
    let s = Scratch::new("leftovers-ignored");
    let path = worked(&s, "feat");
    fs::write(path.join(".env"), "x").unwrap();
    fs::create_dir_all(path.join("target/debug")).unwrap();
    fs::write(path.join("target/debug/out"), "x").unwrap();
    let (repo, facts) = (s.repo(), s.facts());
    let looked = checks::look(
        &repo,
        None,
        &facts,
        s.listed(&path),
        &Held::default(),
        Depth::Local,
    );
    let mut ignored = looked.ignored.clone();
    ignored.sort();
    assert_eq!(ignored, [PathBuf::from(".env"), PathBuf::from("target/")]);
    // Ignored files keep nothing from a removal's checks: the worktree stays clean.
    assert!(looked.clean());
}
