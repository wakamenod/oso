//! A repository's run thread over tags (step 3c), against a bare remote beside it: the tags and
//! remotes listed, a local delete and one refused once the tag moved, a push and one refused
//! once the tag moved, a remote's delete planned from what the remote holds, and one refused
//! once the remote's tag moved.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use super::super::{RunEnd, RunReport, RunRequest, Runner};
use super::remote::with_remote;
use super::until_end;
use crate::review::tests::Repo;
use crate::vcs::tag::{TagAct, TagPlan, TagRead, TagReport};

fn text(repo: &Repo, args: &[&str]) -> String {
    String::from_utf8(repo.git(args)).unwrap().trim().to_owned()
}

/// What the thread reads for `read`.
fn read(runner: &Runner, got: &mpsc::Receiver<RunReport>, read: TagRead) -> TagReport {
    assert!(runner.ask(RunRequest::TagRead(read)));
    loop {
        if let RunReport::Tag(report) = got.recv_timeout(Duration::from_secs(30)).unwrap() {
            return report;
        }
    }
}

fn plan(
    runner: &Runner,
    got: &mpsc::Receiver<RunReport>,
    act: TagAct,
    remote: Option<&str>,
) -> Result<TagPlan, String> {
    let asked = TagRead::Plan {
        name: "v1".into(),
        act,
        remote: remote.map(str::to_owned),
    };
    match read(runner, got, asked) {
        TagReport::Planned(plan) => plan,
        other => panic!("{other:?}"),
    }
}

fn run(runner: &Runner, got: &mpsc::Receiver<RunReport>, plan: TagPlan) -> (RunEnd, String) {
    assert!(runner.ask(RunRequest::Tag {
        run: plan,
        pass: Vec::new(),
    }));
    let (end, output, _) = until_end(got);
    (end, output)
}

/// The tags `origin` holds, each `ID<TAB>REF`.
fn remote_tags(repo: &Repo) -> String {
    text(repo, &["ls-remote", "--tags", "--refs", "origin"])
}

#[test]
fn a_tag_is_pushed_then_deleted_there_and_here() {
    let (repo, _) = with_remote("tag-push");
    repo.git(&["tag", "-a", "-m", "first", "v1"]);
    let (runner, got) = super::runner(&repo);
    assert_eq!(
        read(&runner, &got, TagRead::List),
        TagReport::Listed(Ok(vec!["v1".into()]))
    );
    assert_eq!(
        read(&runner, &got, TagRead::Remotes),
        TagReport::Remotes(Ok(vec!["origin".into()]))
    );

    let push = plan(&runner, &got, TagAct::Push, Some("origin")).unwrap();
    assert_eq!(push.id, text(&repo, &["rev-parse", "refs/tags/v1"]));
    let (end, output) = run(&runner, &got, push);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(remote_tags(&repo).ends_with("\trefs/tags/v1"));

    let there = plan(&runner, &got, TagAct::DeleteRemote, Some("origin")).unwrap();
    let (end, output) = run(&runner, &got, there);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(remote_tags(&repo), "");
    // Gone there: a second delete is refused at its plan.
    let gone = plan(&runner, &got, TagAct::DeleteRemote, Some("origin")).unwrap_err();
    assert_eq!(gone, "origin has no tag v1");

    let here = plan(&runner, &got, TagAct::Delete, None).unwrap();
    let (end, output) = run(&runner, &got, here);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(text(&repo, &["tag", "--list"]), "");
}

#[test]
fn an_act_is_refused_once_its_tag_moved_since_the_question() {
    let (repo, _) = with_remote("tag-moved");
    repo.git(&["tag", "v1"]);
    let (runner, got) = super::runner(&repo);
    let push = plan(&runner, &got, TagAct::Push, Some("origin")).unwrap();
    let delete = plan(&runner, &got, TagAct::Delete, None).unwrap();
    // The tag moves to an annotated one of the same name.
    repo.git(&["tag", "-f", "-a", "-m", "moved", "v1"]);
    let (end, _) = run(&runner, &got, push);
    assert!(
        matches!(&end, RunEnd::Refused(why) if why == "The tag v1 moved since the question: t p asks again"),
        "{end:?}"
    );
    let (end, output) = run(&runner, &got, delete);
    let RunEnd::Failed { said, .. } = end else {
        panic!("{end:?}: {output}");
    };
    assert_eq!(said, "The tag v1 moved since the question: t k asks again");
    assert_eq!(text(&repo, &["tag", "--list"]), "v1");

    // The remote's tag moves after a remote delete's question: git refuses the lease.
    let pushed = plan(&runner, &got, TagAct::Push, Some("origin")).unwrap();
    assert_eq!(run(&runner, &got, pushed).0, RunEnd::Done);
    let there = plan(&runner, &got, TagAct::DeleteRemote, Some("origin")).unwrap();
    repo.git(&["tag", "-f", "v1", "HEAD"]);
    repo.git(&["push", "-q", "-f", "origin", "refs/tags/v1:refs/tags/v1"]);
    let (end, output) = run(&runner, &got, there);
    let RunEnd::Failed { said, .. } = end else {
        panic!("{end:?}: {output}");
    };
    assert_eq!(
        said,
        "origin's tag v1 moved since the question: t K asks again"
    );
    assert!(remote_tags(&repo).ends_with("\trefs/tags/v1"));
}

#[test]
fn a_push_does_not_go_over_another_tag_of_the_name_and_an_unknown_remote_is_refused() {
    let (repo, _) = with_remote("tag-clash");
    repo.git(&["tag", "v1"]);
    repo.git(&["push", "-q", "origin", "refs/tags/v1:refs/tags/v1"]);
    repo.git(&["tag", "-f", "-a", "-m", "other", "v1"]);
    let (runner, got) = super::runner(&repo);
    let push = plan(&runner, &got, TagAct::Push, Some("origin")).unwrap();
    let (end, output) = run(&runner, &got, push);
    let RunEnd::Failed { said, .. } = end else {
        panic!("{end:?}: {output}");
    };
    assert!(said.contains("does not push over"), "{said}");
    let elsewhere = plan(&runner, &got, TagAct::Push, Some("upstream")).unwrap_err();
    assert_eq!(elsewhere, "No remote here is named upstream");
}
