//! Two worktrees of one repository, each with its run thread, sharing the slots: a run in one
//! is refused while the other's commit goes, a fetch too, and runs once it ended; reads are
//! not.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;

use oso_core::editor::{CommitSwitches, FetchFrom};

use super::super::slot::ELSEWHERE;
use super::super::{RemoteRun, RunEnd, RunReport, RunRequest, Runner, Slots};
use super::{commit, hook_began, repo, slow_hook, until_end};
use crate::git::TrustedRoot;
use crate::vcs::branch::{BranchRead, BranchRun};

fn runner(
    root: std::path::PathBuf,
    state: std::path::PathBuf,
    slots: &Slots,
) -> (Runner, mpsc::Receiver<RunReport>) {
    let (sent, got) = mpsc::channel();
    let runner = Runner::start(
        TrustedRoot::for_tests(root),
        (Some(state), slots.clone()),
        move |report| sent.send(report).is_ok(),
    )
    .unwrap();
    (runner, got)
}

fn create(name: &str) -> RunRequest {
    RunRequest::Branch {
        run: BranchRun::Create {
            name: name.into(),
            start: "main".into(),
            checkout: false,
        },
        pass: Vec::new(),
    }
}

#[test]
fn a_run_waits_for_another_worktree_s_run_of_the_repository() {
    let repo = repo("run-slot");
    // Relative: git takes no Windows verbatim path, as the scratch's is.
    repo.git(&["worktree", "add", "-q", "-b", "side", "../tree"]);
    let tree = repo.dir.join("tree");
    let slots = Slots::default();
    let (main, main_got) = runner(repo.root.clone(), repo.dir.join("state"), &slots);
    let (linked, linked_got) = runner(tree.clone(), repo.dir.join("state"), &slots);
    // The worktree's thread, alone, runs.
    linked.ask(create("before"));
    assert_eq!(until_end(&linked_got).0, RunEnd::Done);
    // The main checkout's commit holds the slot while its hook goes.
    let (began, _) = slow_hook(&repo);
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    main.ask(commit("Change a\n", CommitSwitches::default()));
    hook_began(&began);
    linked.ask(create("during"));
    let (end, output, started) = until_end(&linked_got);
    assert_eq!(end, RunEnd::Refused(ELSEWHERE.to_owned()));
    assert!(!started && output.is_empty(), "{output}");
    linked.ask(RunRequest::Remote(RemoteRun::Fetch {
        from: FetchFrom::All,
        pass: Vec::new(),
    }));
    assert_eq!(
        until_end(&linked_got).0,
        RunEnd::Refused(ELSEWHERE.to_owned())
    );
    // A read is no run.
    linked.ask(RunRequest::BranchRead(BranchRead::List));
    loop {
        match linked_got
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
        {
            RunReport::Branches(listed) => break assert!(listed.is_ok(), "{listed:?}"),
            RunReport::Ended(end) => panic!("{end:?}"),
            _ => {}
        }
    }
    main.stop();
    assert_eq!(until_end(&main_got).0, RunEnd::Stopped);
    // Once it ended, the slot is free.
    linked.ask(create("after"));
    let (end, output, _) = until_end(&linked_got);
    assert_eq!(end, RunEnd::Done, "{output}");
    let (made, _) = repo.git_ran(&["rev-parse", "--verify", "--quiet", "refs/heads/after"]);
    assert!(made);
    let (refused, _) = repo.git_ran(&["rev-parse", "--verify", "--quiet", "refs/heads/during"]);
    assert!(!refused);
}

#[test]
fn another_repository_s_run_takes_its_own_slot() {
    let one = repo("run-slot-one");
    let two = repo("run-slot-two");
    let slots = Slots::default();
    let (first, first_got) = runner(one.root.clone(), one.dir.join("state"), &slots);
    let (second, second_got) = runner(two.root.clone(), two.dir.join("state"), &slots);
    let (began, _) = slow_hook(&one);
    std::fs::write(one.root.join("a.txt"), "two\n").unwrap();
    one.git(&["add", "a.txt"]);
    first.ask(commit("Change a\n", CommitSwitches::default()));
    hook_began(&began);
    second.ask(create("x"));
    assert_eq!(until_end(&second_got).0, RunEnd::Done);
    first.stop();
    assert_eq!(until_end(&first_got).0, RunEnd::Stopped);
}
