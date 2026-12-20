//! Scenario tests of the picture viewer's float through the [`Dispatcher`](super::Dispatcher)
//! (ADR 0325): its own keys and image-mode's, which ask the host, and any other key closing it
//! and doing what it does beneath.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, ImageChange, ImageFit};
use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};

use super::menu_tests::echo;
use super::motion_tests::{at, cursors, send};

/// The viewer's float on a picture's file, over the file's buffer in `editor`.
fn viewing(editor: &mut Editor) -> BufferId {
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let path = PathBuf::from("/pictures/1.png");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.finish_empty();
    buffer.judge_secret(Some(&[path]));
    let id = editor.add_buffer(buffer);
    let cells = |max| Bound {
        max,
        share: Percent::new(100),
        least: 0,
    };
    let place = FloatPlace::Centred {
        columns: cells(80),
        rows: cells(20),
    };
    editor.open_picture_float(id, place).unwrap();
    id
}

#[test]
fn its_keys_and_image_modes_ask_the_host_and_leave_it_open() {
    for (key, change) in [
        ("n", ImageChange::Visit(1)),
        ("<right>", ImageChange::Visit(1)),
        ("p", ImageChange::Visit(-1)),
        ("<left>", ImageChange::Visit(-1)),
        ("RET", ImageChange::InWindow),
        ("f", ImageChange::Frame(1)),
        ("b", ImageChange::Frame(-1)),
        ("i +", ImageChange::Zoom(1.2)),
        ("s w", ImageChange::Fit(ImageFit::Window)),
    ] {
        let (mut d, mut editor) = at("abc", &[1]);
        let id = viewing(&mut editor);
        send(&mut d, &mut editor, key);
        let asked: Vec<_> = (editor.take_image_requests().into_iter())
            .map(|request| (request.window, request.buffer, request.change))
            .collect();
        assert_eq!(asked, [(editor.window().id(), id, change)], "{key}");
        assert_eq!(editor.buffer_float(), Some(id), "{key} keeps it open");
    }
}

#[test]
fn c_c_c_c_says_to_open_the_picture_in_a_window() {
    let (mut d, mut editor) = at("abc", &[1]);
    let id = viewing(&mut editor);
    send(&mut d, &mut editor, "C-c C-c");
    assert_eq!(editor.buffer_float(), Some(id));
    assert!(editor.take_image_requests().is_empty());
    assert!(editor.buffer(id).unwrap().is_image(), "no text of it shows");
    assert_eq!(echo(&editor), "Open the picture in a window first (RET)");
}

#[test]
fn q_and_c_g_close_it_and_any_other_key_acts_beneath() {
    for (key, cursor) in [("q", 1), ("C-g", 1), ("M-f", 3), ("M-b", 0)] {
        let (mut d, mut editor) = at("abc", &[1]);
        let tiled = editor.window().id();
        viewing(&mut editor);
        send(&mut d, &mut editor, key);
        assert_eq!(editor.buffer_float(), None, "{key}");
        assert_eq!(editor.window().id(), tiled);
        assert_eq!(cursors(&editor), [cursor], "{key}");
        assert!(editor.take_image_requests().is_empty(), "{key}");
    }
}
