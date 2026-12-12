//! The review's `git add` over a stand-in git: one more run, and only one, for a file gone
//! between its listing and its reading.
//!
//! Must not depend on: the app, a repository or the person's git; a script stands in for git.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use oso_platform::process::Executable;

use super::add;
use crate::git::{Git, GitError};
use crate::review::tests::{StandIns, scratch_dir};

/// A stand-in git: `ls-files` names no submodule; each `add` writes its `LC_ALL` to `runs`
/// beside it and goes as `mode` beside it says: `once`, that a file was gone on the first run
/// only; `always`, on each; `other`, another failure.
const GIT: &str = r#"#!/bin/sh
case " $* " in *" ls-files "*) exit 0 ;; esac
here=${0%/*}
printf '%s\n' "$LC_ALL" >> "$here/runs"
IFS= read -r mode < "$here/mode"
n=0
while IFS= read -r line; do n=$((n + 1)); done < "$here/runs"
gone="fatal: unable to stat '.agent-write.tmp': No such file or directory"
case "$mode" in
other) echo "fatal: not a git repository" >&2; exit 128 ;;
always) echo "$gone" >&2; exit 128 ;;
once) if [ "$n" -eq 1 ]; then echo "$gone" >&2; exit 128; fi ;;
esac
exit 0
"#;

/// The limit of each run of the stand-in, whose limit is not what is looked at: its first start
/// can take seconds on a loaded macOS, which checks a new executable, past git's own limit.
const ROOM: Duration = Duration::from_secs(60);

/// A stand-in git in a directory of its own, going as `mode` says.
struct Bench {
    dir: PathBuf,
    git: Git,
    _stand_ins: StandIns,
}

impl Bench {
    fn new(name: &str, mode: &str) -> Bench {
        let dir = scratch_dir(name);
        let stand_ins = StandIns::hold();
        let link = dir.join("git");
        stand_ins.link("vanishing-git", GIT, &link);
        fs::write(dir.join("mode"), format!("{mode}\n")).unwrap();
        fs::write(dir.join("runs"), "").unwrap();
        let hooks = dir.join("hooks");
        fs::create_dir(&hooks).unwrap();
        let git = Git::new(&dir, &hooks)
            .unwrap()
            .with_executable(Executable::absolute(link).unwrap())
            .with_limit(ROOM);
        Bench {
            dir,
            git,
            _stand_ins: stand_ins,
        }
    }

    fn add(&self) -> Result<super::Output, GitError> {
        add(&self.git, &["add", "-A", "-N"], &[("A", OsStr::new("1"))])
    }

    /// Each add run's `LC_ALL`.
    fn runs(&self) -> Vec<String> {
        let runs = fs::read_to_string(self.dir.join("runs")).unwrap();
        runs.lines().map(str::to_owned).collect()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_file_gone_once_while_git_adds_makes_one_more_run() {
    let bench = Bench::new("scope-gone-once", "once");
    let added = bench.add().unwrap();
    assert!(added.status.success(), "{}", added.stderr);
    assert_eq!(bench.runs(), ["C", "C"], "in git's own words, twice");
}

#[test]
fn a_file_gone_again_fails_after_the_second_run() {
    let bench = Bench::new("scope-gone-always", "always");
    let added = bench.add().unwrap();
    assert_eq!(added.status.code(), Some(128));
    assert!(added.stderr.contains("unable to stat"), "{}", added.stderr);
    assert_eq!(bench.runs().len(), 2);
}

#[test]
fn another_failure_runs_git_once() {
    let bench = Bench::new("scope-other", "other");
    let added = bench.add().unwrap();
    assert_eq!(added.status.code(), Some(128));
    assert_eq!(bench.runs().len(), 1);
}
