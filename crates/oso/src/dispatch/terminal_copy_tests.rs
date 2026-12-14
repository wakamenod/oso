//! Copy mode's keys through the dispatcher (ADR 0203): `C-c C-t` asks the host for a terminal's
//! copy, and in the copy, ghostel's keys go back to the terminal, a typed key and `RET` with
//! it, while every other key moves, marks and copies there.
//!
//! Must not depend on: `app`, winit or the terminal's thread; the host's part is the
//! requests the editor holds.

use oso_core::buffer::CopyMarks;
use oso_core::buffer::Mode;
use oso_core::editor::{CopyAt, Editor, TerminalRequest};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::terminal_tests::{in_session, in_terminal, send, sent};

/// What the host is asked to do with copy mode (ADR 0203), the only requests left for it.
fn copy_asks(dispatcher: &mut Dispatcher, editor: &mut Editor) -> Vec<TerminalRequest> {
    let _ = dispatcher.take_terminal_sends(editor);
    editor.take_terminal_requests()
}

/// A terminal's copy shown, with `text`, the point at its start.
fn in_copy(text: &str) -> (Dispatcher, Editor) {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(10, 40));
    let terminal = editor.add_terminal_buffer("*terminal*");
    editor.show(terminal);
    let copy = editor.add_internal_buffer("*terminal* (copy)", Mode::TerminalCopy);
    editor.set_internal_text(copy, text);
    let window = editor.window().id();
    editor.show_in(window, copy);
    (Dispatcher::new(), editor)
}

/// `C-c C-t`, ghostel's key, asks for copy mode in a terminal and in a session's terminal,
/// whose session mode left the key to it.
#[test]
fn c_c_c_t_asks_for_copy_mode_and_sends_nothing() {
    for (mut dispatcher, mut editor) in [in_terminal(), in_session()] {
        send(&mut dispatcher, &mut editor, "C-c C-t");
        assert!(sent(&mut dispatcher, &mut editor).is_empty());
        assert_eq!(
            copy_asks(&mut dispatcher, &mut editor),
            [TerminalRequest::CopyMode { at: CopyAt::Cursor }]
        );
    }
}

/// ghostel's fast exit: `q`, `C-g`, `C-c C-t` and `C-c C-j` go back with nothing sent, a typed
/// character and `RET` go back and are sent.
#[test]
fn a_copy_goes_back_on_its_keys_and_sends_the_key_typed() {
    let leave = |keys: &str| TerminalRequest::LeaveCopyMode {
        keys: super::terminal_tests::keys(keys),
    };
    for (typed, asked) in [
        ("q", TerminalRequest::LeaveCopyMode { keys: Vec::new() }),
        ("C-g", TerminalRequest::LeaveCopyMode { keys: Vec::new() }),
        (
            "C-c C-t",
            TerminalRequest::LeaveCopyMode { keys: Vec::new() },
        ),
        (
            "C-c C-j",
            TerminalRequest::LeaveCopyMode { keys: Vec::new() },
        ),
        ("a", leave("a")),
        ("RET", leave("RET")),
    ] {
        let (mut dispatcher, mut editor) = in_copy("one\ntwo");
        send(&mut dispatcher, &mut editor, typed);
        assert_eq!(copy_asks(&mut dispatcher, &mut editor), [asked], "{typed}");
    }
}

/// Every other key moves, searches and marks in the copy, which no key changes.
#[test]
fn a_copy_moves_marks_and_copies_with_m_w() {
    let (mut dispatcher, mut editor) = in_copy("one\ntwo three");
    send(&mut dispatcher, &mut editor, "C-n C-SPC M-f");
    assert!(copy_asks(&mut dispatcher, &mut editor).is_empty());
    send(&mut dispatcher, &mut editor, "M-w");
    assert_eq!(
        copy_asks(&mut dispatcher, &mut editor),
        [TerminalRequest::LeaveCopyMode { keys: Vec::new() }]
    );
    let newest = editor
        .kill_ring()
        .get(0)
        .map(oso_core::kill::KillEntry::joined);
    assert_eq!(newest.as_deref(), Some("two"));
    assert_eq!(editor.current().1.text().to_string(), "one\ntwo three");
}

/// `M-w` with no region only goes back, as ghostel's does.
#[test]
fn m_w_with_no_region_copies_nothing_and_goes_back() {
    let (mut dispatcher, mut editor) = in_copy("one");
    send(&mut dispatcher, &mut editor, "M-w");
    assert_eq!(
        copy_asks(&mut dispatcher, &mut editor),
        [TerminalRequest::LeaveCopyMode { keys: Vec::new() }]
    );
    assert!(editor.kill_ring().get(0).is_none());
}

/// `C-SPC` in semi-char mode is copy mode with the mark set, and `C-c M-p` copy mode at the
/// prompt before, as ghostel's; `C-c M-n` has no prompt after the cursor; char mode sends
/// `C-SPC` (ADR 0203).
#[test]
fn c_spc_and_c_c_m_p_enter_copy_mode_where_they_say() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-SPC");
    send(&mut dispatcher, &mut editor, "C-c M-p");
    send(&mut dispatcher, &mut editor, "C-c M-n");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        copy_asks(&mut dispatcher, &mut editor),
        [
            TerminalRequest::CopyMode { at: CopyAt::Mark },
            TerminalRequest::CopyMode {
                at: CopyAt::PreviousPrompt
            },
        ]
    );
    assert!(
        echo(&editor).contains("No prompt comes after"),
        "{}",
        echo(&editor)
    );
    send(&mut dispatcher, &mut editor, "C-c M-d C-SPC");
    assert_eq!(
        sent(&mut dispatcher, &mut editor),
        super::terminal_tests::keys("C-SPC")
    );
}

/// In a copy, `C-a` goes to a prompt's input on its line, else to the line's start, and
/// `C-c M-p` and `C-c M-n` go between prompts' inputs; `M->` is the text's end.
#[test]
fn a_copy_moves_by_its_prompts() {
    let (mut dispatcher, mut editor) = in_copy("$ ls\nout\n$ pwd\nout");
    let copy = editor.window().buffer();
    editor.set_copy_marks(
        copy,
        CopyMarks {
            prompts: vec![2, 11],
            ..CopyMarks::default()
        },
    );
    let point = |editor: &Editor| editor.window().selections.primary().cursor;
    send(&mut dispatcher, &mut editor, "C-e C-a");
    assert_eq!(point(&editor), 2, "the input, past `$ `");
    send(&mut dispatcher, &mut editor, "C-n C-e C-a");
    assert_eq!(point(&editor), 5, "a line with no prompt: its start");
    send(&mut dispatcher, &mut editor, "C-c M-n");
    assert_eq!(point(&editor), 11);
    send(&mut dispatcher, &mut editor, "C-c M-n");
    assert!(
        echo(&editor).contains("No more prompts"),
        "{}",
        echo(&editor)
    );
    send(&mut dispatcher, &mut editor, "C-c M-p");
    assert_eq!(point(&editor), 2);
    send(&mut dispatcher, &mut editor, "M->");
    assert_eq!(point(&editor), 18);
    assert!(copy_asks(&mut dispatcher, &mut editor).is_empty());
}

fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// `C-s` in a terminal, a session's among them, enters copy mode to search it (ADR 0203, step
/// 4); `C-r` stays the program's, as bash's reverse search; char mode sends `C-s` too.
#[test]
fn c_s_asks_for_a_copy_to_search_and_c_r_goes_to_the_program() {
    for (mut dispatcher, mut editor) in [in_terminal(), in_session()] {
        send(&mut dispatcher, &mut editor, "C-s");
        assert!(sent(&mut dispatcher, &mut editor).is_empty());
        assert_eq!(
            copy_asks(&mut dispatcher, &mut editor),
            [TerminalRequest::CopyMode { at: CopyAt::Search }]
        );
        send(&mut dispatcher, &mut editor, "C-r");
        assert_eq!(
            sent(&mut dispatcher, &mut editor),
            super::terminal_tests::keys("C-r")
        );
    }
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-c M-d C-s");
    assert_eq!(
        sent(&mut dispatcher, &mut editor),
        super::terminal_tests::keys("C-s")
    );
}

/// `consult-line`'s prompt given up with `C-g` is reported to the host, which leaves the copy
/// then; answered, it is not.
#[test]
fn a_search_given_up_is_told_to_the_host_and_one_answered_is_not() {
    let (mut dispatcher, mut editor) = in_copy("one\ntwo three");
    let _ = dispatcher.run_as_key(&mut editor, "consult-line");
    assert!(editor.prompt().is_some(), "the search opens");
    send(&mut dispatcher, &mut editor, "C-g");
    assert!(editor.prompt().is_none());
    assert_eq!(dispatcher.take_given_up(), ["consult-line"]);
    assert!(dispatcher.take_given_up().is_empty(), "taken once");
    let _ = dispatcher.run_as_key(&mut editor, "consult-line");
    send(&mut dispatcher, &mut editor, "t w o RET");
    assert!(dispatcher.take_given_up().is_empty());
}

/// The floating terminal's copy in the float takes a tiled window's keys, with the floating
/// terminal's as its minor mode's (ADR 0268): motion, the mark and isearch act in it, and a key
/// nothing binds leaves it open, where any other float closes; `` C-` `` asks to hide the float,
/// and `q` goes back.
#[test]
fn the_float_s_copy_takes_a_tiled_window_s_keys_and_the_floating_terminal_s() {
    use oso_core::editor::FloatAsk;
    use oso_core::frame::{Bound, FloatPlace, Percent};
    let share = Bound {
        max: usize::MAX,
        share: Percent::new(62),
        least: 0,
    };
    let place = FloatPlace::Centred {
        columns: share,
        rows: share,
    };
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(30, 120));
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.open_terminal_float(terminal, place).unwrap();
    let copy = editor.add_internal_buffer("*float-terminal* (copy)", Mode::TerminalCopy);
    editor.set_internal_text(copy, "one\ntwo three");
    editor.show_in_terminal_float(copy, place).unwrap();
    let mut dispatcher = Dispatcher::new();
    send(&mut dispatcher, &mut editor, "C-n C-SPC M-f");
    assert!(copy_asks(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(editor.buffer_float(), Some(copy));
    let selection = *editor.window().selections.primary();
    assert_eq!((selection.mark, selection.cursor), (Some(4), 7));
    send(&mut dispatcher, &mut editor, "C-s t h r RET");
    assert_eq!(editor.window().selections.primary().cursor, 11);
    assert!(
        editor.buffer_float_layout().is_some(),
        "isearch in it keeps it shown"
    );
    send(&mut dispatcher, &mut editor, "C-c C-z");
    assert!(
        editor.buffer_float_layout().is_some(),
        "an unbound key leaves it open"
    );
    send(&mut dispatcher, &mut editor, "C-`");
    assert_eq!(
        copy_asks(&mut dispatcher, &mut editor),
        [TerminalRequest::Float(FloatAsk::Toggle(None))]
    );
    send(&mut dispatcher, &mut editor, "q");
    assert_eq!(
        copy_asks(&mut dispatcher, &mut editor),
        [TerminalRequest::LeaveCopyMode { keys: Vec::new() }]
    );
}

/// A session's terminal's copy takes session mode's keys over copy mode's, and they act on its
/// terminal's session; a plain terminal's copy takes none (ADR 0268, step 2).
#[test]
fn a_session_s_copy_takes_session_mode_s_keys_for_its_terminal() {
    use oso_core::editor::SessionRequest;
    let (mut dispatcher, mut editor) = in_copy("$ ls\nout");
    let copy = editor.window().buffer();
    let terminal = (editor.buffers())
        .map(|(id, _)| id)
        .find(|&id| id != copy && editor.buffer(id).is_some_and(|b| b.is_terminal()))
        .expect("the terminal");
    let marks = CopyMarks {
        terminal: Some(terminal),
        ..CopyMarks::default()
    };
    editor.set_copy_marks(copy, marks);
    send(&mut dispatcher, &mut editor, "C-c C-r");
    assert!(editor.take_session_requests().is_empty(), "no session yet");
    editor.set_hosts_session(terminal, true);
    send(&mut dispatcher, &mut editor, "C-c C-r");
    assert_eq!(
        editor.take_session_requests(),
        [SessionRequest::Resume(terminal)]
    );
    assert_eq!(editor.window().buffer(), copy, "the copy still shows");
}

/// In semi-char mode, `C-c C-j` opens an agent's question that waits, as the modeline's
/// `⚠ Agent asks · C-c C-j` says (ADR 0315), in a terminal and in a session's; with none it
/// changes nothing, and nothing goes to the program either way.
#[test]
fn c_c_c_j_opens_an_agents_question_that_waits() {
    for (mut dispatcher, mut editor) in [in_terminal(), in_session()] {
        send(&mut dispatcher, &mut editor, "C-c C-j");
        assert!(editor.prompt().is_none());
        editor
            .for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer"))
            .unwrap();
        assert!(editor.prompt().is_none(), "it waits");
        send(&mut dispatcher, &mut editor, "C-c C-j");
        assert!(editor.prompt().is_some_and(|prompt| prompt.from_agent()));
        assert!(editor.waiting_prompts().is_empty());
        assert!(sent(&mut dispatcher, &mut editor).is_empty());
        assert!(copy_asks(&mut dispatcher, &mut editor).is_empty());
    }
}
