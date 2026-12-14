//! The floating terminal's keys through the dispatcher (ADR 0202): `` C-` `` asks the host for
//! it from anywhere, a terminal's program never gets it, `C-M-p` moves it and `C-c C-n` and
//! `C-c C-p` turn to another only while it shows, and another key of oso's hides it and does
//! what it does beneath.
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
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(None)]
    );
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-`");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(None)]
    );
    // In char mode too, so that it always hides.
    send(&mut dispatcher, &mut editor, "C-c M-d C-`");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(None)]
    );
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
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(None)]
    );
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

/// `C-c C-n` and `C-c C-p` show the next and the previous floating terminal while the float
/// shows one (ADR 0297), and its program gets neither key.
#[test]
fn c_c_c_n_and_c_c_c_p_in_the_float_ask_the_next_and_the_previous() {
    let (mut dispatcher, mut editor, terminal) = in_float();
    send(&mut dispatcher, &mut editor, "C-c C-n");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(float_asks(&mut dispatcher, &mut editor), [FloatAsk::Next]);
    send(&mut dispatcher, &mut editor, "C-c C-p");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Previous]
    );
    // Only the host shows another.
    assert_eq!(editor.buffer_float(), Some(terminal));
    // Another `C-c` key is still the program's.
    send(&mut dispatcher, &mut editor, "C-c C-x");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c C-x"));
}

/// Outside the float, a terminal's `C-c C-n` and `C-c C-p` are its program's, as before.
#[test]
fn c_c_c_n_and_c_c_c_p_in_a_terminal_not_in_the_float_go_to_its_program() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-c C-n C-c C-p");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c C-n C-c C-p"));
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
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(None)]
    );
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
        [FloatAsk::ToggleCd(None), FloatAsk::WindowToggle(None)]
    );
    let (mut dispatcher, mut editor, terminal) = in_float();
    send(&mut dispatcher, &mut editor, "C-~");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::ToggleCd(None)]
    );
    send(&mut dispatcher, &mut editor, "C-M-`");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::WindowToggle(None)]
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

/// Gives the side in front's floating terminals' names, as the host lists them.
fn list(editor: &mut Editor, names: &[&str]) {
    let items: std::sync::Arc<[oso_core::complete::Candidate]> = (names.iter())
        .map(|name| oso_core::complete::Candidate::new(*name, "", ""))
        .collect();
    editor.set_listed(crate::commands::terminal::float::LIST, items);
}

#[test]
fn c_u_on_each_key_asks_a_new_floating_terminal_s_name_offering_the_next_number() {
    for (key, made) in [
        ("C-`", FloatAsk::Toggle as fn(Option<String>) -> FloatAsk),
        ("C-~", FloatAsk::ToggleCd),
        ("C-M-`", FloatAsk::WindowToggle),
    ] {
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
        list(&mut editor, &["1"]);
        let mut dispatcher = Dispatcher::new();
        send(&mut dispatcher, &mut editor, &format!("C-u {key}"));
        // The number shows dim at the answer's right, not in the label (ADR 0315).
        let prompt = editor.prompt().unwrap();
        assert_eq!(prompt.label(), "New floating terminal: ", "{key}");
        assert_eq!(prompt.shown_default(), Some("2"), "{key}");
        // `RET` takes the number offered.
        send(&mut dispatcher, &mut editor, "RET");
        assert!(editor.prompt().is_none());
        assert_eq!(
            float_asks(&mut dispatcher, &mut editor),
            [made(Some("2".into()))],
            "{key}"
        );
        // A name typed is taken as typed.
        send(
            &mut dispatcher,
            &mut editor,
            &format!("C-u {key} b u i l d RET"),
        );
        assert_eq!(
            float_asks(&mut dispatcher, &mut editor),
            [made(Some("build".into()))],
            "{key}"
        );
    }
}

#[test]
fn a_name_the_side_has_or_with_an_angle_bracket_starts_nothing() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
    // The side in front's list, as the host gives it, has one named `build`.
    list(&mut editor, &["build"]);
    let mut dispatcher = Dispatcher::new();
    send(&mut dispatcher, &mut editor, "C-u C-` b u i l d RET");
    assert!(float_asks(&mut dispatcher, &mut editor).is_empty());
    send(&mut dispatcher, &mut editor, "C-u C-` a > RET");
    assert!(float_asks(&mut dispatcher, &mut editor).is_empty());
    // `1` names the first, which is free.
    send(&mut dispatcher, &mut editor, "C-u C-` 1 RET");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Toggle(Some("1".into()))]
    );
}

#[test]
fn find_lists_the_floating_terminals_as_the_host_gave_them_and_asks_for_the_one_picked() {
    use std::sync::Arc;

    use oso_core::complete::Candidate;

    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
    let listed: Arc<[Candidate]> = ["build", "1", "2"]
        .into_iter()
        .map(|name| Candidate::new(name, "", ""))
        .collect();
    editor.set_listed(crate::commands::terminal::float::LIST, listed);
    let mut dispatcher = Dispatcher::new();
    // The last one shown is first, as the host gave it: `RET` takes it.
    send(
        &mut dispatcher,
        &mut editor,
        "M-x t e r m i n a l - f l o a t - f i n d RET",
    );
    assert!(editor.prompt().is_some());
    send(&mut dispatcher, &mut editor, "RET");
    assert_eq!(
        float_asks(&mut dispatcher, &mut editor),
        [FloatAsk::Show("build".into())]
    );
}
