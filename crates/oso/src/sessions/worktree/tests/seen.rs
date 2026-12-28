//! What oso sees of a worker's files (ADR 0352, section 3): what differs and how much, what is left out and counted,
//! whether the files changed since, and that the repository gains nothing by it.
//!
//! Must not depend on: `app`, `dispatch` or winit; git runs in temporary repositories only.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::jobs::{Read, Report};
use super::super::seen::{self, Files, Place, Seen};
use super::Scratch;
use super::jobs::{jobs, next, trust};
use crate::sessions::report::reply::{Changed, Compared, Since};

fn look(s: &Scratch, directory: &Path) -> Result<Seen, &'static str> {
    let repo = s.repo();
    let state = s.dir.join("seen-state");
    let place = Place {
        repo: &repo,
        directory,
        state: &state,
    };
    seen::look(place, &s.facts(), None)
}

fn since(s: &Scratch, directory: &Path, then: &Files) -> Since {
    let Compared { since, secret } = compared(s, directory, then);
    assert_eq!(secret, 0);
    since
}

fn compared(s: &Scratch, directory: &Path, then: &Files) -> Compared {
    let repo = s.repo();
    let state = s.dir.join("seen-state");
    let place = Place {
        repo: &repo,
        directory,
        state: &state,
    };
    seen::since(place, then)
}

/// A worktree on a branch with one commit of its own, `b.txt`.
fn worker(s: &Scratch) -> PathBuf {
    s.with_origin();
    let made = s.create("work").unwrap().path;
    fs::write(made.join("b.txt"), "1\n2\n").unwrap();
    s.git_in(&made, &["add", "b.txt"]);
    s.git_in(&made, &["commit", "-q", "-m", "work"]);
    made
}

fn text(path: &str, added: usize, removed: usize) -> Changed {
    Changed {
        path: path.to_owned(),
        lines: Some((added, removed)),
    }
}

/// Every file under `dir` with its bytes.
fn all(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut left = vec![dir.to_owned()];
    while let Some(dir) = left.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                left.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn committed_changed_and_new_files_are_named_and_the_repository_gains_nothing() {
    let s = Scratch::new("seen-files");
    let made = worker(&s);
    fs::write(made.join("a.txt"), "other\n").unwrap();
    fs::create_dir(made.join("new")).unwrap();
    fs::write(made.join("new/c.bin"), [0u8, 159, 146]).unwrap();
    fs::create_dir(made.join("target")).unwrap();
    fs::write(made.join("target/out"), "built\n").unwrap();
    let before = all(&s.root.join(".git"));
    let tree = look(&s, &made).unwrap().tree;
    assert_eq!(
        all(&s.root.join(".git")),
        before,
        "nothing was written there"
    );
    let binary = Changed {
        path: "new/c.bin".to_owned(),
        lines: None,
    };
    assert_eq!(
        tree.files,
        vec![text("a.txt", 1, 1), text("b.txt", 2, 0), binary]
    );
    assert_eq!(tree.compared_with, "origin/main");
    assert_eq!(tree.branch.as_deref(), Some("work"));
    let head = s.git_in(&made, &["rev-parse", "HEAD"]);
    assert_eq!(tree.commit, String::from_utf8_lossy(&head).trim());
    assert_eq!((tree.uncommitted, tree.more_files), (2, 0));
    assert_eq!((tree.secret, tree.not_looked_at), (0, 0));
    let left = fs::read_dir(s.dir.join("seen-state/report-scratch"))
        .unwrap()
        .count();
    assert_eq!(left, 0, "oso's own copy is gone");
}

#[test]
fn a_file_that_may_hold_secrets_is_counted_and_never_named_or_added() {
    let s = Scratch::new("seen-secret");
    let made = worker(&s);
    fs::create_dir(made.join("conf")).unwrap();
    fs::write(made.join("conf/id_rsa"), "k\n").unwrap();
    s.git_in(&made, &["add", "-f", "conf/id_rsa"]);
    s.git_in(&made, &["commit", "-q", "-m", "a key"]);
    let seen = look(&s, &made).unwrap();
    assert_eq!(seen.tree.files, vec![text("b.txt", 2, 0)]);
    assert_eq!((seen.tree.secret, seen.tree.uncommitted), (1, 0));
    // Changed, and a new one beside it: still only counted, and no change is told of them.
    fs::write(made.join("conf/id_rsa"), "other\n").unwrap();
    fs::write(made.join("conf/id_ed25519"), "new\n").unwrap();
    let again = look(&s, &made).unwrap();
    assert_eq!(again.tree.files, vec![text("b.txt", 2, 0)]);
    assert_eq!((again.tree.secret, again.tree.uncommitted), (2, 2));
    let unchanged = |secret| Compared {
        since: Since::Unchanged,
        secret,
    };
    assert_eq!(compared(&s, &made, &seen.files), unchanged(2));
    // Committed too, and then put back as they were at the first report.
    s.git_in(&made, &["add", "-f", "conf"]);
    s.git_in(&made, &["commit", "-q", "-m", "keys"]);
    assert_eq!(compared(&s, &made, &seen.files), unchanged(2));
    s.git_in(&made, &["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(compared(&s, &made, &seen.files), unchanged(0));
    assert_eq!(
        compared(&s, &made, &again.files),
        unchanged(2),
        "counted at the filing"
    );
    assert!(!format!("{again:?}").contains("id_"), "{again:?}");
}

#[test]
fn a_change_after_the_report_is_told_with_how_many_files() {
    let s = Scratch::new("seen-since");
    let made = worker(&s);
    fs::write(made.join("a.txt"), "other\n").unwrap();
    fs::write(made.join("c.txt"), "c\n").unwrap();
    let then = look(&s, &made).unwrap().files;
    assert_eq!(since(&s, &made, &then), Since::Unchanged);
    // Committing what was there changes no file.
    s.git_in(&made, &["add", "-A"]);
    s.git_in(&made, &["commit", "-q", "-m", "the rest"]);
    assert_eq!(since(&s, &made, &then), Since::Unchanged);
    // One changed, one new, one deleted, one put back as it was at the commit.
    fs::write(made.join("c.txt"), "more\n").unwrap();
    fs::write(made.join("d.txt"), "d\n").unwrap();
    fs::remove_file(made.join("b.txt")).unwrap();
    fs::write(made.join("a.txt"), "a\n").unwrap();
    assert_eq!(since(&s, &made, &then), Since::Changed(4));
    fs::write(made.join("b.txt"), "1\n2\n").unwrap();
    fs::write(made.join("a.txt"), "other\n").unwrap();
    fs::write(made.join("c.txt"), "c\n").unwrap();
    assert_eq!(since(&s, &made, &then), Since::Changed(1));
    fs::remove_file(made.join("d.txt")).unwrap();
    assert_eq!(since(&s, &made, &then), Since::Unchanged);
}

#[test]
fn files_git_was_told_not_to_look_at_are_counted() {
    let s = Scratch::new("seen-hidden");
    let made = worker(&s);
    s.git_in(&made, &["update-index", "--assume-unchanged", "a.txt"]);
    s.git_in(&made, &["update-index", "--skip-worktree", "b.txt"]);
    fs::write(made.join("a.txt"), "hidden\n").unwrap();
    // A repository of its own inside, which no index holds.
    s.git_in(&made, &["init", "-q", "inner"]);
    s.git_in(
        &made.join("inner"),
        &["commit", "-q", "--allow-empty", "-m", "x"],
    );
    let tree = look(&s, &made).unwrap().tree;
    assert_eq!(tree.not_looked_at, 3);
    assert_eq!(tree.files, vec![text("b.txt", 2, 0)]);
}

#[test]
fn the_main_checkout_and_a_commit_with_no_branch_are_read_too() {
    let s = Scratch::new("seen-main");
    // No remote: the local `main` is the landing branch, and nothing of it differs.
    let tree = look(&s, &s.root).unwrap().tree;
    assert_eq!((tree.compared_with.as_str(), tree.files.len()), ("main", 0));
    s.with_origin();
    fs::write(s.root.join("b.txt"), "b\n").unwrap();
    s.git(&["add", "b.txt"]);
    s.git(&["commit", "-q", "-m", "on main"]);
    let tree = look(&s, &s.root).unwrap().tree;
    assert_eq!(tree.compared_with, "origin/main");
    assert_eq!(tree.files, vec![text("b.txt", 1, 0)]);
    s.git(&["checkout", "-q", "--detach"]);
    let tree = look(&s, &s.root).unwrap().tree;
    assert_eq!(tree.branch, None);
    assert_eq!(tree.files, vec![text("b.txt", 1, 0)]);
}

#[test]
fn what_is_not_known_is_said_with_why() {
    let s = Scratch::new("seen-unknown");
    let made = worker(&s);
    let elsewhere = s.dir.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    assert_eq!(
        look(&s, &elsewhere).unwrap_err(),
        "its directory is no worktree of the project"
    );
    let then = look(&s, &made).unwrap().files;
    // A limit no run holds.
    let repo = s.repo().with_limit(Duration::ZERO);
    let state = s.dir.join("seen-state");
    let place = Place {
        repo: &repo,
        directory: &made,
        state: &state,
    };
    assert!(matches!(
        seen::since(place, &then).since,
        Since::NotKnown(_)
    ));
    s.git_in(&made, &["checkout", "-q", "--orphan", "empty"]);
    assert_eq!(
        since(&s, &made, &then),
        Since::NotKnown("no commit is checked out")
    );
}

#[test]
fn a_job_reads_only_a_trusted_project() {
    let s = Scratch::new("seen-job");
    let made = worker(&s);
    let (jobs, got) = jobs(&s);
    jobs.see(1, trust(&s.root, &[&s.root]), made.clone());
    let Report::Files {
        token: 1,
        read: Read::Seen(Ok(seen)),
    } = next(&got)
    else {
        panic!("not read");
    };
    assert_eq!(seen.tree.files, vec![text("b.txt", 2, 0)]);
    jobs.since(
        2,
        trust(&s.root, &[&s.root]),
        made.clone(),
        seen.files.clone(),
    );
    let report = next(&got);
    assert!(
        matches!(
            report,
            Report::Files {
                token: 2,
                read: Read::Since(Compared {
                    since: Since::Unchanged,
                    secret: 0
                })
            }
        ),
        "{report:?}"
    );
    // The record of trusted projects no longer holds it.
    jobs.see(3, trust(&s.root, &[]), made.clone());
    let report = next(&got);
    assert!(
        matches!(
            report,
            Report::Files {
                token: 3,
                read: Read::Seen(Err(_))
            }
        ),
        "{report:?}"
    );
    jobs.since(4, trust(&s.root, &[]), made, seen.files);
    let report = next(&got);
    assert!(
        matches!(
            report,
            Report::Files {
                token: 4,
                read: Read::Since(Compared {
                    since: Since::NotKnown(_),
                    ..
                })
            }
        ),
        "{report:?}"
    );
}
