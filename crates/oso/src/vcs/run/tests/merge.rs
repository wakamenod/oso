//! A repository's run thread over a local merge (step 3c): the plan for its question, a merge
//! commit with oso's message, a squash that stages and commits nothing, each one's conflict,
//! one refused once the branch or `HEAD` moved, and a branch already merged refused at its plan.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use super::super::{RunEnd, RunReport, RunRequest, Runner};
use super::{repo, runner, until_end};
use crate::review::tests::Repo;
use crate::vcs::branch::{BranchRead, BranchRun};
use crate::vcs::merge::MergePlan;

fn text(repo: &Repo, args: &[&str]) -> String {
    String::from_utf8(repo.git(args)).unwrap().trim().to_owned()
}

/// Writes `text` to `file` and commits it as `subject`.
fn change(repo: &Repo, file: &str, text: &str, subject: &str) {
    std::fs::write(repo.root.join(file), text).unwrap();
    repo.git(&["add", file]);
    repo.commit(subject);
}

/// A repository on `main` with a branch `side` that holds two commits `main` does not, and a
/// commit of `main`'s own: `side` changes `side.txt` twice, or `side.txt` and then `a.txt` if
/// `clash`, as `main` does.
fn forked(name: &str, clash: bool) -> Repo {
    let repo = repo(name);
    repo.git(&["branch", "side"]);
    change(&repo, "main.txt", "main\n", "on main");
    if clash {
        change(&repo, "a.txt", "main's\n", "a on main");
    }
    repo.git(&["switch", "-q", "side"]);
    change(&repo, "side.txt", "side\n", "on side");
    if clash {
        change(&repo, "a.txt", "side's\n", "a on side");
    } else {
        change(&repo, "side.txt", "side\nmore\n", "more on side");
    }
    repo.git(&["switch", "-q", "main"]);
    repo
}

fn plan(
    runner: &Runner,
    got: &mpsc::Receiver<RunReport>,
    squash: bool,
) -> Result<MergePlan, String> {
    assert!(runner.ask(RunRequest::BranchRead(BranchRead::PlanMerge {
        name: "side".into(),
        remote: false,
        squash,
    })));
    loop {
        if let RunReport::MergePlanned(plan) = got.recv_timeout(Duration::from_secs(30)).unwrap() {
            return plan;
        }
    }
}

fn merge(runner: &Runner, got: &mpsc::Receiver<RunReport>, plan: MergePlan) -> (RunEnd, String) {
    assert!(runner.ask(RunRequest::Branch {
        run: BranchRun::Merge(plan),
        pass: Vec::new(),
    }));
    let (end, output, _) = until_end(got);
    (end, output)
}

#[test]
fn a_merge_commits_the_tip_the_question_named_with_oso_s_message() {
    let repo = forked("merge-no-ff", false);
    let (runner, got) = runner(&repo);
    let planned = plan(&runner, &got, false).unwrap();
    assert_eq!(planned.commits, 2);
    assert_eq!(planned.tip, text(&repo, &["rev-parse", "side"]));
    assert_eq!(planned.head.branch.as_deref(), Some(b"main".as_slice()));
    let (end, output) = merge(&runner, &got, planned.clone());
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(output.contains("$ git merge --no-ff"), "{output}");
    assert_eq!(
        text(&repo, &["log", "-1", "--format=%s"]),
        "Merge branch 'side'"
    );
    assert_eq!(
        text(&repo, &["rev-parse", "HEAD^2"]),
        planned.tip,
        "the second parent is the tip asked about"
    );
    // Now in `HEAD`: a second plan is refused.
    let again = plan(&runner, &got, false).unwrap_err();
    assert!(again.contains("nothing to merge"), "{again}");
}

#[test]
fn a_squash_stages_the_changes_and_commits_nothing() {
    let repo = forked("merge-squash", false);
    let head = text(&repo, &["rev-parse", "HEAD"]);
    let (runner, got) = runner(&repo);
    let planned = plan(&runner, &got, true).unwrap();
    let (end, output) = merge(&runner, &got, planned);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(text(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        text(&repo, &["diff", "--cached", "--name-only"]),
        "side.txt"
    );
    assert!(!repo.root.join(".git/MERGE_HEAD").exists());
}

#[test]
fn a_merge_that_conflicts_stops_and_a_squash_that_does_says_there_is_nothing_to_abort() {
    let repo = forked("merge-conflict", true);
    let (runner, got) = runner(&repo);
    let planned = plan(&runner, &got, false).unwrap();
    let (end, output) = merge(&runner, &got, planned);
    let RunEnd::Failed { said, .. } = end else {
        panic!("{end:?}: {output}");
    };
    assert!(said.contains("stopped on a conflict"), "{said}");
    assert!(repo.root.join(".git/MERGE_HEAD").exists());
    repo.git(&["merge", "--abort"]);

    let planned = plan(&runner, &got, true).unwrap();
    let (end, output) = merge(&runner, &got, planned);
    let RunEnd::Failed { said, .. } = end else {
        panic!("{end:?}: {output}");
    };
    assert!(said.contains("a squash leaves no merge to abort"), "{said}");
}

#[test]
fn a_merge_is_refused_once_the_branch_or_head_moved_since_its_question() {
    let repo = forked("merge-moved", false);
    let (runner, got) = runner(&repo);
    let planned = plan(&runner, &got, false).unwrap();
    // The branch moves on.
    repo.git(&["switch", "-q", "side"]);
    change(&repo, "late.txt", "late\n", "late on side");
    repo.git(&["switch", "-q", "main"]);
    let (end, _) = merge(&runner, &got, planned);
    assert!(
        matches!(&end, RunEnd::Refused(why) if why == "side moved since the question: m asks again"),
        "{end:?}"
    );

    let planned = plan(&runner, &got, false).unwrap();
    // `HEAD` moves on.
    change(&repo, "more.txt", "more\n", "more on main");
    let (end, _) = merge(&runner, &got, planned);
    assert!(
        matches!(&end, RunEnd::Refused(why) if why.starts_with("HEAD moved since the question")),
        "{end:?}"
    );
    assert_eq!(text(&repo, &["log", "-1", "--format=%s"]), "more on main");
}
