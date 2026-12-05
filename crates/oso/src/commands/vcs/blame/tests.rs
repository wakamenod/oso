//! Tests of an annotation's commands: what `C-x v g` asks of the host from a file and with a
//! revision read, what an annotation's keys ask at point, refusals where they mean nothing,
//! and Emacs's keys.
//!
//! Must not depend on: `app` or winit.

use oso_core::command::{Args, Ctx, Invocation};
use oso_core::editor::{BlameAct, BlameTarget, Editor, GitRequest};

use super::KEYS;
use crate::commands::tests::{editor, run};

/// Runs `name` as if a prompt had read `answer` for it.
fn answered(editor: &mut Editor, name: &str, answer: &str) -> bool {
    let registry = crate::commands::registry();
    let command = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    registry.execute(command, &mut ctx, Args::NONE).is_ok()
}

#[test]
fn c_x_v_g_asks_for_the_files_text_or_a_revision_read() {
    let (mut editor, _) = crate::commands::review::tests::in_project(true);
    let buffer = editor.tiled().0.buffer();
    assert_eq!(run(&mut editor, "git-annotate", Args::NONE).0, Ok(()));
    assert!(answered(&mut editor, "git-annotate", " HEAD~2 "));
    assert!(!answered(&mut editor, "git-annotate", "  "));
    assert_eq!(
        editor.take_git_requests(),
        [
            GitRequest::Blame {
                buffer,
                target: BlameTarget::Buffer
            },
            GitRequest::Blame {
                buffer,
                target: BlameTarget::Revision("HEAD~2".into())
            },
        ]
    );
}

#[test]
fn a_buffer_of_no_file_is_not_annotated() {
    let mut editor = editor("text\n");
    assert!(run(&mut editor, "git-annotate", Args::NONE).0.is_err());
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn an_annotations_keys_ask_at_point_and_mean_nothing_elsewhere() {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    for name in ["git-annotate-visit", "git-annotate-refresh"] {
        assert!(run(&mut editor, name, Args::NONE).0.is_err(), "{name}");
    }
    let buffer = editor.add_git_blame(project, "*annotate: a.rs*");
    editor.show(buffer);
    assert_eq!(editor.git_blame_of(buffer), Some(project));
    for name in [
        "git-annotate-visit",
        "git-annotate-toggle-columns",
        "git-annotate-refresh",
    ] {
        assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
    }
    let act = |act| GitRequest::BlameAct {
        buffer,
        act,
        line: 0,
    };
    assert_eq!(
        editor.take_git_requests(),
        [
            act(BlameAct::Visit),
            act(BlameAct::ToggleColumns),
            act(BlameAct::Refresh)
        ]
    );
}

#[test]
fn the_keys_are_emacss() {
    let key = |key| {
        KEYS.iter()
            .find(|(keys, _)| *keys == key)
            .map(|(_, name)| *name)
    };
    assert_eq!(key("RET"), Some("git-annotate-visit"));
    assert_eq!(key("v"), Some("git-annotate-toggle-columns"));
    assert_eq!(key("g"), Some("git-annotate-refresh"));
    assert_eq!(key("q"), Some("quit-window"));
    // Step 2's: Emacs's revision keys.
    for (keys, name) in [
        ("a", "git-annotate-previous-to-line"),
        ("n", "git-annotate-next-revision"),
        ("p", "git-annotate-previous-revision"),
        ("j", "git-annotate-revision-at-line"),
        ("w", "git-annotate-working"),
        ("L", "git-annotate-log"),
        ("d", "git-annotate-diff"),
        ("=", "git-annotate-diff"),
        ("D", "git-annotate-changeset-diff"),
        // Step 3's.
        ("f", "git-annotate-find-revision"),
        // Step 4's: Emacs's `l` is the file's log.
        ("l", "git-annotate-file-log"),
    ] {
        assert_eq!(key(keys), Some(name), "{keys}");
    }
}

#[test]
fn the_revision_keys_ask_at_point_and_n_and_p_count_their_prefix() {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let buffer = editor.add_git_blame(project, "*annotate: a.rs*");
    editor.show(buffer);
    for (name, args) in [
        ("git-annotate-previous-to-line", Args::NONE),
        ("git-annotate-next-revision", Args::NONE),
        ("git-annotate-previous-revision", Args::NONE),
        ("git-annotate-previous-revision", Args::numeric(3)),
        ("git-annotate-revision-at-line", Args::NONE),
        ("git-annotate-working", Args::NONE),
        ("git-annotate-log", Args::NONE),
        ("git-annotate-diff", Args::NONE),
        ("git-annotate-changeset-diff", Args::NONE),
        ("git-annotate-find-revision", Args::NONE),
        ("git-annotate-file-log", Args::NONE),
    ] {
        assert_eq!(run(&mut editor, name, args).0, Ok(()), "{name}");
    }
    let act = |act| GitRequest::BlameAct {
        buffer,
        act,
        line: 0,
    };
    assert_eq!(
        editor.take_git_requests(),
        [
            act(BlameAct::PreviousToLine),
            act(BlameAct::Step { by: 1 }),
            act(BlameAct::Step { by: -1 }),
            act(BlameAct::Step { by: -3 }),
            act(BlameAct::RevisionAtLine),
            act(BlameAct::Working),
            act(BlameAct::Log),
            act(BlameAct::Diff),
            act(BlameAct::ChangesetDiff),
            act(BlameAct::FindRevision),
            act(BlameAct::FileLog),
        ]
    );
}
