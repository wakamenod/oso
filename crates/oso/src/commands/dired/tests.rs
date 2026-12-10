//! Tests of the directory editor's commands: what they ask of the host, and moving by rows.
//!
//! Must not depend on: `app` or winit.

use std::path::PathBuf;

use oso_core::command::Args;
use oso_core::editor::{Editor, Listing, ListingRequest, ListingShown};
use oso_core::load::decode_all;
use oso_core::syntax::Highlights;

use crate::commands::tests::{cursor, editor, run};

pub(super) const TEXT: &str = "  ~/d/:\n  drwx  .\n  drwx  ..\n  -rw-  a.md\n  -rw-  b.md\n";

/// An editor showing a listing of `/tmp/d` with four rows, point on `a.md`.
pub(super) fn listed() -> (Editor, oso_core::buffer::BufferId) {
    listed_text(TEXT, 4)
}

/// An editor showing `text` as a listing of `/tmp/d` with `rows` rows under a one-line header,
/// point on the third row's name.
fn listed_text(text: &str, rows: usize) -> (Editor, oso_core::buffer::BufferId) {
    let mut editor = editor("");
    let id = editor.add_listing(PathBuf::from("/tmp/d"));
    editor.show(id);
    let shown = ListingShown {
        record: Listing {
            directory: PathBuf::from("/tmp/d"),
            header_lines: 1,
            name_column: 8,
            rows,
            details: true,
            order: oso_core::editor::ListingOrder::Name,
            note: String::new(),
            switches: String::new(),
            marked: 0,
            flagged: 0,
        },
        highlights: Highlights::new(text.len()),
        resolved: Some(vec![PathBuf::from("/tmp/d")]),
        line: 3,
        lines: Vec::new(),
    };
    editor.set_listing_text(id, decode_all(text.as_bytes(), Default::default()), shown);
    (editor, id)
}

#[test]
fn n_and_p_move_by_rows_to_the_names_and_stay_in_the_listing() {
    let (mut editor, _) = listed();
    let (result, _) = run(&mut editor, "dired-next-line", Args::NONE);
    assert!(result.is_ok());
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap());
    let _ = run(&mut editor, "dired-next-line", Args::NONE);
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap());
    // Up past the first row, to the header's start, and no further: dired moves by lines.
    let _ = run(
        &mut editor,
        "dired-previous-line",
        Args::with_prefix(Some(oso_core::command::Prefix::Number(9))),
    );
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn ret_asks_for_the_row_at_point() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "dired-find-file", Args::NONE);
    let _ = run(&mut editor, "dired-find-file-other-window", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Visit {
                buffer: id,
                line: 3,
                other_window: false
            },
            ListingRequest::Visit {
                buffer: id,
                line: 3,
                other_window: true
            },
        ]
    );
}

#[test]
fn c_o_asks_to_show_the_row_at_point_in_another_window() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "dired-display-file", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Display {
            buffer: id,
            line: 3
        }]
    );
}

#[test]
fn the_listing_commands_ask_the_host() {
    let (mut editor, id) = listed();
    for name in [
        "dired-up-directory",
        "dired-revert",
        "dired-hide-details-mode",
        "dired-sort-toggle",
        "dired-jump",
    ] {
        assert!(run(&mut editor, name, Args::NONE).0.is_ok(), "{name}");
    }
    let _ = run(
        &mut editor,
        "dired-copy-filename-as-kill",
        Args::with_prefix(Some(oso_core::command::Prefix::Number(0))),
    );
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Up { buffer: id },
            ListingRequest::Revert { buffer: id },
            ListingRequest::ToggleDetails { buffer: id },
            ListingRequest::ToggleSort { buffer: id },
            ListingRequest::Up { buffer: id },
            ListingRequest::CopyNames {
                buffer: id,
                lines: vec![3],
                absolute: true
            },
        ]
    );
}

#[test]
fn outside_a_listing_they_say_so() {
    let mut editor = editor("text");
    let (result, _) = run(&mut editor, "dired-next-line", Args::NONE);
    assert_eq!(result.unwrap_err(), "Not in a directory listing");
    assert!(editor.take_listing_requests().is_empty());
}

#[test]
fn dired_jump_lists_the_files_directory_with_point_on_it() {
    let mut editor = editor("");
    let file = editor.add_buffer(oso_core::buffer::Buffer::visiting(PathBuf::from(
        "/src/oso/notes.md",
    )));
    editor.show(file);
    let _ = run(&mut editor, "dired-jump", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Open {
            directory: PathBuf::from("/src/oso"),
            point: Some("notes.md".into())
        }]
    );
}

#[test]
fn quit_window_shows_the_buffer_before() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "quit-window", Args::NONE);
    assert_ne!(editor.window().buffer(), id);
    assert!(editor.buffer(id).is_some());
}

#[test]
fn m_marks_the_row_and_moves_down_and_del_moves_up_and_unmarks() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "dired-mark", Args::NONE);
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap());
    let _ = run(&mut editor, "dired-unmark-backward", Args::NONE);
    assert_eq!(cursor(&editor), TEXT.find("a.md").unwrap());
    let _ = run(
        &mut editor,
        "dired-mark",
        Args::with_prefix(Some(oso_core::command::Prefix::Number(2))),
    );
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Mark {
                buffer: id,
                lines: vec![3],
                on: true
            },
            ListingRequest::Mark {
                buffer: id,
                lines: vec![3],
                on: false
            },
            ListingRequest::Mark {
                buffer: id,
                lines: vec![3, 4],
                on: true
            },
        ]
    );
}

#[test]
fn a_shown_region_marks_the_rows_it_covers_and_point_stays() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "set-mark-command", Args::NONE);
    let _ = run(&mut editor, "dired-next-line", Args::NONE);
    let at = cursor(&editor);
    let _ = run(&mut editor, "dired-mark", Args::NONE);
    assert_eq!(cursor(&editor), at);
    let requests = editor.take_listing_requests();
    assert_eq!(
        requests.last(),
        Some(&ListingRequest::Mark {
            buffer: id,
            lines: vec![3, 4],
            on: true
        })
    );
}

#[test]
fn u_and_t_ask_the_host() {
    let (mut editor, id) = listed();
    let _ = run(&mut editor, "dired-unmark-all-marks", Args::NONE);
    let _ = run(&mut editor, "dired-toggle-marks", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::UnmarkAll {
                buffer: id,
                mark: None
            },
            ListingRequest::ToggleMarks { buffer: id }
        ]
    );
}

#[test]
fn d_asks_the_host_for_the_rows_and_the_answers_confirm() {
    let (mut editor, id) = listed();
    let _ = run(
        &mut editor,
        "dired-do-delete",
        Args::with_prefix(Some(oso_core::command::Prefix::Number(2))),
    );
    let _ = run(&mut editor, "dired-do-delete-confirmed", Args::NONE);
    let _ = run(&mut editor, "dired-do-overwrite-confirmed", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Delete {
                buffer: id,
                lines: vec![3, 4]
            },
            ListingRequest::DeleteConfirmed,
            ListingRequest::OverwriteConfirmed,
        ]
    );
}

#[test]
fn the_operations_are_the_persons() {
    let registry = crate::commands::registry();
    for name in [
        "dired-do-copy",
        "dired-do-rename",
        "dired-do-delete",
        "dired-create-directory",
        "dired-do-delete-confirmed",
        "dired-do-overwrite-confirmed",
    ] {
        let id = registry.lookup(name).unwrap();
        assert_eq!(
            registry.get(id).unwrap().reach,
            oso_core::command::Reach::Person,
            "{name}"
        );
    }
}

/// Runs `name` with `answer` read in its prompt, and what it said if it failed.
pub(super) fn answered(editor: &mut Editor, name: &str, answer: &str) -> Result<(), String> {
    use oso_core::command::{Ctx, ExecuteError, Invocation};
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
        ExecuteError::Failed { error, .. } => error.message().to_owned(),
        other => panic!("{other}"),
    })
}

#[test]
fn j_sets_the_mark_where_point_was_and_asks_the_host_for_the_path_read() {
    let (mut editor, id) = listed();
    let at = cursor(&editor);
    assert!(answered(&mut editor, "dired-goto-file", "/tmp/d/b.md").is_ok());
    assert_eq!(editor.window().selections.primary().mark, Some(at));
    // Point moves once the host finds the row, which is its.
    assert_eq!(cursor(&editor), at);
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Goto {
            buffer: id,
            path: PathBuf::from("/tmp/d/b.md")
        }]
    );
}

#[test]
fn j_outside_a_listing_sets_no_mark_and_asks_nothing() {
    let mut editor = editor("text");
    let result = answered(&mut editor, "dired-goto-file", "/tmp/d/b.md");
    assert_eq!(result.unwrap_err(), "Not in a directory listing");
    assert_eq!(editor.window().selections.primary().mark, None);
    assert!(editor.take_listing_requests().is_empty());
}

#[test]
fn j_is_bound_in_a_listing_and_reads_a_path_as_emacs_does() {
    assert!(super::KEYS.contains(&("j", "dired-goto-file")));
    let registry = crate::commands::registry();
    let command = registry
        .get(registry.lookup("dired-goto-file").unwrap())
        .unwrap();
    assert_eq!(
        command.args,
        oso_core::command::ArgSpec::File {
            prompt: "Goto file:",
            history: "file"
        }
    );
    assert_eq!(command.reach, oso_core::command::Reach::Look);
}

/// A listing with `a.md` and `c.md` marked, point on `a.md`'s name.
const MARKED: &str =
    "  ~/d/:\n  drwx  .\n  drwx  ..\n* -rw-  a.md\n  -rw-  b.md\n* -rw-  c.md\n  -rw-  d.md\n";

/// What the echo area says.
fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

pub(super) fn at(editor: &mut Editor, offset: usize) {
    let window = editor.current_mut().0;
    let _ = window
        .selections
        .update(|selection: &mut oso_core::selection::Selection| {
            selection.cursor = offset;
            Ok::<(), ()>(())
        });
}

#[test]
fn m_braces_go_to_the_marked_rows_and_wrap_around_saying_so() {
    let (mut editor, _) = listed_text(MARKED, 6);
    let name = |name: &str| MARKED.find(name).unwrap();
    assert_eq!(cursor(&editor), name("a.md"));
    assert!(
        run(&mut editor, "dired-next-marked-file", Args::NONE)
            .0
            .is_ok()
    );
    assert_eq!(cursor(&editor), name("c.md"));
    assert_eq!(echo(&editor), "");
    let _ = run(&mut editor, "dired-next-marked-file", Args::NONE);
    assert_eq!(cursor(&editor), name("a.md"));
    assert_eq!(echo(&editor), "(Wraparound for next marked file)");
    let _ = run(&mut editor, "dired-prev-marked-file", Args::NONE);
    assert_eq!(
        cursor(&editor),
        name("c.md"),
        "up past the first, from the last"
    );
    // From b.md, the second marked row down counts again from the first: c.md, then a.md, c.md.
    at(&mut editor, name("b.md"));
    let two = Args::with_prefix(Some(oso_core::command::Prefix::Number(2)));
    let _ = run(&mut editor, "dired-next-marked-file", two);
    assert_eq!(cursor(&editor), name("c.md"));
    // At a marked row's start, as `C-a` leaves it, that row is the next.
    at(&mut editor, MARKED.find("* -rw-  a.md").unwrap());
    let _ = run(&mut editor, "dired-next-marked-file", Args::NONE);
    assert_eq!(cursor(&editor), name("a.md"));
    // More than there are, even counted again: point stays and it fails.
    let five = Args::with_prefix(Some(oso_core::command::Prefix::Number(5)));
    let (result, _) = run(&mut editor, "dired-next-marked-file", five);
    assert_eq!(result.unwrap_err(), "No next marked file");
    assert_eq!(cursor(&editor), name("a.md"));
}

#[test]
fn m_braces_with_no_marks_fail_and_stay() {
    let (mut editor, _) = listed();
    let at = cursor(&editor);
    for name in ["dired-next-marked-file", "dired-prev-marked-file"] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result.unwrap_err(), "No next marked file", "{name}");
        assert_eq!(cursor(&editor), at, "{name}");
    }
}

#[test]
fn directory_rows_and_kinds_are_asked_of_the_host() {
    let (mut editor, id) = listed();
    let three = Args::with_prefix(Some(oso_core::command::Prefix::Number(3)));
    let _ = run(&mut editor, "dired-next-dirline", three);
    let _ = run(&mut editor, "dired-prev-dirline", Args::NONE);
    let _ = run(&mut editor, "dired-mark-directories", Args::NONE);
    let u = Args::with_prefix(Some(oso_core::command::Prefix::Universal(1)));
    let _ = run(&mut editor, "dired-mark-symlinks", u);
    // With the region shown, the rows it covers.
    let _ = run(&mut editor, "set-mark-command", Args::NONE);
    let _ = run(&mut editor, "dired-next-line", Args::NONE);
    let _ = run(&mut editor, "dired-mark-directories", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Dirline {
                buffer: id,
                count: 3
            },
            ListingRequest::Dirline {
                buffer: id,
                count: -1
            },
            ListingRequest::MarkKind {
                buffer: id,
                kind: oso_core::editor::RowKind::Directory,
                lines: None,
                on: true
            },
            ListingRequest::MarkKind {
                buffer: id,
                kind: oso_core::editor::RowKind::Link,
                lines: None,
                on: false
            },
            ListingRequest::MarkKind {
                buffer: id,
                kind: oso_core::editor::RowKind::Directory,
                lines: Some(vec![3, 4]),
                on: true
            },
        ]
    );
}

#[test]
fn n_with_shift_selects_as_next_line_does() {
    use oso_core::command::{Ctx, Invocation};
    let (mut editor, _) = listed();
    let from = cursor(&editor);
    let registry = crate::commands::registry();
    let id = registry.lookup("dired-next-line").unwrap();
    let invocation = Invocation {
        shifted: true,
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(&mut editor, invocation);
    assert!(registry.execute(id, &mut ctx, Args::NONE).is_ok());
    let selections = &editor.window().selections;
    assert!(selections.mark_active().is_active());
    assert_eq!(selections.primary().mark, Some(from));
    assert_eq!(selections.primary().cursor, TEXT.find("b.md").unwrap());
}

#[test]
fn question_mark_says_the_main_keys() {
    let (mut editor, _) = listed();
    assert!(run(&mut editor, "dired-summary", Args::NONE).0.is_ok());
    assert_eq!(echo(&editor), super::SUMMARY);
}

#[test]
fn dired_s_other_keys_are_bound_in_a_listing() {
    for pair in [
        ("e", "dired-find-file"),
        ("C-n", "dired-next-line"),
        ("<down>", "dired-next-line"),
        ("C-p", "dired-previous-line"),
        ("<up>", "dired-previous-line"),
        (">", "dired-next-dirline"),
        ("<", "dired-prev-dirline"),
        ("?", "dired-summary"),
    ] {
        assert!(super::KEYS.contains(&pair), "{pair:?}");
    }
    for pair in [
        ("* m", "dired-mark"),
        ("* u", "dired-unmark"),
        ("* DEL", "dired-unmark-backward"),
        ("* !", "dired-unmark-all-marks"),
        ("* t", "dired-toggle-marks"),
        ("* /", "dired-mark-directories"),
        ("* @", "dired-mark-symlinks"),
        ("* C-n", "dired-next-marked-file"),
        ("* C-p", "dired-prev-marked-file"),
        ("M-}", "dired-next-marked-file"),
        ("M-{", "dired-prev-marked-file"),
    ] {
        assert!(super::MARK_KEYS.contains(&pair), "{pair:?}");
    }
}

mod header;
