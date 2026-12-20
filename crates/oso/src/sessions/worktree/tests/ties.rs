//! Which worktree an open pull request is tied to when its head branch has another name there
//! (ADR 0243, as amended), against real git: by where a branch goes, by the commits it made, and
//! what is never tied: a branch only cut from the pull request's, a main line, a worktree no
//! space holds, or one on no branch.
//!
//! Must not depend on: `app`, `dispatch`, winit or a real `gh`; these run git as a job does.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use oso_platform::process::Executable;

use super::super::git::OpenPull;
use super::super::jobs::Report;
use super::super::open_pulls::tie::{self, Tie};
use super::Scratch;
use super::jobs::jobs;
use crate::git::Gh;
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;
use crate::vcs::pr::Counts;

/// An open pull request of `branch`, at `head`.
fn open(number: u64, branch: &str, head: &str) -> OpenPull {
    OpenPull {
        number,
        branch: branch.to_owned(),
        head: Some(head.to_owned()),
        title: String::new(),
        draft: false,
        review: None,
        counts: Counts::default(),
    }
}

fn tied(number: u64, worktree: &Path) -> Vec<Tie> {
    vec![Tie {
        number,
        worktrees: vec![worktree.to_owned()],
    }]
}

impl Scratch {
    /// A repository whose `origin` has `main`.
    fn pushing(name: &str) -> Scratch {
        let s = Scratch::new(name);
        s.with_origin();
        s
    }

    /// A linked worktree on the new branch `branch`, made from `base`.
    fn linked(&self, branch: &str, base: &str) -> PathBuf {
        let path = self.dir.join(branch.replace('/', "-"));
        let place = path.to_str().unwrap();
        self.git(&["worktree", "add", "-q", "-b", branch, place, base]);
        path
    }

    /// The commit `what` names in `dir`.
    fn id(&self, dir: &Path, what: &str) -> String {
        let out = self.git_in(dir, &["rev-parse", what]);
        String::from_utf8(out).unwrap().trim().to_owned()
    }

    /// A commit of its own in `dir`.
    fn work(&self, dir: &Path, message: &str) -> String {
        self.git_in(dir, &["commit", "-q", "--allow-empty", "-m", message]);
        self.id(dir, "HEAD")
    }

    /// The worktrees as the tree lists them.
    fn tree(&self) -> Vec<Worktree> {
        (self.repo().worktrees().unwrap().into_iter().enumerate())
            .map(|(at, listed)| Worktree {
                path: listed.path,
                branch: listed.branch,
                commit: listed.head,
                primary: at == 0,
                ..Worktree::default()
            })
            .collect()
    }

    /// The ties of `open` with every linked worktree held by a space.
    fn ties(&self, open: &[OpenPull]) -> Vec<Tie> {
        let listed = self.tree();
        let asked = ReadAsked {
            held: (listed.iter().skip(1)).map(|w| w.path.clone()).collect(),
            ..ReadAsked::default()
        };
        tie::read(&self.repo(), ("origin", None), &asked, open, &listed)
    }
}

#[test]
fn work_pushed_under_another_name_is_its_worktree_s_by_its_commit() {
    let s = Scratch::pushing("tie-commit");
    let w = s.linked("rebase/x", "main");
    let pushed = s.work(&w, "work");
    s.git_in(&w, &["push", "-q", "origin", "rebase/x:feat/x-v2"]);
    let pull = [open(7, "feat/x-v2", &pushed)];
    assert_eq!(s.ties(&pull), tied(7, &w));
    // Committed to since, then rewritten, before the first read: the branch made that commit.
    s.work(&w, "more");
    assert_eq!(s.ties(&pull), tied(7, &w));
    s.git_in(&w, &["reset", "-q", "--hard", "main"]);
    assert_eq!(s.ties(&pull), tied(7, &w));
    // A head no branch here has, as one pushed from elsewhere.
    assert!(s.ties(&[open(7, "feat/x-v2", &"a".repeat(40))]).is_empty());
}

#[test]
fn a_rebased_branch_is_tied_by_what_the_rebase_made() {
    let s = Scratch::pushing("tie-rebase");
    let w = s.linked("rebase/x", "main");
    s.work(&w, "work");
    s.work(&s.root, "main moves on");
    let main = s.id(&s.root, "main");
    s.git_in(&w, &["rebase", "-q", "main"]);
    let rebased = s.id(&w, "HEAD");
    assert_eq!(s.ties(&[open(7, "x-v2", &rebased)]), tied(7, &w));
    // One with no work of its own is only moved to what it was rebased onto.
    let idle = s.linked("idle", "main~1");
    s.git_in(&idle, &["rebase", "-q", "main"]);
    s.work(&idle, "later");
    assert!(s.ties(&[open(8, "other", &main)]).is_empty());
}

#[test]
fn an_upstream_or_a_push_target_ties_it_whatever_its_commit() {
    let elsewhere = "b".repeat(40);
    let s = Scratch::pushing("tie-upstream");
    let w = s.linked("fix", "main");
    s.work(&w, "work");
    s.git_in(&w, &["push", "-q", "-u", "origin", "fix:fix-v2"]);
    let pull = [open(7, "fix-v2", &elsewhere)];
    assert_eq!(s.ties(&pull), tied(7, &w));
    // Its own name's pull request is its own: the other is another's work.
    let both = [open(8, "fix", &elsewhere), open(7, "fix-v2", &elsewhere)];
    assert!(s.ties(&both).is_empty());
    // Two branches go there: no telling which.
    let second = s.linked("fix-again", "main");
    s.git_in(&second, &["branch", "-q", "-u", "origin/fix-v2"]);
    assert!(s.ties(&pull).is_empty());

    let s = Scratch::pushing("tie-push-target");
    let w = s.linked("fix", "main");
    s.work(&w, "work");
    let spec = "refs/heads/*:refs/heads/me/*";
    s.git(&["config", "remote.origin.push", spec]);
    assert_eq!(s.ties(&[open(7, "me/fix", &elsewhere)]), tied(7, &w));
}

#[test]
fn a_branch_only_cut_from_the_pull_request_s_is_not_tied() {
    let s = Scratch::pushing("tie-cut");
    let release = s.work(&s.root, "release");
    s.git(&["push", "-q", "origin", "HEAD:release/x"]);
    // git gives a branch cut from a remote's that one as its upstream.
    let w = s.linked("work", "origin/release/x");
    assert_eq!(s.id(&w, "@{upstream}"), release);
    assert!(s.ties(&[open(7, "release/x", &release)]).is_empty());
    s.work(&w, "its own");
    assert!(s.ties(&[open(7, "release/x", &release)]).is_empty());
    // Brought up to date with it, with no work of its own.
    let idle = s.linked("idle", "origin/release/x");
    let later = s.work(&s.root, "release moves on");
    s.git(&["push", "-q", "origin", "HEAD:release/x"]);
    s.git_in(&idle, &["merge", "-q", "--ff-only", "origin/release/x"]);
    assert_eq!(s.id(&idle, "HEAD"), later);
    assert!(s.ties(&[open(7, "release/x", &later)]).is_empty());
    // Stacked on another worktree's branch, not committed to yet: that one's.
    let below = s.linked("below", "main");
    let made = s.work(&below, "below");
    s.linked("above", "below");
    assert_eq!(s.ties(&[open(9, "below-v2", &made)]), tied(9, &below));
}

#[test]
fn a_branch_cut_from_the_pull_request_s_and_pushed_there_is_tied() {
    let s = Scratch::pushing("tie-cut-pushed");
    s.git(&["push", "-q", "origin", "main:feat/x"]);
    let w = s.linked("work", "origin/feat/x");
    let pushed = s.work(&w, "work");
    s.git_in(&w, &["push", "-q", "origin", "work:feat/x"]);
    s.work(&w, "not pushed");
    assert_eq!(s.ties(&[open(7, "feat/x", &pushed)]), tied(7, &w));
}

#[test]
fn a_main_line_s_pull_request_is_no_worktree_s() {
    let s = Scratch::pushing("tie-main");
    let w = s.linked("work", "main");
    let made = s.work(&w, "work");
    s.git_in(&w, &["push", "-q", "-u", "origin", "work:develop"]);
    s.git_in(&w, &["push", "-q", "origin", "work:main"]);
    assert!(s.ties(&[open(7, "main", &made)]).is_empty());
    assert!(s.ties(&[open(7, "develop", &made)]).is_empty());
    // A landing branch set for the repository is one too.
    let listed = s.tree();
    let asked = ReadAsked {
        held: vec![w.clone()],
        ..ReadAsked::default()
    };
    s.git_in(&w, &["push", "-q", "origin", "work:live"]);
    let pull = [open(7, "live", &made)];
    let read = |landing| tie::read(&s.repo(), ("origin", landing), &asked, &pull, &listed);
    let set = ["live".to_owned()];
    assert!(read(Some(&set[..])).is_empty());
    assert_eq!(read(None), tied(7, &w));
}

#[test]
fn a_branch_checked_out_anywhere_keeps_its_pull_request_by_name() {
    let s = Scratch::pushing("tie-claimed");
    let w = s.linked("work", "main");
    let made = s.work(&w, "work");
    let pull = [open(7, "side", &made)];
    assert_eq!(s.ties(&pull), tied(7, &w));
    // The main checkout is on it: no space's (Q4).
    s.git(&["switch", "-q", "-c", "side"]);
    assert!(s.ties(&pull).is_empty());
}

#[test]
fn only_a_held_worktree_on_a_branch_is_tied_and_one_known_is_not_looked_for() {
    let s = Scratch::pushing("tie-held");
    let w = s.linked("work", "main");
    let made = s.work(&w, "work");
    let pull = [open(7, "side", &made)];
    let listed = s.tree();
    let read = |asked: ReadAsked| tie::read(&s.repo(), ("origin", None), &asked, &pull, &listed);
    assert!(read(ReadAsked::default()).is_empty());
    let held = vec![w.clone()];
    let known = ReadAsked {
        held: held.clone(),
        open: vec![7],
        ..ReadAsked::default()
    };
    assert!(read(known).is_empty());
    let asked = ReadAsked {
        held,
        ..ReadAsked::default()
    };
    assert_eq!(read(asked), tied(7, &w));
    // The main checkout at the commit, and a worktree on no branch there.
    s.git(&["merge", "-q", "--ff-only", "work"]);
    s.git_in(&w, &["switch", "-q", "--detach"]);
    assert!(s.ties(&pull).is_empty());
}

#[test]
fn another_remote_s_branch_is_not_the_pull_request_s() {
    let s = Scratch::pushing("tie-remote");
    let url = s.dir.join("origin.git");
    s.git(&["remote", "add", "fork", url.to_str().unwrap()]);
    let w = s.linked("fix", "main");
    s.work(&w, "work");
    s.git_in(&w, &["push", "-q", "-u", "fork", "fix:fix-v2"]);
    assert!(s.ties(&[open(7, "fix-v2", &"c".repeat(40))]).is_empty());
}

#[test]
fn the_tree_s_read_reports_a_tie_with_the_list_it_asked_the_commits_of() {
    let s = Scratch::pushing("tie-read");
    let w = s.linked("work", "main");
    let made = s.work(&w, "work");
    s.git(&["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    let script = s.dir.join("gh-heads");
    // It answers only a list that asks for the head commits.
    let text = format!(
        r#"#!/bin/sh
case "$*" in 'pr list '*headRefOid*) printf '%s' '[{{"number":7,"title":"Side","headRefName":"side","headRefOid":"{made}","isDraft":false,"isCrossRepository":false}}]' ;;
*) exit 1 ;;
esac
"#
    );
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let gh = Gh::at(Executable::absolute(script).unwrap());
    let asked = ReadAsked {
        held: vec![w.clone()],
        ..ReadAsked::default()
    };
    let (jobs, _) = jobs(&s);
    let (sent, got) = mpsc::channel();
    let send = |report| sent.send(report).unwrap();
    jobs.read_pulls_with(&s.repo(), gh, (&s.root, &asked, &s.tree()), &send);
    let Report::TreePulls { read: Ok(read), .. } = got.recv().unwrap() else {
        panic!("the list comes first");
    };
    assert_eq!(read.ties, tied(7, &w));
}

/// The numbers each `TreePulls` of a read gave with a tie, and what its stand-in `gh` was asked:
/// 100 open ones of others, and for `--author @me` #7 of `side` at `made`, or a failure if none.
fn read_past_the_newest(
    s: &Scratch,
    made: Option<&str>,
    lacking: Vec<PathBuf>,
) -> (Vec<Vec<Tie>>, String) {
    let others: Vec<String> = (101..=200)
        .map(|n| format!(r#"{{"number":{n},"title":"T","headRefName":"b{n}","headRefOid":"{}","isDraft":false,"isCrossRepository":false}}"#, "c".repeat(40)))
        .collect();
    let mine = made.map_or_else(
        || "exit 1".to_owned(),
        |made| format!(r#"printf '%s' '[{{"number":7,"title":"Side","headRefName":"side","headRefOid":"{made}","isDraft":false,"isCrossRepository":false}}]'"#),
    );
    let script = s.dir.join("gh-many");
    let text = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$0.asked\"\ncase \"$*\" in\n'pr list '*'--author @me'*) {mine} ;;\n'pr list '*) printf '%s' '[{}]' ;;\n*) exit 1 ;;\nesac\n",
        others.join(",")
    );
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let gh = Gh::at(Executable::absolute(&script).unwrap());
    let asked = ReadAsked {
        held: lacking.clone(),
        lacking,
        ..ReadAsked::default()
    };
    let (jobs, _) = jobs(s);
    let (sent, got) = mpsc::channel();
    let send = |report| sent.send(report).unwrap();
    jobs.read_pulls_with(&s.repo(), gh, (&s.root, &asked, &s.tree()), &send);
    let ties = (got.try_iter())
        .filter_map(|report| match report {
            Report::TreePulls { read: Ok(read), .. } => {
                assert!(read.full && read.open.len() >= 100);
                Some(read.ties)
            }
            _ => None,
        })
        .collect();
    let log = fs::read_to_string(s.dir.join("gh-many.asked")).unwrap();
    (ties, log)
}

#[test]
fn a_full_list_is_read_further_for_a_worktree_with_none() {
    let s = Scratch::pushing("tie-past");
    let w = s.linked("work", "main");
    let made = s.work(&w, "work");
    let url = ["remote", "set-url", "origin", "https://github.com/o/r.git"];
    s.git(&url);
    let mine = |log: &str| log.lines().filter(|l| l.contains("--author @me")).count();

    // The list comes first, then again with the one found.
    let (ties, log) = read_past_the_newest(&s, Some(&made), vec![w.clone()]);
    assert_eq!(ties, [Vec::new(), tied(7, &w)]);
    assert_eq!(mine(&log), 1, "{log}");
    // A failure leaves the list as it came.
    let (ties, log) = read_past_the_newest(&s, None, vec![w.clone()]);
    assert_eq!(ties, [Vec::new()]);
    assert_eq!(mine(&log), 2, "{log}");
    // With none lacking, or only one on a main line, it is not asked again.
    let (ties, log) = read_past_the_newest(&s, Some(&made), Vec::new());
    assert_eq!((ties.len(), mine(&log)), (1, 2), "{log}");
    let develop = s.linked("develop", "main");
    s.git(&["update-ref", "refs/remotes/origin/develop", "develop"]);
    let (ties, log) = read_past_the_newest(&s, Some(&made), vec![develop]);
    assert_eq!((ties.len(), mine(&log)), (1, 2), "{log}");
}
