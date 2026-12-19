//! Scenario tests of a git status's keys through the [`Dispatcher`] (ADR 0127): `q` leaves the
//! status for the buffer it was opened over, after a buffer opened from it was left with `q`
//! (ADR 0245). And the review menu over it, which reviews the status's project (ADR 0122).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, GitShown};
use oso_core::load::decode_all;
use oso_core::syntax::Highlights;

use super::Dispatcher;
use super::motion_tests::send;

const TEXT: &str = "Head:     main\n\nUntracked files (1)\n?  a.txt\n";

/// A dispatcher and an editor in a trusted project, showing its status over `a.rs`.
fn status_over_a_file() -> (Dispatcher, Editor, BufferId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let status = editor.add_git_status(project, "*git: oso*");
    editor.show(status);
    let shown = GitShown {
        highlights: Highlights::new(TEXT.len()),
        outline: Vec::new(),
        line: 0,
        lines: Vec::new(),
    };
    editor.set_git_text(
        status,
        decode_all(TEXT.as_bytes(), Default::default()),
        shown,
    );
    (Dispatcher::new(), editor, status)
}

fn shown(editor: &Editor) -> &str {
    editor.tiled().1.name()
}

#[test]
fn q_leaves_the_status_for_its_file_after_q_left_the_graph_it_opened() {
    let (mut d, mut editor, status) = status_over_a_file();
    let project = editor.git_status_of(status).unwrap();
    // `l l` shows the graph over the status, as the host shows it.
    let graph = editor.add_git_graph(project, "*git graph: oso*");
    editor.show(graph);
    send(&mut d, &mut editor, "q");
    assert_eq!(shown(&editor), "*git: oso*");
    // Not back to the graph: the window forgot it as `q` left it.
    send(&mut d, &mut editor, "q");
    assert_eq!(shown(&editor), "a.rs");
}

// Unix only, as the trust tests elsewhere are: without a drive, the path is not absolute on
// Windows, and a record of it trusts nothing there.
#[cfg(unix)]
#[test]
fn the_review_menu_over_a_status_reviews_its_project() {
    use oso_core::editor::{ReviewRequest, ScopeKind};
    let (mut d, mut editor, status) = status_over_a_file();
    let project = editor.git_status_of(status).unwrap();
    assert_eq!(editor.buffer(status).unwrap().project(), None);
    let _ = d.open_menu_named(&mut editor, "review");
    send(&mut d, &mut editor, "w");
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Open {
            project,
            scope: ScopeKind::Uncommitted,
            revision: None,
        }]
    );
    assert_eq!(d.menu_name(), None, "the head closed the menu");
}
