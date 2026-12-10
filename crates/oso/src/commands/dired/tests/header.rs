//! The header line of a listing (ADR 0134, "The header line, after step 1b"): point goes there
//! as in dired, and the commands that act on a row ask the host for its line, which names none.
//!
//! Must not depend on: `app` or winit.

use std::path::PathBuf;

use oso_core::command::Args;
use oso_core::editor::{Editor, ListingRequest};

use super::{TEXT, answered, at, listed};
use crate::commands::tests::{cursor, run};

/// Puts the cursor on the row of `.`, the first, at its name.
fn on_first_row(editor: &mut Editor) {
    at(editor, TEXT.find(".\n").unwrap());
}

#[test]
fn p_from_the_first_row_goes_onto_the_header_and_n_back() {
    let (mut editor, _) = listed();
    on_first_row(&mut editor);
    let _ = run(&mut editor, "dired-previous-line", Args::NONE);
    assert_eq!(cursor(&editor), 0);
    // At the buffer's start it stays.
    let _ = run(&mut editor, "dired-previous-line", Args::NONE);
    assert_eq!(cursor(&editor), 0);
    let _ = run(&mut editor, "dired-next-line", Args::NONE);
    assert_eq!(cursor(&editor), TEXT.find(".\n").unwrap());
    // `C-p`, `p` and `<up>` are `dired-previous-line`.
    for key in ["p", "C-p", "<up>"] {
        assert!(
            super::super::KEYS.contains(&(key, "dired-previous-line")),
            "{key}"
        );
    }
}

#[test]
fn m_lt_goes_to_the_header() {
    let (mut editor, _) = listed();
    let _ = run(&mut editor, "beginning-of-buffer", Args::NONE);
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn on_the_header_the_row_commands_ask_for_its_line_which_names_no_file() {
    // The host finds no row there and says `No file on this line`, or for the operations `No
    // files specified`, as dired does.
    let (mut editor, id) = listed();
    at(&mut editor, 0);
    for name in [
        "dired-find-file",
        "dired-find-file-other-window",
        "dired-display-file",
        "dired-copy-filename-as-kill",
    ] {
        assert!(run(&mut editor, name, Args::NONE).0.is_ok(), "{name}");
    }
    assert!(answered(&mut editor, "dired-do-copy", "/tmp/e").is_ok());
    let _ = run(&mut editor, "dired-do-delete", Args::NONE);
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Visit {
                buffer: id,
                line: 0,
                other_window: false
            },
            ListingRequest::Visit {
                buffer: id,
                line: 0,
                other_window: true
            },
            ListingRequest::Display {
                buffer: id,
                line: 0
            },
            ListingRequest::CopyNames {
                buffer: id,
                lines: vec![0],
                absolute: false
            },
            ListingRequest::Copy {
                buffer: id,
                lines: vec![0],
                target: PathBuf::from("/tmp/e")
            },
            ListingRequest::Delete {
                buffer: id,
                lines: vec![0]
            },
        ]
    );
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn m_u_and_d_on_the_header_mean_every_row_and_point_stays() {
    // As dired's `dired-mark-subdir-files`: the host leaves out `.` and `..`.
    let (mut editor, id) = listed();
    let every = vec![1, 2, 3, 4];
    for name in ["dired-mark", "dired-unmark", "dired-flag-file-deletion"] {
        at(&mut editor, 0);
        let _ = run(
            &mut editor,
            name,
            Args::with_prefix(Some(oso_core::command::Prefix::Number(2))),
        );
        assert_eq!(cursor(&editor), 0, "{name}");
    }
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Mark {
                buffer: id,
                lines: every.clone(),
                on: true
            },
            ListingRequest::Mark {
                buffer: id,
                lines: every.clone(),
                on: false
            },
            ListingRequest::Flag {
                buffer: id,
                lines: every
            },
        ]
    );
}

#[test]
fn del_from_the_first_row_goes_onto_the_header_and_unmarks_nothing() {
    let (mut editor, id) = listed();
    on_first_row(&mut editor);
    let _ = run(&mut editor, "dired-unmark-backward", Args::NONE);
    assert_eq!(cursor(&editor), 0);
    // Its line names no row, so the host unmarks none, as in dired.
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Mark {
            buffer: id,
            lines: vec![0],
            on: false
        }]
    );
}
