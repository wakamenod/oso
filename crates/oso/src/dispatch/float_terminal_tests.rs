//! The floating terminal's keys through the dispatcher (ADR 0202): `` C-` `` asks the host for
//! it from anywhere, a terminal's program never gets it, `C-M-p` moves it only while it shows,
//! and another key of oso's hides it and does what it does beneath.
//!
//! Must not depend on: `app`, winit or the terminal's thread; the host's part is the requests
//! the editor holds.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, FloatAsk, TerminalRequest};
use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};

use super::Dispatcher;
use super::terminal_tests::{in_terminal, keys, send, sent};

/// The floating terminal's place at the center.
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

/// What commands asked of the host, the floating terminal's only.
fn float_asks(dispatcher: &mut Dispatcher, editor: &mut Editor) -> Vec<FloatAsk> {
    // The host takes what goes to programs first, which passes the rest on.
    let _ = dispatcher.take_terminal_sends(editor);
    editor
        .take_terminal_requests()
        .into_iter()
        .filter_map(|request| match request {
            TerminalRequest::Float(ask) => Some(ask),
            _ => None,
        })
        .collect()
}

/// A file's buffer in a frame of 42 by 200, and the floating terminal's buffer showing in
/// the float over it.
fn in_float() -> (Dispatcher, Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.open_terminal_float(terminal, CENTRE).unwrap();
    (Dispatcher::new(), editor, terminal)
}

#[test]
fn c_backtick_asks_for_the_floating_terminal_from_a_file_or_a_terminal() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
    let mut dispatcher = Dispatcher::new();
    send(&mut dispatcher, &mut editor, "C-`");
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Toggle]);
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-`");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Toggle]);
    // In char mode too, so that it always hides.
    send(&mut dispatcher, &mut editor, "C-c M-d C-`");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Toggle]);
}

#[test]
fn in_the_float_keys_go_to_its_program_and_c_backtick_and_c_m_p_are_oso_s() {
    let (mut dispatcher, mut editor, terminal) = in_float();
    send(&mut dispatcher, &mut editor, "l s RET q C-g C-v SPC");
    assert_eq!(
        sent(&mut dispatcher, &mut editor),
        keys("l s RET q C-g C-v SPC")
    );
    assert_eq!(editor.buffer_float(), Some(terminal), "still open");
    send(&mut dispatcher, &mut editor, "C-M-p");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::CyclePosition]
    );
    send(&mut dispatcher, &mut editor, "C-`");
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Toggle]);
    // Only the host closes it.
    assert_eq!(editor.buffer_float(), Some(terminal));
}

#[test]
fn c_m_p_in_a_terminal_not_in_the_float_goes_to_its_program() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-M-p");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-M-p"));
    assert!(float_asks(&mut dispatcher, &mut editor).is_empty());
}

#[test]
fn another_key_of_oso_s_hides_the_float_and_does_what_it_does_beneath() {
    let (mut dispatcher, mut editor, _) = in_float();
    let file = editor.tiled().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x 2");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.frame().windows().len(), 2, "split beneath");
    assert_eq!(editor.current().0.buffer(), file);
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    let (mut dispatcher, mut editor, _) = in_float();
    send(&mut dispatcher, &mut editor, "M-x");
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.prompt().is_some(), "M-x asks beneath");
}

#[test]
fn a_replay_waits_for_the_host_to_show_or_hide_the_float_before_its_next_key() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    let mut dispatcher = Dispatcher::new();
    // Recorded as the person typed it: `` C-` ``, which the host answered, then `a`.
    send(&mut dispatcher, &mut editor, "C-x ( C-` a C-x )");
    let _ = float_asks(&mut dispatcher, &mut editor);
    let file = editor.current().0.buffer();
    let before = editor.buffer(file).unwrap().text().to_string();
    send(&mut dispatcher, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    dispatcher.replay(&mut editor, until);
    // It stops at `` C-` ``, before `a`, for the host to act.
    assert!(dispatcher.host_asked());
    assert!(editor.macro_replaying());
    assert_eq!(editor.buffer(file).unwrap().text().to_string(), before);
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Toggle]);
    assert!(!dispatcher.host_asked(), "the host took it");
    // The host showed the float: `a` goes to its program, not into the file.
    editor.open_terminal_float(terminal, CENTRE).unwrap();
    while editor.macro_replaying() {
        dispatcher.replay(&mut editor, until);
    }
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("a"));
    assert_eq!(editor.buffer(file).unwrap().text().to_string(), before);
}

#[test]
fn c_tilde_and_c_m_backtick_ask_for_the_floating_terminal_in_and_out_of_it() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-~ C-M-`");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::ToggleCd, FloatAsk::WindowToggle]
    );
    let (mut dispatcher, mut editor, terminal) = in_float();
    send(&mut dispatcher, &mut editor, "C-~");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::ToggleCd]
    );
    send(&mut dispatcher, &mut editor, "C-M-`");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::WindowToggle]
    );
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(editor.buffer_float(), Some(terminal), "the host hides it");
}

#[test]
fn text_and_an_input_method_s_commit_in_the_float_go_to_its_program_and_keep_it() {
    let (mut dispatcher, mut editor, terminal) = in_float();
    let file = editor.tiled().0.buffer();
    let before = editor.buffer(file).unwrap().text().to_string();
    // Text from a key that types several characters, then a composition and its commit, as
    // the window system sends them (ADR 0069).
    dispatcher.insert_text(&mut editor, "ab");
    dispatcher.begin_composition(&mut editor);
    dispatcher.commit_text(&mut editor, "日本");
    let texts: Vec<_> = dispatcher
        .take_terminal_sends(&mut editor)
        .into_iter()
        .map(|(id, send)| match send {
            super::TerminalSend::Text(text) => (id, text),
            other => panic!("{other:?} sent"),
        })
        .collect();
    assert_eq!(
        texts,
        [(terminal, "ab".to_owned()), (terminal, "日本".to_owned())]
    );
    assert_eq!(editor.buffer_float(), Some(terminal), "still open");
    assert_eq!(editor.buffer(file).unwrap().text().to_string(), before);
}
