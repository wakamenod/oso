//! Tests of the tag commands: what each head asks of the host, the prompts' answers, the
//! question's `y`, and refusals outside a status.
//!
//! Must not depend on: `app` or winit.

use oso_core::command::Args;
use oso_core::editor::{Editor, GitRequest, TagAction};

use super::{TAG_REMOTES_LIST, TAGS_LIST, listed_takes_input};
use crate::commands::tests::{editor, run};

fn in_status() -> (Editor, oso_core::buffer::BufferId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let id = editor.add_git_status(project, "*git: p*");
    editor.show(id);
    (editor, id)
}

#[test]
fn each_head_asks_for_its_action() {
    let (mut editor, buffer) = in_status();
    for name in ["git-tag-delete", "git-tag-push", "git-tag-delete-remote"] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert!(result.is_ok(), "{name}");
    }
    let tag = |action| GitRequest::Tag { buffer, action };
    assert_eq!(
        editor.take_git_requests(),
        [
            tag(TagAction::Delete),
            tag(TagAction::Push),
            tag(TagAction::DeleteRemote),
        ]
    );
}

#[test]
fn the_question_s_command_runs_only_as_its_y() {
    let (mut editor, _) = in_status();
    let (result, _) = run(&mut editor, "git-tag-confirmed", Args::NONE);
    assert!(result.is_err());
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn outside_a_status_the_heads_say_so() {
    let mut editor = editor("text\n");
    for name in ["git-tag-delete", "git-tag-push", "git-tag-delete-remote"] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert!(result.is_err(), "{name}");
    }
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn the_tag_s_prompt_takes_a_name_typed_and_the_remote_s_only_one_listed() {
    assert!(listed_takes_input(TAGS_LIST));
    assert!(!listed_takes_input(TAG_REMOTES_LIST));
}
