//! Scenario tests of `trust-project` and `untrust-project` in a review and in source control's
//! buffers (ADR 0114, as amended): each acts on the project the buffer is of, and a `y` after the
//! window came to show another project asks again.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU. Unix only, as the trust tests
//! elsewhere are: a record of these paths trusts nothing on Windows.

use std::path::PathBuf;

use oso_core::editor::Editor;
use oso_core::project::{Found, RootIdentity, TrustChange};

use super::motion_tests::send;
use super::project_tests::{echo, in_oso, m_x};

/// Another project in the table, `/home/me/src/other`.
fn add_other(editor: &mut Editor) -> oso_core::project::ProjectId {
    editor.add_project(Found {
        root: RootIdentity {
            path: PathBuf::from("/home/me/src/other"),
            identity: Some(oso_core::project::DirIdentity::Device {
                device: 1,
                inode: 9,
            }),
        },
        worktree_of: None,
        checked_main: None,
    })
}

/// Opens a buffer of each kind that is of a project and has none of its own, all of `project`.
fn buffers_of(
    editor: &mut Editor,
    project: oso_core::project::ProjectId,
) -> [oso_core::buffer::BufferId; 6] {
    [
        editor.add_review(project, "*review*".into()).1,
        editor.add_git_status(project, "*git*"),
        editor.add_git_graph(project, "*git graph*"),
        editor.add_git_blame(project, "*blame*"),
        editor.add_git_pr(project, "*pull request*"),
        editor.add_git_pr_list(project, "*pull requests*"),
    ]
}

/// A review and each of source control's buffers is of a project (ADR 0114, as amended): both
/// commands act on that one, not on the file's shown before, and a `y` runs no git and opens no
/// review.
#[test]
fn a_review_and_source_controls_buffers_trust_the_project_they_are_of() {
    let (mut d, mut editor) = in_oso(Some(""));
    let other = add_other(&mut editor);
    for buffer in buffers_of(&mut editor, other) {
        editor.show(buffer);
        let name = editor.tiled().1.name().to_owned();
        assert_eq!(editor.tiled().1.project(), None, "{name}");
        m_x(&mut d, &mut editor, "trust-project", "");
        assert_eq!(
            editor.prompt().unwrap().label(),
            "Trust ~/src/other? Its code may run through language servers, formatters and git \
             hooks (y or n)",
            "{name}"
        );
        assert_eq!(editor.take_trust_changes(), [], "{name}");
        send(&mut d, &mut editor, "y");
        assert!(editor.project_trusted(other), "{name}");
        assert_eq!(echo(&editor), "Trusted ~/src/other", "{name}");
        assert_eq!(editor.take_trust_changes().len(), 1, "{name}");
        assert_eq!(editor.take_review_requests(), [], "{name}");
        assert_eq!(editor.take_git_requests(), [], "{name}");
        m_x(&mut d, &mut editor, "untrust-project", "");
        assert!(!editor.project_trusted(other), "{name}");
        assert_eq!(echo(&editor), "~/src/other is restricted again", "{name}");
        let untrust = TrustChange::Untrust(PathBuf::from("/home/me/src/other"));
        assert_eq!(editor.take_trust_changes(), [untrust], "{name}");
    }
}

/// A review's list of files is of the review's project too.
#[test]
fn a_reviews_list_of_files_trusts_the_reviews_project() {
    let (mut d, mut editor) = in_oso(Some(""));
    let other = add_other(&mut editor);
    let (id, review) = editor.add_review(other, "*review*".into());
    editor.show(review);
    let window = editor.window().id();
    let pane = editor.show_review_files(id, window).unwrap();
    editor.select_window(pane);
    assert_eq!(Some(editor.tiled().0.buffer()), editor.review_files(id));
    m_x(&mut d, &mut editor, "trust-project", "");
    let question = editor.prompt().unwrap().label().to_owned();
    assert!(question.starts_with("Trust ~/src/other?"), "{question}");
    send(&mut d, &mut editor, "y");
    assert!(editor.project_trusted(other));
}

/// A `y` given after the window came to show a buffer of another project asks about that one,
/// and the first is not trusted; nor is one at the same path in another directory.
#[test]
fn a_yes_after_the_window_shows_another_projects_review_or_status_asks_again() {
    let (mut d, mut editor) = in_oso(Some(""));
    let oso = editor.tiled().1.project().unwrap();
    let other = add_other(&mut editor);
    let replaced = editor.add_project(Found {
        root: RootIdentity {
            path: PathBuf::from("/home/me/src/oso"),
            identity: Some(oso_core::project::DirIdentity::Device {
                device: 1,
                inode: 8,
            }),
        },
        worktree_of: None,
        checked_main: None,
    });
    let (_, review) = editor.add_review(oso, "*review: uncommitted oso*".into());
    for (project, root) in [(other, "~/src/other"), (replaced, "~/src/oso")] {
        editor.show(review);
        m_x(&mut d, &mut editor, "trust-project", "");
        // The question waits; meanwhile the window beneath it shows another project's status.
        let window = editor.tiled().0.id();
        let status = editor.add_git_status(project, "*git*");
        editor.show_in(window, status);
        send(&mut d, &mut editor, "y");
        assert!(!editor.project_trusted(oso) && !editor.project_trusted(project));
        assert_eq!(editor.take_trust_changes(), []);
        let question = editor.prompt().unwrap().label().to_owned();
        assert!(
            question.starts_with(&format!("Trust {root}?")),
            "{question}"
        );
        send(&mut d, &mut editor, "n");
        assert_eq!(editor.take_trust_changes(), []);
    }
}
