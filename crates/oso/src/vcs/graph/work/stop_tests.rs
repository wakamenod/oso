//! A graph's read given up on (ADR 0127, step 4c): `Git::output_until` kills git once the read
//! is replaced, long before its limit, and a run not given up on goes on as before.
//!
//! Must not depend on: the app, a repository or the person's git; a script stands in for git.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use oso_platform::process::Executable;

use crate::git::{Git, GitError};
use crate::review::tests::{StandIns, scratch_dir};

/// A stand-in git that writes `out` and, given `wait`, then waits long, as a search over a
/// large history does.
const GIT: &str =
    "#!/bin/sh\nprintf out\ncase \" $* \" in *\" wait \"*) exec sleep 30 ;; esac\nexit 0\n";

/// Far past what a stop takes, and short of the stand-in's wait.
const ROOM: Duration = Duration::from_secs(20);

fn git(name: &str) -> (Git, std::path::PathBuf, StandIns) {
    let dir = scratch_dir(name);
    let stand_ins = StandIns::hold();
    let link = dir.join("git");
    stand_ins.link("slow-git", GIT, &link);
    let hooks = dir.join("hooks");
    fs::create_dir(&hooks).unwrap();
    let git = Git::new(&dir, &hooks)
        .unwrap()
        .with_executable(Executable::absolute(link).unwrap())
        .with_limit(ROOM);
    (git, dir, stand_ins)
}

#[test]
fn a_run_given_up_on_is_killed_long_before_its_limit() {
    let (git, dir, _stand_ins) = git("git-run-stopped");
    let start = Instant::now();
    let stopped = || start.elapsed() > Duration::from_millis(300);
    let out = git.output_until(&[OsStr::new("wait")], &[], 1024, &stopped);
    let said = match &out {
        Ok(_) => "it ran to its end".to_owned(),
        Err(e) => e.to_string(),
    };
    assert!(matches!(out, Err(GitError::Stopped)), "{said}");
    assert!(start.elapsed() < ROOM / 2, "{:?}", start.elapsed());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_run_not_given_up_on_gives_its_output() {
    let (git, dir, _stand_ins) = git("git-run-not-stopped");
    let out = git
        .output_until(&[OsStr::new("log")], &[], 1024, &|| false)
        .unwrap();
    assert!(out.status.success(), "{}", out.stderr);
    assert_eq!(out.stdout, b"out");
    let _ = fs::remove_dir_all(dir);
}
