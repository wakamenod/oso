//! The worktree a pull request's head is checked out in where its branch has another name (ADR
//! 0321, A, as amended), against temporary repositories: told by where the branch goes, by the
//! commits made on it and by its commit alone, and the same from each worktree.
//!
//! Must not depend on: a real `gh` or the network.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::{HeadPlace, Meanwhile, PrFound, PullFrom, Waits};
use super::super::{head_worktree_with, resolve_with};
use super::{Bench, tip};
use crate::git::{GhRepo, Git, PullTarget};
use crate::review::scope::{New, Sides};

/// A pull request #7 whose head branch, `pushed`, no worktree is on.
struct Pushed {
    bench: Bench,
    base: String,
}

impl Pushed {
    fn new(name: &str) -> Pushed {
        let (bench, (_, base, _)) = Bench::branched(name);
        Pushed { bench, base }
    }

    fn git(&self, args: &[&str]) {
        self.bench.repo.git(args);
    }

    fn root(&self) -> PathBuf {
        fs::canonicalize(&self.bench.repo.root).unwrap()
    }

    /// A worktree of that name on a new branch of that name, cut from `from`.
    fn tree(&self, name: &str, from: &str) -> PathBuf {
        let path = self.bench.repo.dir.join(name);
        let text = path.to_str().unwrap();
        self.git(&[
            "worktree",
            "add",
            "-q",
            "--no-track",
            "-b",
            name,
            text,
            from,
        ]);
        fs::canonicalize(path).unwrap()
    }

    /// A commit made in the worktree at `tree`.
    fn commit(&self, tree: &Path, file: &str) -> String {
        fs::write(tree.join(file), file).unwrap();
        let at = tree.to_str().unwrap();
        self.git(&["-C", at, "add", file]);
        self.git(&["-C", at, "commit", "-q", "-m", file]);
        self.tip_of(tree)
    }

    fn tip_of(&self, tree: &Path) -> String {
        let out = (self.bench.repo).git(&["-C", tree.to_str().unwrap(), "rev-parse", "HEAD"]);
        String::from_utf8(out).unwrap().trim().to_owned()
    }

    /// Has `local`'s upstream be `pushed` at `origin`, which is at `head`.
    fn goes(&self, local: &str, head: &str) {
        self.git(&["update-ref", "refs/remotes/origin/pushed", head]);
        self.git(&["config", "remote.origin.url", "https://github.com/o/r.git"]);
        let fetch = "+refs/heads/*:refs/remotes/origin/*";
        self.git(&["config", "remote.origin.fetch", fetch]);
        self.git(&["config", &format!("branch.{local}.remote"), "origin"]);
        let merge = format!("branch.{local}.merge");
        self.git(&["config", &merge, "refs/heads/pushed"]);
    }

    /// Forgets what every branch's past was.
    fn no_reflogs(&self) {
        self.git(&["reflog", "expire", "--expire=now", "--all"]);
        let logs = self.bench.repo.root.join(".git/logs/refs/heads");
        let _ = fs::remove_dir_all(logs);
    }

    /// Where #7, at `head` on `branch`, is checked out, and what a review of it shows, both asked
    /// in the worktree at `root`.
    fn asked(&self, root: &Path, head: &str, branch: &str) -> (HeadPlace, (Sides, PrFound)) {
        self.bench.answer(7, &self.base, head, branch, false);
        let git = Git::new(root, &self.bench.hooks).unwrap();
        let gh = self.bench.gh();
        let target = PullTarget {
            github: GhRepo::from_url("https://github.com/o/r.git", None).unwrap(),
            branch: git.line(&["symbolic-ref", "--quiet", "--short", "HEAD"]),
            remote: "origin".into(),
        };
        let from = PullFrom {
            gh: &gh,
            cwd: &self.bench.hooks,
            target: &target,
        };
        let mut tell = |_: Meanwhile<'_>| true;
        let mut waits = Waits {
            stop: &|| false,
            tell: &mut tell,
        };
        let place = head_worktree_with(&git, &from, 7, &mut waits).unwrap();
        let review = resolve_with(&git, &from, 7, &mut None, &mut waits).unwrap();
        (place, review)
    }

    /// Checks that #7 at `head` on `pushed` is found at `tree`, asked in the main checkout, and
    /// then in `tree` itself, whose review shows the work tree and says `by_commit`.
    fn found_at(&self, tree: &Path, head: &str, by_commit: bool) {
        let at = HeadPlace::At(tree.to_owned());
        let (place, (sides, found)) = self.asked(&self.root(), head, "pushed");
        assert_eq!(place, at, "from the main checkout");
        assert_eq!(found.worktree.as_deref(), Some(tree));
        assert!(!found.head_checked_out);
        assert_eq!(sides.new, New::Tree(super::id(head)));
        let (place, (sides, found)) = self.asked(tree, head, "pushed");
        assert_eq!(place, at, "from the worktree itself");
        assert_eq!(found.worktree.as_deref(), Some(tree));
        assert!(found.head_checked_out);
        assert_eq!(found.by_commit, by_commit);
        assert_eq!(sides.new, New::WorkTree { untracked: true });
    }

    /// Checks that #7 at `head` on `branch` is found in none, for the reason `why`, asked in the
    /// main checkout.
    fn found_in_none(&self, head: &str, branch: &str, why: &HeadPlace) {
        self.tied_in_none(head, branch, why, None);
    }

    /// [`Pushed::found_in_none`], the worktree tied to the head branch being `tied`.
    fn tied_in_none(&self, head: &str, branch: &str, why: &HeadPlace, tied: Option<&Path>) {
        let (place, (sides, found)) = self.asked(&self.root(), head, branch);
        assert_eq!(place, *why);
        assert_eq!(found.worktree, None);
        assert!(!found.head_checked_out);
        assert_eq!(found.tied.as_deref(), tied);
        assert_eq!(sides.new, New::Tree(super::id(head)));
    }
}

/// Pushed as `git push origin fix:pushed`: nothing but the reflog says whose it is. A branch just
/// cut from it to stack on is at the same commit, and one with work on it holds it.
#[test]
fn a_branch_that_made_the_head_is_its_worktree_not_one_stacked_on_it() {
    let pushed = Pushed::new("place-made");
    let fix = pushed.tree("fix", "main~1");
    let head = pushed.commit(&fix, "fix.txt");
    pushed.found_at(&fix, &head, false);
    pushed.tree("next", "fix");
    let later = pushed.tree("later", "fix");
    pushed.commit(&later, "later.txt");
    pushed.found_at(&fix, &head, false);
    // With commits not pushed yet on it, before the one still at the head.
    pushed.commit(&fix, "more.txt");
    pushed.found_at(&fix, &head, false);
}

/// Where the branch goes says it with no reflog; once it was rebased and not pushed, it is said
/// not to hold the head.
#[test]
fn a_branch_that_goes_to_the_head_branch_is_its_worktree() {
    let pushed = Pushed::new("place-goes");
    let fix = pushed.tree("fix", "main~1");
    let head = pushed.commit(&fix, "fix.txt");
    pushed.tree("next", "fix");
    pushed.goes("fix", &head);
    pushed.no_reflogs();
    pushed.found_at(&fix, &head, false);
    // `next` is at that commit too, but `fix` goes there.
    let text = fix.to_str().unwrap();
    pushed.git(&["-C", text, "commit", "-q", "--amend", "-m", "again"]);
    pushed.no_reflogs();
    let next = pushed.bench.repo.dir.join("next");
    pushed.git(&["worktree", "remove", "-f", next.to_str().unwrap()]);
    // Its file is still the one `RET` compares (ADR 0321, "A tied worktree's file").
    pushed.tied_in_none(&head, "pushed", &HeadPlace::NotHeld, Some(&fix));
}

/// A branch rebased and not pushed yet, which neither has the head branch's name nor goes there,
/// is tied by the commits made on it: no worktree holds the head, and its file is the one `RET`
/// compares (ADR 0321, "A tied worktree's file"). Two tied alike name none.
#[test]
fn a_branch_rebased_and_not_pushed_is_tied_by_the_commits_made_on_it() {
    let pushed = Pushed::new("place-rebased");
    let fix = pushed.tree("fix", "main~1");
    let head = pushed.commit(&fix, "fix.txt");
    let text = fix.to_str().unwrap();
    pushed.git(&["-C", text, "rebase", "-q", "main"]);
    pushed.tied_in_none(&head, "pushed", &HeadPlace::Nowhere, Some(&fix));
    // A worktree of the head branch's name, behind, comes first.
    let named = pushed.tree("pushed", "main~1");
    pushed.tied_in_none(&head, "pushed", &HeadPlace::NotHeld, Some(&named));
    pushed.git(&["worktree", "remove", "-f", named.to_str().unwrap()]);
    pushed.git(&["branch", "-D", "pushed"]);
    // Another branch that made the head too: neither is taken.
    let again = pushed.tree("again", "main~1");
    let at = again.to_str().unwrap();
    pushed.git(&[
        "update-ref",
        "-m",
        "commit: fix.txt",
        "refs/heads/again",
        &head,
    ]);
    pushed.git(&["-C", at, "reset", "-q", "--hard", &head]);
    pushed.git(&["-C", at, "commit", "-q", "--amend", "-m", "again"]);
    pushed.tied_in_none(&head, "pushed", &HeadPlace::Nowhere, None);
}

/// A branch cut from the pull request's has it as its upstream, and did not make it.
#[test]
fn a_branch_cut_from_the_head_branch_does_not_go_there() {
    let pushed = Pushed::new("place-cut");
    let head = tip(&pushed.bench.repo, "feature");
    pushed.goes("feature", &head);
    let path = pushed.bench.repo.dir.join("stacked");
    let text = path.to_str().unwrap();
    let add = ["worktree", "add", "-q", "--track", "-b", "stacked", text];
    pushed.git(&[add.as_slice(), &["origin/pushed"]].concat());
    pushed.git(&["branch", "-D", "feature"]);
    let stacked = fs::canonicalize(&path).unwrap();
    // At the head, told by its commit alone; past it, not at all.
    pushed.found_at(&stacked, &head, true);
    pushed.commit(&stacked, "own.txt");
    pushed.found_in_none(&head, "pushed", &HeadPlace::Nowhere);
}

/// One worktree at the commit, on no branch or on one nothing ties, is taken; two are not.
#[test]
fn the_commit_alone_tells_it_where_one_worktree_is_there() {
    let pushed = Pushed::new("place-commit");
    let head = tip(&pushed.bench.repo, "feature");
    let path = pushed.bench.repo.dir.join("detached");
    let text = path.to_str().unwrap();
    pushed.git(&["worktree", "add", "-q", "--detach", text, "feature"]);
    let detached = fs::canonicalize(&path).unwrap();
    pushed.found_at(&detached, &head, true);
    pushed.tree("other", "feature");
    pushed.found_in_none(&head, "pushed", &HeadPlace::Several);
    // Past the commit, nothing says it is the pull request's.
    pushed.git(&["worktree", "remove", "-f", text]);
    let other = fs::canonicalize(pushed.bench.repo.dir.join("other")).unwrap();
    pushed.commit(&other, "own.txt");
    pushed.found_in_none(&head, "pushed", &HeadPlace::Nowhere);
}

/// The branch it merges into, at the head once it was merged by a fast-forward, is not its
/// worktree; nor is each worktree just cut from a main line that is the head.
#[test]
fn a_main_line_at_the_head_is_not_its_worktree() {
    let pushed = Pushed::new("place-main");
    pushed.no_reflogs();
    pushed.found_in_none(&pushed.base, "pushed", &HeadPlace::Nowhere);
    let cut = pushed.tree("cut", "main");
    pushed.found_at(&cut, &pushed.base, true);
    pushed.found_in_none(&pushed.base, "develop", &HeadPlace::Nowhere);
    pushed.git(&["config", "remote.origin.url", "https://github.com/o/r.git"]);
    pushed.git(&["update-ref", "refs/remotes/origin/trunk", "main"]);
    let names = ["refs/remotes/origin/HEAD", "refs/remotes/origin/trunk"];
    pushed.git(&["symbolic-ref", names[0], names[1]]);
    pushed.found_in_none(&pushed.base, "trunk", &HeadPlace::Nowhere);
}

/// A worktree on a branch of the head branch's name that is behind gives way to the one whose
/// branch made the head.
#[test]
fn a_branch_of_its_name_that_is_behind_gives_way() {
    let pushed = Pushed::new("place-behind");
    let behind = pushed.tree("pushed", "main~1");
    let fix = pushed.tree("fix", "main~1");
    let head = pushed.commit(&fix, "fix.txt");
    pushed.found_at(&fix, &head, false);
    // Once it holds the head, the name comes first.
    pushed.git(&["-C", behind.to_str().unwrap(), "merge", "-q", "fix"]);
    pushed.found_at(&behind, &head, false);
}

/// The main checkout counts as any other worktree.
#[test]
fn the_main_checkout_s_branch_pushed_under_another_name_is_it() {
    let pushed = Pushed::new("place-root");
    pushed.git(&["checkout", "-q", "-b", "fix"]);
    let root = pushed.root();
    let head = pushed.commit(&root, "fix.txt");
    let (place, (sides, found)) = pushed.asked(&root, &head, "pushed");
    assert_eq!(place, HeadPlace::At(root.clone()));
    assert!(found.head_checked_out && !found.by_commit);
    assert_eq!(sides.new, New::WorkTree { untracked: true });
    let side = pushed.tree("side", "main");
    let (place, _) = pushed.asked(&side, &head, "pushed");
    assert_eq!(place, HeadPlace::At(root));
}
