//! An orchestrator's removal the person's configuration lets go unasked (ADR 0331): landed or
//! not, its uncommitted and untracked files saved as a patch under oso's state directory just
//! before git removes the worktree, and nothing removed when they cannot be saved whole.
//!
//! Must not depend on: `app`, `dispatch` or winit; these ask the jobs as the app does, and read
//! their reports.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::checks::HostedSession;
use super::super::jobs::{Asked, Report, Snapshot};
use super::super::patch::{self, Saved};
use super::Scratch;
use super::jobs::{jobs, next, trust};

/// A worktree on `branch` not landed, with a commit of its own, a changed tracked file, a new
/// text and a new binary file, and one git ignores.
fn dirty(s: &Scratch, branch: &str) -> PathBuf {
    s.with_origin();
    let made = s.create(branch).unwrap().path;
    fs::write(made.join("b.txt"), "b\n").unwrap();
    s.git_in(&made, &["add", "b.txt"]);
    s.git_in(&made, &["commit", "-q", "-m", "work"]);
    fs::write(made.join("a.txt"), "a changed\n").unwrap();
    fs::create_dir(made.join("new")).unwrap();
    fs::write(made.join("new/c.txt"), "c\n").unwrap();
    fs::write(made.join("new/d.bin"), [0u8, 159, 146, 150, 255]).unwrap();
    fs::create_dir(made.join("target")).unwrap();
    fs::write(made.join("target/out"), "built\n").unwrap();
    made
}

/// What a saving removal of `path` ended with, its app's clearing said to go on.
fn saving_removal(s: &Scratch, path: &Path, snapshot: Snapshot) -> Report {
    let (jobs, got) = jobs(s);
    jobs.remove(
        1,
        trust(&s.root, &[&s.root]),
        path.to_owned(),
        snapshot,
        Asked::Saving,
    );
    loop {
        match next(&got) {
            Report::Clear { go, .. } => go.proceed(),
            Report::MergedPull { .. } => {}
            report => return report,
        }
    }
}

/// The patches kept under the jobs' state directory.
fn patches(s: &Scratch) -> Vec<PathBuf> {
    let dir = s.dir.join("job-state").join(patch::DIRECTORY);
    let Ok(repos) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for repo in repos.flatten() {
        for file in fs::read_dir(repo.path()).unwrap().flatten() {
            found.push(file.path());
        }
    }
    found
}

#[test]
fn a_saving_removal_keeps_uncommitted_and_untracked_files_in_a_patch_and_the_branch() {
    let s = Scratch::new("saving");
    let made = dirty(&s, "open-work");
    let report = saving_removal(&s, &made, Snapshot::default());
    let Report::Removed {
        result: Ok(ignored),
        saved: Some(saved),
        ..
    } = report
    else {
        panic!("{report:?}");
    };
    assert!(!made.exists(), "the worktree went, unlanded and dirty");
    assert_eq!(ignored, vec![PathBuf::from("target/")], "listed as today");
    assert!(
        !s.git(&["branch", "--list", "open-work"]).is_empty(),
        "the branch is kept"
    );
    let Saved {
        path,
        bytes,
        files,
        branch,
    } = saved;
    assert_eq!((files, branch.as_deref()), (3, Some("open-work")));
    assert_eq!(patches(&s), vec![path.clone()]);
    assert!(
        path.starts_with(s.dir.join("job-state/worktree-patches/repo")),
        "{path:?}"
    );
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("open-work-") && name.ends_with("Z.patch"),
        "{name}"
    );
    let meta = fs::metadata(&path).unwrap();
    assert_eq!(meta.len(), bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
    let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
    assert!(
        text.starts_with("oso saved the uncommitted changes"),
        "{text}"
    );
    assert!(text.contains("branch open-work"), "{text}");
    assert!(!text.contains("built"), "nothing git ignores is in it");
    // It applies at the branch's tip, giving back each file whole.
    let again = s.dir.join("again");
    s.git(&[
        "worktree",
        "add",
        "-q",
        again.to_str().unwrap(),
        "open-work",
    ]);
    s.git_in(&again, &["apply", "--binary", path.to_str().unwrap()]);
    assert_eq!(
        fs::read_to_string(again.join("a.txt")).unwrap(),
        "a changed\n"
    );
    assert_eq!(fs::read_to_string(again.join("new/c.txt")).unwrap(), "c\n");
    assert_eq!(
        fs::read(again.join("new/d.bin")).unwrap(),
        [0u8, 159, 146, 150, 255]
    );
}

#[test]
fn a_clean_worktree_not_landed_goes_with_no_patch() {
    let s = Scratch::new("saving-clean");
    s.with_origin();
    let made = s.create("clean-open").unwrap().path;
    fs::write(made.join("b.txt"), "b\n").unwrap();
    s.git_in(&made, &["add", "b.txt"]);
    s.git_in(&made, &["commit", "-q", "-m", "work"]);
    match saving_removal(&s, &made, Snapshot::default()) {
        Report::Removed {
            result: Ok(_),
            saved: None,
            ..
        } => {}
        other => panic!("{other:?}"),
    }
    assert!(!made.exists());
    assert!(patches(&s).is_empty(), "nothing to save");
}

#[test]
fn an_unasked_removal_without_the_setting_still_refuses_uncommitted_files() {
    let s = Scratch::new("unasked-dirty");
    let made = dirty(&s, "kept-work");
    let (jobs, got) = jobs(&s);
    jobs.remove(
        1,
        trust(&s.root, &[&s.root]),
        made.clone(),
        Snapshot::default(),
        Asked::Unasked,
    );
    match next(&got) {
        Report::Removed {
            result: Err(why),
            saved: None,
            ..
        } => assert!(why.contains("not committed"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(made.join("new/c.txt").is_file(), "nothing was removed");
    assert!(patches(&s).is_empty());
}

#[test]
fn a_secret_file_stops_a_saving_removal_before_any_session_is_stopped() {
    let s = Scratch::new("saving-secret");
    let made = dirty(&s, "with-key");
    fs::write(made.join("id_ed25519"), "key\n").unwrap();
    let (jobs, got) = jobs(&s);
    jobs.remove(
        1,
        trust(&s.root, &[&s.root]),
        made.clone(),
        Snapshot::default(),
        Asked::Saving,
    );
    // No `Clear`: the app stops no session for a removal that cannot go on.
    match next(&got) {
        Report::Removed {
            result: Err(why),
            saved: None,
            ..
        } => {
            assert!(why.contains("not committed"), "{why}");
            assert!(why.contains("id_ed25519 may hold secrets"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    assert!(made.join("id_ed25519").is_file(), "nothing was removed");
    assert!(patches(&s).is_empty(), "no secret is copied");
    let left = s.dir.join("job-state/worktree-patch-scratch");
    assert_eq!(
        fs::read_dir(left).unwrap().count(),
        0,
        "the build's directory went"
    );
}

#[test]
fn a_saving_removal_still_refuses_a_busy_session_and_an_unsaved_buffer() {
    let s = Scratch::new("saving-busy");
    let made = dirty(&s, "busy-work");
    let working = HostedSession {
        directory: made.clone(),
        name: "worker".to_owned(),
        pid: Some(1),
        settled: false,
        review: false,
        stale_screen: false,
    };
    let refused = |snapshot: Snapshot| match saving_removal(&s, &made, snapshot) {
        Report::Removed {
            result: Err(why), ..
        } => why,
        other => panic!("{other:?}"),
    };
    let busy = Snapshot {
        sessions: vec![working],
        ..Snapshot::default()
    };
    let why = refused(busy);
    assert!(why.contains("worker"), "{why}");
    let unsaved = Snapshot {
        unsaved: vec![made.join("a.txt")],
        ..Snapshot::default()
    };
    let why = refused(unsaved);
    assert!(why.contains("unsaved"), "{why}");
    assert!(made.join("new/c.txt").is_file(), "nothing was removed");
    assert!(patches(&s).is_empty());
}

#[test]
fn a_patch_past_its_limit_is_not_built() {
    let s = Scratch::new("saving-large");
    let made = dirty(&s, "large-work");
    let state = s.dir.join("job-state");
    let why = patch::build(&s.repo(), &made, &state, 64).unwrap_err();
    assert!(why.contains("larger than"), "{why}");
    let built = patch::build(&s.repo(), &made, &state, patch::MAX_PATCH).unwrap();
    assert_eq!(built.files, 3);
}
