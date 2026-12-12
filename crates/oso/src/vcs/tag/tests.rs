//! Tests of a tag's plan: each act's arguments, its question and words, what a failure says,
//! and the remote's id read from `ls-remote`.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system.

use super::{TagAct, TagPlan, remote_id};

const ID: &str = "1111111111111111111111111111111111111111";

fn plan(act: TagAct) -> TagPlan {
    TagPlan {
        name: "v1".into(),
        act,
        id: ID.into(),
        remote: (act != TagAct::Delete).then(|| "origin".to_owned()),
    }
}

#[test]
fn a_delete_gives_git_the_id_asked_about_and_a_push_its_tag_in_full() {
    assert_eq!(
        plan(TagAct::Delete).args(),
        ["update-ref", "-d", "refs/tags/v1", ID]
    );
    assert_eq!(
        plan(TagAct::Push).args(),
        [
            "push",
            "--progress",
            "--",
            "origin",
            "refs/tags/v1:refs/tags/v1"
        ]
    );
    assert_eq!(
        plan(TagAct::DeleteRemote).args(),
        [
            "push",
            "--progress",
            &format!("--force-with-lease=refs/tags/v1:{ID}"),
            "--",
            "origin",
            ":refs/tags/v1"
        ]
    );
}

#[test]
fn each_question_names_the_tag_its_id_and_the_remote() {
    assert!(
        plan(TagAct::Delete)
            .question()
            .starts_with("Delete the tag v1 (1111111)?")
    );
    assert_eq!(
        plan(TagAct::Push).question(),
        "Push the tag v1 (1111111) to origin?"
    );
    assert!(
        plan(TagAct::DeleteRemote)
            .question()
            .starts_with("Delete the tag v1 (1111111) from origin?")
    );
    let odd = TagPlan {
        name: "a\u{202e}b".into(),
        ..plan(TagAct::Push)
    };
    assert!(!odd.question().contains('\u{202e}'));
    assert_eq!(
        plan(TagAct::Delete).done(),
        "Deleted the tag v1 (was 1111111)"
    );
}

#[test]
fn a_tag_that_moved_or_a_remote_s_other_tag_says_so() {
    let delete = plan(TagAct::Delete)
        .failed("error: cannot lock ref 'refs/tags/v1': is at 2222222 but expected 1111111\n");
    assert_eq!(
        delete,
        "The tag v1 moved since the question: t k asks again"
    );
    let remote = plan(TagAct::DeleteRemote).failed(" ! [rejected] (delete) -> v1 (stale info)\n");
    assert_eq!(
        remote,
        "origin's tag v1 moved since the question: t K asks again"
    );
    let push = plan(TagAct::Push).failed(" ! [rejected] v1 -> v1 (already exists)\n");
    assert!(push.contains("does not push over"), "{push}");
}

#[test]
fn the_remote_s_id_is_read_only_for_the_tag_asked_about() {
    let out = format!("{ID}\trefs/tags/v10\n{ID}\trefs/tags/v1\n");
    assert_eq!(remote_id(out.as_bytes(), "v1").as_deref(), Some(ID));
    assert_eq!(remote_id(b"zz\trefs/tags/v1\n", "v1"), None);
    assert_eq!(remote_id(b"", "v1"), None);
}
