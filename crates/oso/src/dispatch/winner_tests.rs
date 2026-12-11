//! `C-c <left>` and `C-c <right>` through the dispatcher (ADR 0280): in a file's buffer, in a
//! terminal in semi-char mode, over a page, and with a buffer float open, which hides first.
//!
//! Must not depend on: `app`, winit, CEF or the terminal's thread; the host's part is the
//! requests the editor holds.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, Status};
use oso_core::frame::FrameSize;

use super::Dispatcher;
use super::terminal_tests::{in_terminal, send, sent};

/// A file's buffer in a frame of 40 by 160.
fn on_a_file() -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 160,
    });
    (Dispatcher::new(), editor)
}

fn windows(editor: &Editor) -> usize {
    editor.frame().windows().len()
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn c_c_left_undoes_c_x_1_and_c_c_right_undoes_the_undo() {
    let (mut d, mut editor) = on_a_file();
    send(&mut d, &mut editor, "C-x 3 C-x 2");
    assert_eq!(windows(&editor), 3);
    let selected = editor.window().id();
    send(&mut d, &mut editor, "C-x 1");
    assert_eq!(windows(&editor), 1);
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(windows(&editor), 3);
    assert_eq!(editor.window().id(), selected);
    assert_eq!(echo(&editor), "Winner undo (1 / 3)");
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(windows(&editor), 2);
    assert_eq!(echo(&editor), "Winner undo (2 / 3)");
    send(&mut d, &mut editor, "C-c <right>");
    assert_eq!(windows(&editor), 1, "back to before the undos");
    assert_eq!(echo(&editor), "Winner undid undo");
    send(&mut d, &mut editor, "C-c <right>");
    assert_eq!(echo(&editor), "Previous command was not a `winner-undo'");
}

#[test]
fn at_the_oldest_layout_it_says_so() {
    let (mut d, mut editor) = on_a_file();
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(windows(&editor), 1);
    assert_eq!(
        echo(&editor),
        "No further window configuration undo information"
    );
}

#[test]
fn in_a_terminal_the_keys_are_oso_s_and_nothing_reaches_the_program() {
    let (mut d, mut editor) = in_terminal();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 160,
    });
    send(&mut d, &mut editor, "C-x 2");
    send(&mut d, &mut editor, "C-x 1");
    assert_eq!(windows(&editor), 1);
    let _ = sent(&mut d, &mut editor);
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(windows(&editor), 2);
    assert!(sent(&mut d, &mut editor).is_empty());
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
#[test]
fn over_a_page_the_keys_are_oso_s() {
    let (mut d, mut editor) = on_a_file();
    let page = editor.add_page_buffer("*web: example.com*");
    send(&mut d, &mut editor, "C-x 2");
    editor.show(page);
    send(&mut d, &mut editor, "C-x 1");
    assert_eq!(windows(&editor), 1);
    let key = |name: &str| name.parse().unwrap();
    // In a field too, `C-c` is oso's, and so is the key after it.
    assert!(d.page_takes(&editor, key("C-c"), true));
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(windows(&editor), 2);
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
#[test]
fn a_buffer_float_hides_and_the_undo_acts_beneath() {
    use oso_core::frame::{Bound, FloatPlace, Percent};
    let (mut d, mut editor) = on_a_file();
    send(&mut d, &mut editor, "C-x 2");
    let page = editor.add_page_buffer("*web: calendar.example*");
    let centre = FloatPlace::Centred {
        columns: Bound {
            max: usize::MAX,
            share: Percent::new(62),
            least: 100,
        },
        rows: Bound {
            max: usize::MAX,
            share: Percent::new(62),
            least: 0,
        },
    };
    editor.open_page_float(page, centre).unwrap();
    send(&mut d, &mut editor, "C-c <left>");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(windows(&editor), 1);
}
