//! What a visit says as it opens a file: said before the window moves on to the file, which
//! counts as secret until its path is resolved, so that it stays.
//!
//! Must not depend on: the app or the disk; an editor stands in for the app, and a buffer
//! visiting a path for the file the app would show.

use std::path::PathBuf;

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, Status};

use super::super::say_then_go;

/// What the echo area shows.
fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn what_opened_is_said_before_the_window_moves_on_to_a_file_not_resolved_yet() {
    let mut editor = Editor::with_buffer(Buffer::new("*transcript*"));
    let transcript = editor.window().id();
    let path = PathBuf::from("/oso-visit-said/a.rs");
    let said = "Opened a.rs".to_owned();
    say_then_go(
        &mut editor,
        |editor| editor,
        said,
        |editor| {
            // As the app's visit shows it, before its path is resolved.
            let file = editor.add_buffer(Buffer::visiting(path));
            editor.show(file);
        },
    );
    assert_ne!(
        editor.window().id(),
        transcript,
        "opened in the next window"
    );
    assert!(editor.shows_secret(), "not resolved yet");
    assert_eq!(echo(&editor), "Opened a.rs");
    // Once the window moves on, as it does when the person goes elsewhere.
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    assert_eq!(echo(&editor), "Opened a.rs");
}
