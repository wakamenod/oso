//! A repository's run thread over a commit asked for with `HEAD` somewhere it no longer is: an
//! amend after an agent's commit, a reword after a switch to another branch, and a squash whose
//! commit an agent rewrote, each refused before git runs; and an amend whose hook moves `HEAD`,
//! which git itself fails, said as a move.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use oso_core::editor::{CommitKind, CommitSwitches};

use super::super::{RunEnd, RunRequest};
use super::{head_of, repo, runner, subject, until_end};
use crate::review::tests::Repo;
use crate::vcs::commit::Head;

fn ask(kind: CommitKind, head: Head, target: Option<String>) -> RunRequest {
    RunRequest::Commit {
        kind,
        switches: CommitSwitches::default(),
        message: Some(b"The person's message\n".to_vec()),
        pass: Vec::new(),
        target,
        head,
    }
}

/// What a refused request ended as, and that git never began.
fn refused(repo: &Repo, request: RunRequest) -> String {
    let (runner, got) = runner(repo);
    assert!(runner.ask(request));
    let (end, output, began) = until_end(&got);
    assert!(!began, "{output}");
    match end {
        RunEnd::Refused(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_amend_is_refused_once_an_agent_committed_since_the_message_opened() {
    let repo = repo("run-head-amend");
    let head = head_of(&repo);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "agent"]);
    for kind in [CommitKind::Amend, CommitKind::Extend, CommitKind::Reword] {
        let why = refused(&repo, ask(kind, head.clone(), None));
        assert!(why.starts_with("HEAD moved since"), "{why}");
        assert_eq!(subject(&repo), "agent");
    }
    // As asked again, on the new HEAD, it runs.
    let (runner, got) = runner(&repo);
    assert!(runner.ask(ask(CommitKind::Reword, head_of(&repo), None)));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(subject(&repo), "The person's message");
}

#[test]
fn a_reword_is_refused_on_another_branch_at_the_same_commit() {
    let repo = repo("run-head-branch");
    let head = head_of(&repo);
    repo.git(&["switch", "-q", "-c", "agent-work"]);
    let why = refused(&repo, ask(CommitKind::Reword, head.clone(), None));
    assert!(
        why.starts_with("HEAD is on agent-work now, not on main"),
        "{why}"
    );
    let why = refused(&repo, ask(CommitKind::New, head, None));
    assert!(why.ends_with("c c asks again"), "{why}");
    assert_eq!(subject(&repo), "first");
}

#[test]
fn a_squash_is_refused_once_its_commit_is_no_longer_under_head() {
    let repo = repo("run-head-squash");
    let head = head_of(&repo);
    let target = head.id.clone();
    repo.git(&[
        "commit",
        "-q",
        "--amend",
        "--allow-empty",
        "-m",
        "first, by the agent",
    ]);
    let why = refused(&repo, ask(CommitKind::Squash, head, target));
    assert!(
        why.starts_with("The commit is no longer under HEAD"),
        "{why}"
    );
    assert_eq!(subject(&repo), "first, by the agent");
}

/// The pin covers the time up to git's start; from there git holds `HEAD` itself: a commit an
/// agent lands while the hooks run fails the amend rather than being rewritten by it, and the
/// failure says so.
#[cfg(unix)]
#[test]
fn an_amend_whose_hook_moves_head_is_failed_by_git() {
    let repo = repo("run-head-hook");
    let head = head_of(&repo);
    // A commit on top of HEAD with no index, as the outer commit holds the index's lock.
    super::hook(
        &repo,
        "pre-commit",
        "#!/bin/sh\nid=$(git commit-tree -p HEAD -m agent 'HEAD^{tree}') && \
         git update-ref HEAD \"$id\"\n",
    );
    let (runner, got) = runner(&repo);
    assert!(runner.ask(ask(CommitKind::Amend, head, None)));
    let (end, output, began) = until_end(&got);
    assert!(began, "{output}");
    // Said as a move of HEAD, not as the hook's failure.
    let RunEnd::Moved(said) = end else {
        panic!("{end:?}: {output}");
    };
    assert!(
        said.starts_with("HEAD moved while the hooks ran (was "),
        "{said}"
    );
    assert!(
        said.contains("nothing was committed: C-c C-k keeps the message"),
        "{said}"
    );
    assert_eq!(subject(&repo), "agent");
    let parent = String::from_utf8(repo.git(&["log", "-1", "--format=%s", "HEAD~1"])).unwrap();
    assert_eq!(parent.trim(), "first");
}
