//! `S` and `C-u S` over real repositories (ADR 0127): what each takes of tracked, untracked,
//! ignored and unmerged files, and of repositories inside this one.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use super::{Laid, Repo, Report, State, View, read, run, state};
use crate::vcs::stage::{self, All};

/// `S`, or `C-u S` with `untracked`, on what `laid` shows.
fn stage_all(state: &mut State, repo: &Repo, laid: &Laid, untracked: bool) -> (Laid, Vec<Report>) {
    let targets = stage::all(&laid.built, All::Stage { untracked }).unwrap();
    run(state, &repo.root, laid, &targets, true, &View::default())
}

/// The index against `HEAD`: a letter and a path a line.
fn staged(repo: &Repo) -> String {
    let out = repo.git(&["diff", "--cached", "--no-renames", "--name-status"]);
    String::from_utf8(out).unwrap()
}

fn said(reports: &[Report]) -> &str {
    let [Report::Ran { said }] = reports else {
        panic!("it ran: {reports:?}");
    };
    said
}

#[test]
fn stage_all_takes_untracked_files_only_when_asked_and_ignored_ones_never() {
    let repo = Repo::new("vcs-stage-all");
    repo.write(".gitignore", b"*.log\n");
    repo.write("changed.txt", b"one\n");
    repo.write("gone.txt", b"gone\n");
    repo.commit("first");
    repo.write("changed.txt", b"two\n");
    std::fs::remove_file(repo.root.join("gone.txt")).unwrap();
    repo.write("new.txt", b"new\n");
    repo.write("dir/deep/new.txt", b"deep\n");
    repo.write("dir/noise.log", b"noise\n");
    let mut state = state(&repo);
    let laid = read(&mut state, &repo.root, &View::default());

    let (laid, reports) = stage_all(&mut state, &repo, &laid, false);
    assert_eq!(said(&reports), "Staged 2 files");
    assert_eq!(staged(&repo), "M\tchanged.txt\nD\tgone.txt\n");
    assert!(stage::all(&laid.built, All::Stage { untracked: false }).is_err());

    // From the start again, with a file made after the status was read: it was not listed.
    repo.git(&["reset", "-q"]);
    let laid = read_again(&repo);
    repo.write("later.txt", b"later\n");
    let (laid, reports) = stage_all(&mut state, &repo, &laid, true);
    assert_eq!(said(&reports), "Staged 4 files");
    assert_eq!(
        staged(&repo),
        "M\tchanged.txt\nA\tdir/deep/new.txt\nD\tgone.txt\nA\tnew.txt\n"
    );

    // With nothing but untracked files left, it stages those.
    let (laid, reports) = stage_all(&mut state, &repo, &laid, true);
    assert_eq!(said(&reports), "Staged a file");
    assert_eq!(
        stage::all(&laid.built, All::Stage { untracked: true }),
        Err("No unstaged changes or untracked files")
    );
}

fn read_again(repo: &Repo) -> Laid {
    read(&mut state(repo), &repo.root, &View::default())
}

#[test]
fn stage_all_leaves_unmerged_paths_with_and_without_the_untracked_files() {
    let repo = Repo::new("vcs-stage-all-unmerged");
    repo.write("a.txt", b"one\n");
    repo.commit("first");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("a.txt", b"side\n");
    repo.commit("from the side");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", b"main\n");
    repo.commit("on main");
    assert!(!repo.git_ran(&["cherry-pick", "side"]).0);
    let mut state = state(&repo);
    let laid = read(&mut state, &repo.root, &View::default());
    for untracked in [false, true] {
        assert!(stage::all(&laid.built, All::Stage { untracked }).is_err());
    }
    repo.write("new.txt", b"new\n");
    let laid = read_again(&repo);
    let (_, reports) = stage_all(&mut state, &repo, &laid, true);
    assert_eq!(said(&reports), "Staged a file");
    let unmerged = repo.git(&["diff", "--name-only", "--diff-filter=U"]);
    assert_eq!(unmerged, b"a.txt\n");
}

#[test]
fn a_repository_inside_goes_in_as_a_link_and_one_with_no_commit_stops_it_all() {
    let repo = Repo::new("vcs-stage-all-nested");
    repo.write("a.txt", b"one\n");
    repo.commit("first");
    repo.write("a.txt", b"two\n");
    repo.git(&["worktree", "add", "-q", "-b", "side", "inner"]);
    let mut state = state(&repo);
    let laid = read(&mut state, &repo.root, &View::default());
    let (_, reports) = stage_all(&mut state, &repo, &laid, true);
    assert_eq!(said(&reports), "Staged 2 files");
    let listed = String::from_utf8(repo.git(&["ls-files", "--stage", "inner"])).unwrap();
    // The commit it is on, none of its files.
    assert!(listed.starts_with("160000 "), "{listed}");
    assert_eq!(listed.lines().count(), 1, "{listed}");

    repo.git(&["reset", "-q"]);
    repo.git(&["init", "-q", "empty"]);
    let laid = read_again(&repo);
    let (_, reports) = stage_all(&mut state, &repo, &laid, true);
    assert!(
        matches!(reports.as_slice(), [Report::Failed { .. }]),
        "{reports:?}"
    );
    assert_eq!(staged(&repo), "");
}

#[cfg(unix)]
#[test]
fn a_file_git_cannot_read_stops_it_all() {
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new("vcs-stage-all-unreadable");
    repo.write("a.txt", b"one\n");
    repo.commit("first");
    repo.write("a.txt", b"two\n");
    repo.write("closed.txt", b"closed\n");
    let closed = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(repo.root.join("closed.txt"), closed).unwrap();
    let mut state = state(&repo);
    let laid = read(&mut state, &repo.root, &View::default());
    let (_, reports) = stage_all(&mut state, &repo, &laid, true);
    let [Report::Failed { why }] = reports.as_slice() else {
        panic!("git refuses: {reports:?}");
    };
    assert!(why.contains("closed.txt"), "{why}");
    assert_eq!(staged(&repo), "");
}
