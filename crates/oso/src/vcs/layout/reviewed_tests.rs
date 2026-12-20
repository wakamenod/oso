//! What a review from a line of the status is of (ADR 0127).
//!
//! Must not depend on: `app`, `dispatch` or winit; these are pure functions' tests.

use oso_core::editor::ScopeKind;

use super::tests::laid;
use super::{Section, View};

#[test]
fn a_review_from_a_line_is_of_its_commit_its_section_or_every_change() {
    let mut view = View::default();
    view.open_file(Section::Unstaged, b"src/a.rs".to_vec());
    let built = laid(&view).built;
    let of = |wanted: Section| {
        let rows = built.rows.iter().enumerate();
        let lines = rows.filter(move |(_, row)| row.section() == Some(wanted));
        lines
            .map(|(line, _)| built.reviewed(line))
            .collect::<Vec<_>>()
    };
    let unstaged = of(Section::Unstaged);
    assert!(unstaged.len() > 5, "its heading, files and hunks");
    assert!(
        unstaged
            .iter()
            .all(|one| *one == (ScopeKind::Unstaged, None))
    );
    let staged = of(Section::Staged);
    assert!(!staged.is_empty() && staged.iter().all(|one| *one == (ScopeKind::Staged, None)));
    for section in [Section::Untracked, Section::Unmerged] {
        assert!(
            of(section)
                .iter()
                .all(|one| *one == (ScopeKind::Uncommitted, None))
        );
    }
    assert_eq!(built.reviewed(0), (ScopeKind::Uncommitted, None));
    assert_eq!(built.reviewed(9_999), (ScopeKind::Uncommitted, None));
}
