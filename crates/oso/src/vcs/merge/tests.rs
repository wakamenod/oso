//! Tests of a merge's plan: its message, arguments, question, refusals and what a failure says.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system.

use super::MergePlan;
use crate::vcs::commit::Head;

const TIP: &str = "1111111111111111111111111111111111111111";
const HEAD: &str = "2222222222222222222222222222222222222222";

fn head(branch: Option<&str>) -> Head {
    Head {
        id: Some(HEAD.to_owned()),
        branch: branch.map(|b| b.as_bytes().to_vec()),
    }
}

fn plan(name: &str, remote: bool, into: Option<&str>, squash: bool) -> MergePlan {
    MergePlan {
        name: name.to_owned(),
        remote,
        tip: TIP.to_owned(),
        head: head(into),
        commits: 3,
        squash,
    }
}

#[test]
fn the_message_names_the_branch_as_git_s_default_does() {
    assert_eq!(
        plan("side", false, Some("main"), false).message(),
        "Merge branch 'side'"
    );
    assert_eq!(
        plan("origin/side", true, Some("topic"), false).message(),
        "Merge remote-tracking branch 'origin/side' into topic"
    );
    assert_eq!(
        plan("side", false, None, false).message(),
        "Merge branch 'side'"
    );
}

#[test]
fn a_merge_commits_at_once_and_a_squash_never_and_each_takes_the_tip_after_dashes() {
    assert_eq!(
        plan("side", false, Some("main"), false).args(),
        [
            "merge",
            "--no-ff",
            "--no-edit",
            "--no-log",
            "--message=Merge branch 'side'",
            "--",
            TIP
        ]
    );
    assert_eq!(
        plan("side", false, Some("main"), true).args(),
        ["merge", "--squash", "--", TIP]
    );
    assert_eq!(
        MergePlan::full("origin/side", true),
        "refs/remotes/origin/side"
    );
    assert_eq!(MergePlan::full("side", false), "refs/heads/side");
}

#[test]
fn the_question_names_the_branch_its_tip_its_commits_and_where_it_goes() {
    let merge = plan("side", false, Some("main"), false).question();
    assert_eq!(
        merge,
        "Merge side (1111111, 3 commits) into main (2222222) with a merge commit?"
    );
    let squash = plan("side", false, None, true).question();
    assert!(
        squash.starts_with("Squash side (1111111, 3 commits) into the index on a detached HEAD"),
        "{squash}"
    );
    assert!(squash.contains("c c commits it"), "{squash}");
    let odd = plan("a\u{202e}b", false, Some("main"), false).question();
    assert!(!odd.contains('\u{202e}'), "{odd}");
}

#[test]
fn it_is_refused_once_head_or_the_branch_moved() {
    let merge = plan("side", false, Some("main"), false);
    assert_eq!(merge.moved(&head(Some("main")), Some(TIP)), None);
    let other = merge.moved(&head(Some("topic")), Some(TIP)).unwrap();
    assert!(
        other.starts_with("HEAD moved since the question"),
        "{other}"
    );
    let moved = Head {
        id: Some("3333333333333333333333333333333333333333".into()),
        branch: Some(b"main".to_vec()),
    };
    assert!(merge.moved(&moved, Some(TIP)).is_some());
    let tip = merge.moved(&head(Some("main")), Some(HEAD)).unwrap();
    assert_eq!(tip, "side moved since the question: m asks again");
    assert!(merge.moved(&head(Some("main")), None).is_some());
}

#[test]
fn a_conflict_says_what_to_do_and_a_squash_s_that_there_is_nothing_to_abort() {
    let output = "Auto-merging a\nCONFLICT (content): Merge conflict in a\n";
    let squash = plan("side", false, Some("main"), true).failed(output, false);
    assert!(squash.contains("leaves no merge to abort"), "{squash}");
    let merge = plan("side", false, Some("main"), false).failed(output, true);
    assert!(
        merge.starts_with("git merge --no-ff side stopped on a conflict"),
        "{merge}"
    );
    assert_eq!(
        plan("side", false, Some("main"), true).done(),
        "Squashed side into the index: c c commits it"
    );
}
