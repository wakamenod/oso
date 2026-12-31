//! Tests of what a save's run may take the place of, and of what is said when it does not run (ADR 0361, step 9c).
//!
//! Must not depend on: the UI thread, files or processes.

use std::path::{Path, PathBuf};
use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;

use super::super::offered::Row;
use super::super::program::Program;
use super::super::results::TestTool;
use super::super::test_command::TestCommand;
use super::{Asked, Compiling, NotTested, cells, gives_way, not_saved};

fn tests() -> Asked {
    let command = TestCommand {
        program: Program::Named("cargo"),
        words: vec!["test".to_owned()],
        directory: PathBuf::from("/w"),
    };
    let row = Row::of_tests(Path::new("/w"), command, TestTool::Cargo).unwrap();
    Asked::of_row(PathBuf::from("/w"), row)
}

fn going(asked: Asked, then: Option<Asked>) -> Compiling {
    Compiling {
        asked,
        started: Instant::now(),
        stopping: then.is_some(),
        then,
    }
}

#[test]
fn a_save_s_run_takes_the_place_of_tests_alone() {
    let typed = || Asked {
        row: None,
        ..tests()
    };
    let recipe = || {
        Asked::of_row(
            PathBuf::from("/w"),
            Row::of_build("", &["build".to_owned()], "TOLD"),
        )
    };
    let debugged = || Asked {
        debug: Some(1),
        ..tests()
    };
    assert!(gives_way(&going(tests(), None)));
    assert!(gives_way(&going(tests(), Some(tests()))));
    for other in [typed(), recipe(), debugged()] {
        assert!(!gives_way(&going(other.clone(), None)), "{other:?}");
        // Nor of a command of the person's that waits for tests to stop.
        assert!(!gives_way(&going(tests(), Some(other))));
    }
}

#[test]
fn an_unsaved_file_is_named_and_more_are_counted() {
    let mut editor = Editor::default();
    let ids: Vec<BufferId> = ["src/a.rs", "b.rs", "c.rs"]
        .map(|name| editor.add_buffer(Buffer::visiting(Path::new("/w").join(name))))
        .into();
    let said = |files: &[BufferId]| not_saved(&editor, Path::new("/w"), files).whole;
    assert_eq!(said(&ids[..1]), "Tests not run: src/a.rs is not saved");
    assert_eq!(
        said(&ids[..2]),
        "Tests not run: src/a.rs and 1 more file are not saved"
    );
    assert_eq!(
        said(&ids),
        "Tests not run: src/a.rs and 2 more files are not saved"
    );
}

fn unsaved(path: &str) -> NotTested {
    let mut editor = Editor::default();
    let id = editor.add_buffer(Buffer::visiting(Path::new("/w").join(path)));
    not_saved(&editor, Path::new("/w"), &[id])
}

/// Beside a reload of the same save (ADR 0343, step 8): the directories go first, then the reload's part.
#[test]
fn after_a_reload_the_file_is_named_as_the_line_has_room() {
    let why = unsaved("lib/src/b.dart");
    let reloaded = "Reloaded app in 320 ms";
    let whole = "Reloaded app in 320 ms. Tests not run: lib/src/b.dart is not saved";
    let short = "Reloaded app in 320 ms. Tests not run: b.dart is not saved";
    let after = |columns| why.after(reloaded, columns);
    assert_eq!(after(cells(whole)).as_deref(), Some(whole));
    assert_eq!(after(cells(whole) - 1).as_deref(), Some(short));
    assert_eq!(after(cells(short)).as_deref(), Some(short));
    assert_eq!(after(cells(short) - 1), None);
    let alone = "Tests not run: lib/src/b.dart is not saved";
    assert_eq!(why.alone(cells(alone)), alone);
    assert_eq!(
        why.alone(cells(alone) - 1),
        "Tests not run: b.dart is not saved"
    );
    // A line that ends has no second end, and a wide sign takes two cells.
    let ended = why.after("app: reload failed: no.", 80);
    assert!(ended.is_some_and(|line| line.starts_with("app: reload failed: no. Tests ")));
    assert_eq!(cells("駅.dart"), 7);
}
