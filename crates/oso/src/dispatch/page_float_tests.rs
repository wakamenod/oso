//! A page's keys in the buffer float, as the calendar's (ADR 0253): the page's own keys act in
//! it, `C-g` hides it, `C-c w c` asks the host for the calendar, which hides it, and another key
//! of oso's hides it and does what it does beneath.
//!
//! Must not depend on: `app`, winit or CEF; the host's part is the requests the editor holds.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{BrowserRequest, Editor};
use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};

use super::Dispatcher;
use super::terminal_tests::send;

/// The calendar's place: the floating terminal's size, centred.
const CENTRE: FloatPlace = FloatPlace::Centred {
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

/// A file's buffer in a frame of 42 by 200, and a page's buffer showing in the float over it.
fn in_float() -> (Dispatcher, Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let page = editor.add_page_buffer("*web: calendar.example*");
    editor.open_page_float(page, CENTRE).unwrap();
    (Dispatcher::new(), editor, page)
}

#[test]
fn a_page_s_keys_act_in_the_float_and_c_g_hides_it() {
    let (mut dispatcher, mut editor, page) = in_float();
    let _ = editor.take_browser_requests();
    send(&mut dispatcher, &mut editor, "j");
    assert_eq!(editor.buffer_float(), Some(page), "still open");
    assert!(matches!(
        editor.take_browser_requests().as_slice(),
        [BrowserRequest::Scroll { page: scrolled, .. }] if *scrolled == page
    ));
    send(&mut dispatcher, &mut editor, "C-g");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.current().1.name(), "main.rs");
}

#[test]
fn c_c_w_c_in_the_float_asks_the_host_and_leaves_hiding_to_it() {
    let (mut dispatcher, mut editor, page) = in_float();
    let _ = editor.take_browser_requests();
    send(&mut dispatcher, &mut editor, "C-c w c");
    assert_eq!(editor.take_browser_requests(), [BrowserRequest::Calendar]);
    assert_eq!(editor.buffer_float(), Some(page), "the host hides it");
    assert!(!dispatcher.menu_open());
}

#[test]
fn another_key_of_oso_s_hides_the_page_s_float_and_does_what_it_does_beneath() {
    let (mut dispatcher, mut editor, _) = in_float();
    let file = editor.tiled().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x 2");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.frame().windows().len(), 2, "split beneath");
    assert_eq!(editor.current().0.buffer(), file);
    let (mut dispatcher, mut editor, _) = in_float();
    send(&mut dispatcher, &mut editor, "M-x");
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.prompt().is_some(), "M-x asks beneath");
}
