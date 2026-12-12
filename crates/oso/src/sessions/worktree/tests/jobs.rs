//! Worktree jobs on the pool over temporary repositories: a root no longer trusted, one put in
//! its place, a worktree whose main repository is not trusted, and a removal that runs every
//! check again and waits for the app's word.
//!
//! Must not depend on: `app`, `dispatch` or winit; these ask the jobs as the app does, and read
//! their reports.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use oso_core::project::TrustList;

use super::super::checks;
use super::super::jobs::{Asked, Jobs, MAIN_UNTRUSTED, Report, Snapshot, Trust};
use super::super::prepare::Prepare;
use super::{Scratch, order};
use crate::git::TrustedRoot;

/// Jobs keeping their state under the scratch directory, with a scratch registry that is not
/// there, and their reports.
pub(super) fn jobs(s: &Scratch) -> (Jobs, mpsc::Receiver<Report>) {
    let (sent, got) = mpsc::channel();
    let state = Some(s.dir.join("job-state"));
    let jobs = Jobs::new(state, Some(s.dir.join("registry")), move |report| {
        let _ = sent.send(report);
    });
    (jobs, got)
}

/// The trust of `root`, with `trusted` the roots the record holds.
pub(super) fn trust(root: &Path, trusted: &[&Path]) -> Trust {
    Trust {
        root: TrustedRoot::for_tests(root.to_owned()),
        trusted: trusted.iter().map(|p| p.to_path_buf()).collect(),
    }
}

/// The next report, waiting at most 20 s.
pub(super) fn next(got: &mpsc::Receiver<Report>) -> Report {
    got.recv_timeout(Duration::from_secs(20)).expect("a report")
}

#[test]
fn a_revoked_root_runs_no_job() {
    let s = Scratch::new("revoked-job");
    let (jobs, got) = jobs(&s);
    let trust = trust(&s.root, &[&s.root]);
    trust.root.revoke();
    jobs.create(1, trust, order("never"));
    match next(&got) {
        Report::Created {
            result: Err(why), ..
        } => assert!(why.contains("no longer trusted"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(!s.root.join(".claude").exists());
    assert!(s.git(&["branch", "--list", "never"]).is_empty());
}

#[test]
fn a_root_put_in_the_trusted_ones_place_runs_no_job() {
    let s = Scratch::new("replaced-job");
    let trust = trust(&s.root, &[&s.root]);
    fs::rename(&s.root, s.dir.join("moved")).unwrap();
    fs::create_dir(&s.root).unwrap();
    let (jobs, got) = jobs(&s);
    jobs.list(2, trust, Snapshot::default());
    match next(&got) {
        Report::Listed {
            result: Err(why), ..
        } => assert!(why.contains("no longer the directory"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_worktree_whose_main_repository_is_not_trusted_makes_nothing() {
    let s = Scratch::new("main-untrusted");
    let linked = s.create("linked").unwrap().path;
    let (jobs, got) = jobs(&s);
    // The linked worktree is trusted on its own; its main repository is not.
    jobs.create(3, trust(&linked, &[&linked]), order("next"));
    match next(&got) {
        Report::Created {
            result: Err(why), ..
        } => assert_eq!(why, MAIN_UNTRUSTED),
        other => panic!("{other:?}"),
    }
    assert!(!s.root.join(".claude/worktrees/next").exists());
    assert!(s.git(&["branch", "--list", "next"]).is_empty());
    jobs.create(4, trust(&linked, &[&linked, &s.root]), order("next"));
    loop {
        match next(&got) {
            Report::Step { .. } => {}
            Report::Created { result, .. } => {
                assert!(result.is_ok(), "{result:?}");
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(s.root.join(".claude/worktrees/next").is_dir());
}

/// The record of trusted projects that holds `root` alone, as `trust-project` writes it.
fn record(root: &Path) -> TrustList {
    let root = oso_core::project::RootIdentity {
        path: root.to_owned(),
        identity: crate::git::dir_identity(root, &fs::symlink_metadata(root).unwrap()),
    };
    let list = TrustList::default()
        .apply(&oso_core::project::TrustChange::Trust(root))
        .unwrap();
    TrustList::parse(&list.format()).0
}

#[test]
fn a_made_worktrees_trust_holds_while_the_record_holds_its_main_repository() {
    let s = Scratch::new("main-kept");
    let linked = s.create("linked").unwrap().path;
    let (jobs, got) = jobs(&s);
    let made = |token, from: &Path, branch: &str| {
        jobs.create(token, trust(from, &[from, &s.root]), order(branch));
        loop {
            match next(&got) {
                Report::Step { .. } => {}
                Report::Created { result, .. } => break result.unwrap().1,
                other => panic!("{other:?}"),
            }
        }
    };
    // From the main checkout, and from one of its linked worktrees.
    for (token, from, branch) in [(1, &s.root, "one"), (2, &linked, "two")] {
        let trusted = made(token, from, branch);
        assert_ne!(trusted.path(), from);
        assert!(trusted.listed_in(&record(&s.root)), "from {from:?}");
        assert!(!trusted.listed_in(&record(&linked)), "from {from:?}");
        assert!(!trusted.listed_in(&TrustList::default()));
    }
    // A directory of the repository that a start names.
    let from = trust(&linked, &[&linked, &s.root]);
    let named = made(3, &s.root, "three").path().to_owned();
    let asked = Prepare::Directory(named);
    jobs.prepare(4, from, asked, Vec::new());
    match next(&got) {
        Report::Prepared {
            result: Ok((_, Some(trusted), _)),
            ..
        } => {
            assert!(trusted.listed_in(&record(&s.root)));
            assert!(!trusted.listed_in(&record(&linked)));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_removal_runs_every_check_again() {
    let s = Scratch::new("recheck");
    s.with_origin();
    let made = s.create("done").unwrap();
    fs::write(made.path.join("b.txt"), "b\n").unwrap();
    s.git_in(&made.path, &["add", "b.txt"]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    s.git(&["merge", "-q", "done"]);
    s.git(&["push", "-q", "origin", "main"]);
    let (jobs, got) = jobs(&s);
    let trust = || trust(&s.root, &[&s.root]);
    let removed = |token| match next(&got) {
        Report::Removed {
            token: t, result, ..
        } if t == token => result,
        other => panic!("{other:?}"),
    };
    jobs.check(1, trust(), made.path.clone(), Snapshot::default());
    match next(&got) {
        Report::Checked {
            result: Ok(checked),
            ..
        } => {
            assert!(checked.ignored.is_empty(), "{checked:?}");
            assert_eq!(checked.unmerged, None, "merged");
        }
        other => panic!("{other:?}"),
    }
    // A file made after the question.
    fs::write(made.path.join("new.txt"), "n").unwrap();
    jobs.remove(2, trust(), made.path.clone(), Snapshot::default(), named(0));
    let why = removed(2).unwrap_err();
    assert!(why.contains("untracked"), "{why}");
    fs::remove_file(made.path.join("new.txt")).unwrap();
    // A file git ignores, which the question did not name.
    fs::write(made.path.join(".env"), "x").unwrap();
    jobs.remove(3, trust(), made.path.clone(), Snapshot::default(), named(0));
    let why = removed(3).unwrap_err();
    assert!(why.contains("ignores more"), "{why}");
    assert!(made.path.is_dir(), "nothing was removed");
    // The checks hold: the app is asked to clear it, and calls it off.
    jobs.remove(4, trust(), made.path.clone(), Snapshot::default(), named(1));
    match next(&got) {
        Report::Clear { token: 4, go, .. } => drop(go),
        other => panic!("{other:?}"),
    }
    assert!(removed(4).unwrap_err().contains("called off"));
    assert!(made.path.is_dir(), "nothing was removed");
    jobs.remove(5, trust(), made.path.clone(), Snapshot::default(), named(1));
    match next(&got) {
        Report::Clear { token: 5, path, go } => {
            assert_eq!(path, made.path);
            go.proceed();
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(removed(5), Ok(vec![std::path::PathBuf::from(".env")]));
    assert!(!made.path.exists());
}

/// What a question asked about a merged branch named: `ignored` of what git ignores there.
fn named(ignored: usize) -> Asked {
    Asked::Named {
        ignored,
        unmerged: None,
    }
}

/// A removal whose branch is not merged (ADR 0220): an agent's, asked about nothing, removes
/// nothing and says so; one after the person's `y` takes the branch as the question named it,
/// and refuses one whose tip moved or that the question called merged.
#[test]
fn a_branch_not_merged_is_removed_only_as_the_question_named_it() {
    let s = Scratch::new("unmerged");
    s.with_origin();
    let made = s.create("open").unwrap();
    fs::write(made.path.join("b.txt"), "b\n").unwrap();
    s.git_in(&made.path, &["add", "b.txt"]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    let (jobs, got) = jobs(&s);
    let trust = || trust(&s.root, &[&s.root]);
    let removed = |token| match next(&got) {
        Report::Removed {
            token: t, result, ..
        } if t == token => result,
        other => panic!("{other:?}"),
    };
    jobs.remove(
        1,
        trust(),
        made.path.clone(),
        Snapshot::default(),
        Asked::Unasked,
    );
    let unmerged = match next(&got) {
        Report::Checked {
            token: 1,
            result: Ok(checked),
            ..
        } => checked.unmerged.unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(unmerged.branch, "open");
    assert_eq!(
        unmerged.words,
        "has 1 commit not merged into \"origin/main\""
    );
    assert!(
        made.path.is_dir(),
        "nothing was removed before the question"
    );
    // A question that called it merged does not take it.
    jobs.remove(2, trust(), made.path.clone(), Snapshot::default(), named(0));
    let why = removed(2).unwrap_err();
    assert!(why.contains("not merged now"), "{why}");
    // Its tip moved since the question.
    let moved = Asked::Named {
        ignored: 0,
        unmerged: Some(checks::Unmerged {
            tip: "0".repeat(40),
            ..unmerged.clone()
        }),
    };
    jobs.remove(3, trust(), made.path.clone(), Snapshot::default(), moved);
    let why = removed(3).unwrap_err();
    assert!(why.contains("changed since the question"), "{why}");
    assert!(made.path.is_dir(), "nothing was removed");
    // As the question named it.
    let asked = Asked::Named {
        ignored: 0,
        unmerged: Some(unmerged),
    };
    jobs.remove(4, trust(), made.path.clone(), Snapshot::default(), asked);
    match next(&got) {
        Report::Clear { token: 4, go, .. } => go.proceed(),
        other => panic!("{other:?}"),
    }
    assert_eq!(removed(4), Ok(Vec::new()));
    assert!(!made.path.exists());
    assert!(
        !s.git(&["branch", "--list", "open"]).is_empty(),
        "the branch is kept"
    );
}

/// An orchestrator's removal of a worktree that holds another space's session asks the person
/// even when its branch is merged (ADR 0221): its job removes nothing and says what its checks
/// found.
#[test]
fn a_removal_that_asks_removes_nothing_though_merged() {
    let s = Scratch::new("asking");
    let [made] = merged(&s, ["done"]);
    let (jobs, got) = jobs(&s);
    jobs.remove(
        1,
        trust(&s.root, &[&s.root]),
        made.clone(),
        Snapshot::default(),
        Asked::Asking,
    );
    match next(&got) {
        Report::Checked {
            token: 1,
            result: Ok(checked),
            ..
        } => assert_eq!(checked.unmerged, None, "merged"),
        other => panic!("{other:?}"),
    }
    assert!(made.is_dir(), "nothing was removed before the question");
}

/// Worktrees on branches `names`, each with work of its own, merged and pushed: every check
/// of their removal holds.
pub(super) fn merged<const N: usize>(s: &Scratch, names: [&str; N]) -> [PathBuf; N] {
    s.with_origin();
    let made = names.map(|name| {
        let path = s.create(name).unwrap().path;
        let file = format!("{name}.txt");
        fs::write(path.join(&file), "work\n").unwrap();
        s.git_in(&path, &["add", &file]);
        s.git_in(&path, &["commit", "-q", "-m", "work"]);
        path
    });
    let mut merge = vec!["merge", "-q", "-m", "all"];
    merge.extend(names);
    s.git(&merge);
    s.git(&["push", "-q", "origin", "main"]);
    made
}

/// Makes git's own clean check before it deletes in `worktrees` wait, once the first file it
/// returns exists, until the second does, or 20 s at least have passed: it re-reads a.txt
/// through a filter, which makes `slow-running` beside the first as it starts to wait. The
/// checks before stay fast.
pub(super) fn slowed(s: &Scratch, worktrees: &[&Path]) -> (PathBuf, PathBuf) {
    let slow = s.dir.join("slow");
    let release = s.dir.join("release");
    let filter = format!(
        "if [ -e '{0}' ]; then : > '{0}-running'; i=0; \
         while [ ! -e '{1}' ] && [ $i -lt 2000 ]; do sleep 0.01; i=$((i+1)); done; fi; cat",
        slow.display(),
        release.display()
    );
    s.git(&["config", "filter.slow.clean", &filter]);
    fs::write(s.root.join(".git/info/attributes"), "a.txt filter=slow\n").unwrap();
    for worktree in worktrees {
        fs::write(worktree.join("a.txt"), "a\n").unwrap();
    }
    (slow, release)
}

/// Two removals whose git runs long leave the pool to other jobs, and a second removal of a
/// worktree being removed is refused while the first runs (ADR 0121, "Worktree removal, as
/// fixed").
#[test]
fn removals_run_off_the_pool_and_hold_their_worktree() {
    let s = Scratch::new("removals");
    let [one, two] = merged(&s, ["one", "two"]);
    let (slow, release) = slowed(&s, &[&one, &two]);
    let (jobs, got) = jobs(&s);
    let trust = || trust(&s.root, &[&s.root]);
    for (token, path) in [(1, &one), (2, &two)] {
        jobs.remove(
            token,
            trust(),
            path.clone(),
            Snapshot::default(),
            Asked::Unasked,
        );
    }
    let mut goes = Vec::new();
    while goes.len() < 2 {
        match next(&got) {
            Report::Clear { go, .. } => goes.push(go),
            other => panic!("{other:?}"),
        }
    }
    fs::write(&slow, "").unwrap();
    goes.into_iter().for_each(super::super::jobs::Go::proceed);
    // Both gits run now; the pool still takes jobs.
    jobs.branches(3, trust());
    jobs.remove(4, trust(), one.clone(), Snapshot::default(), Asked::Unasked);
    let mut seen = Vec::new();
    while !(seen.contains(&1) && seen.contains(&2)) {
        // Both gits wait in their filter until the other jobs have reported.
        if seen.contains(&3) && seen.contains(&4) {
            fs::write(&release, "").unwrap();
        }
        match next(&got) {
            Report::Branches { token: 3, branches } => {
                assert!(branches.is_ok(), "{branches:?}");
                seen.push(3);
            }
            Report::Removed {
                token: 4, result, ..
            } => {
                let why = result.unwrap_err();
                assert!(why.contains("still runs"), "{why}");
                seen.push(4);
            }
            Report::Removed { token, result, .. } => {
                assert!(result.is_ok(), "{token}: {result:?}");
                seen.push(token);
            }
            other => panic!("{other:?}"),
        }
    }
    let mut first = seen[..2].to_vec();
    first.sort_unstable();
    assert_eq!(first, [3, 4], "neither waited for a removal: {seen:?}");
    assert!(!one.exists() && !two.exists());
}

/// An agent's listing ends with a report saying so, after the forecast of a branch not merged
/// (ADR 0287), and one stopped before it ran lists nothing (ADR 0121, step 6). A space finish's
/// listing forecasts nothing.
#[test]
fn an_agents_listing_says_when_it_ends_and_stops_when_told() {
    let s = Scratch::new("agent-listing");
    s.create("one").unwrap();
    let (jobs, got) = jobs(&s);
    let go = Arc::new(AtomicBool::new(false));
    jobs.list_for_agent(1, trust(&s.root, &[&s.root]), Snapshot::default(), go);
    assert!(matches!(next(&got), Report::Listed { result: Ok(1), .. }));
    assert!(matches!(next(&got), Report::Row { token: 1, .. }));
    // Its branch is not merged: it is forecast against the local main (ADR 0287).
    match next(&got) {
        Report::Forecast {
            token: 1, forecast, ..
        } => {
            assert_eq!(forecast.into.as_deref(), Some("main"));
            assert_eq!(forecast.result.map(|c| c.count), Ok(0));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(next(&got), Report::ListEnded { token: 1 }));
    let stopped = Arc::new(AtomicBool::new(true));
    jobs.list_for_agent(2, trust(&s.root, &[&s.root]), Snapshot::default(), stopped);
    assert!(matches!(next(&got), Report::ListEnded { token: 2 }));
    // A space finish's listing forecasts nothing.
    let go = Arc::new(AtomicBool::new(false));
    jobs.list_for_finish(3, trust(&s.root, &[&s.root]), Snapshot::default(), go);
    assert!(matches!(next(&got), Report::Listed { result: Ok(1), .. }));
    assert!(matches!(next(&got), Report::Row { token: 3, .. }));
    assert!(matches!(next(&got), Report::ListEnded { token: 3 }));
}
