//! A merge forecast (ADR 0287) over temporary repositories: a clean merge and a conflicted one
//! against the landing branch, the repository's objects untouched, a merge driver the
//! configuration names never run, and the landing branch of a repository with no remote.
//!
//! Must not depend on: `app`, `dispatch` or winit; these run the forecast as a listing's job
//! does.

use std::fs;
use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;

use super::super::forecast::{self, Cache, Conflicts, Forecaster};
use super::Scratch;

/// A worktree on `branch` whose one commit writes `text` to `a.txt`.
fn worked(s: &Scratch, branch: &str, text: &str) -> PathBuf {
    let made = s.create(branch).unwrap();
    fs::write(made.path.join("a.txt"), text).unwrap();
    s.git_in(&made.path, &["add", "."]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    made.path
}

/// `main` with one more commit that writes `text` to `a.txt`.
fn main_moves(s: &Scratch, text: &str) {
    fs::write(s.root.join("a.txt"), text).unwrap();
    s.git(&["commit", "-q", "-am", "main"]);
}

/// The files under the repository's object directory.
fn objects(s: &Scratch) -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(&s.root.join(".git/objects"), &mut found);
    found.sort();
    found
}

/// The tip of `branch`.
fn tip(s: &Scratch, branch: &str) -> String {
    let out = s.git(&["rev-parse", &format!("refs/heads/{branch}")]);
    String::from_utf8(out).unwrap().trim().to_owned()
}

#[test]
fn a_branch_is_forecast_clean_or_conflicted_and_the_repository_gains_no_object() {
    let s = Scratch::new("forecast-conflicts");
    s.with_origin();
    worked(&s, "clean", "clean's\n");
    let (repo, cache) = (s.repo(), Cache::default());
    let facts = s.facts();
    let forecaster = Forecaster::new(&repo, &cache, None);
    let clean = forecaster.forecast(&facts, "clean", &tip(&s, "clean"));
    assert_eq!(clean.into.as_deref(), Some("origin/main"));
    assert_eq!(clean.result, Ok(Conflicts::default()));
    // Another branch changes the same line, then main moves on.
    worked(&s, "clash", "clash's\n");
    main_moves(&s, "main's\n");
    s.git(&["push", "-q", "origin", "main"]);
    let before = objects(&s);
    let facts = s.facts();
    let forecaster = Forecaster::new(&repo, &cache, None);
    let clash = forecaster.forecast(&facts, "clash", &tip(&s, "clash"));
    assert_eq!(
        clash.result,
        Ok(Conflicts {
            count: 1,
            files: vec!["a.txt".into()],
        }),
        "{clash:?}"
    );
    assert_eq!(
        objects(&s),
        before,
        "the forecast wrote to the repository's objects"
    );
    // Each run's own object directory is gone.
    let scratch = s.dir.join("state/forecast");
    assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
    // An object git writes is seen: the check above would catch one.
    fs::write(s.dir.join("new"), "new\n").unwrap();
    let new = s.dir.join("new");
    s.git(&["hash-object", "-w", &new.display().to_string()]);
    assert_ne!(objects(&s), before);
}

#[test]
fn a_merge_driver_the_configuration_names_is_never_run() {
    let s = Scratch::new("forecast-driver");
    s.with_origin();
    // Every file merges with the driver `mark`, which would leave a file behind.
    fs::write(s.root.join(".gitattributes"), "* merge=mark\n").unwrap();
    s.git(&["add", ".gitattributes"]);
    s.git(&["commit", "-q", "-m", "attributes"]);
    s.git(&["push", "-q", "origin", "main"]);
    let marker = s.dir.join("driver-ran");
    let driver = format!("touch '{}'; false", marker.display());
    s.git(&["config", "merge.mark.driver", &driver]);
    worked(&s, "clash", "clash's\n");
    main_moves(&s, "main's\n");
    s.git(&["push", "-q", "origin", "main"]);
    let (repo, cache) = (s.repo(), Cache::default());
    let facts = s.facts();
    let forecaster = Forecaster::new(&repo, &cache, None);
    let found = forecaster.forecast(&facts, "clash", &tip(&s, "clash"));
    assert_eq!(found.result, Err(forecast::DRIVER.to_owned()));
    assert!(!marker.exists(), "the merge driver ran");
    // The same merge without the guard runs it: the check above would see it.
    let scratch = PrivateDir::open(s.dir.join("state/forecast")).unwrap();
    let main = tip(&s, "main");
    let _ = forecast::merge_tree(
        &repo,
        &scratch.path().join("probe"),
        &main,
        &tip(&s, "clash"),
    );
    assert!(marker.exists(), "the probe's driver did not run");
}

#[test]
fn with_no_remote_a_branch_is_forecast_against_the_local_landing_branch() {
    let s = Scratch::new("forecast-local");
    worked(&s, "clash", "clash's\n");
    main_moves(&s, "main's\n");
    let (repo, cache) = (s.repo(), Cache::default());
    let facts = s.facts();
    assert_eq!(
        forecast::target(&repo, &facts, None, "clash").as_deref(),
        Some("refs/heads/main")
    );
    // A branch is never forecast against itself.
    assert_eq!(forecast::target(&repo, &facts, None, "main"), None);
    let forecaster = Forecaster::new(&repo, &cache, None);
    let found = forecaster.forecast(&facts, "clash", &tip(&s, "clash"));
    assert_eq!(found.into.as_deref(), Some("main"));
    assert_eq!(found.result.map(|c| c.count), Ok(1));
    // Landing branches set and none there: no landing branch.
    let set = vec!["trunk".to_owned()];
    assert_eq!(forecast::target(&repo, &facts, Some(&set), "clash"), None);
    let none = Forecaster::new(&repo, &cache, Some(set)).forecast(&facts, "clash", "0");
    assert_eq!(none.into, None);
    assert_eq!(none.result, Err("no landing branch".to_owned()));
}
