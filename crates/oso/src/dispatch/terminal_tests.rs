//! Keys in a terminal through the dispatcher (ADR 0120, Q12): which reach the program as
//! requests for the host, which oso keeps, the `C-c` prefix, `C-q`, char mode, and how keys
//! sent to a program are recorded into a keyboard macro, but never at a password prompt.
//!
//! Must not depend on: `app`, winit or the terminal's thread; the host's part is the
//! requests the editor holds.

use oso_core::editor::Editor;
use oso_core::key::{KeyPress, KeySequence};
use oso_core::window::ViewSize;

use super::{Dispatcher, TerminalSend};
use crate::terminal::route::Input;

pub(super) fn keys(text: &str) -> Vec<KeyPress> {
    text.parse::<KeySequence>().unwrap().0
}

pub(super) fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, text: &str) {
    dispatcher.handle_keys(editor, keys(text));
}

pub(super) fn in_terminal() -> (Dispatcher, Editor) {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(10, 40));
    let terminal = editor.add_terminal_buffer("*terminal*");
    editor.show(terminal);
    (Dispatcher::new(), editor)
}

/// The keys waiting to go to programs, one send's after another's.
pub(super) fn sent(dispatcher: &mut Dispatcher, editor: &mut Editor) -> Vec<KeyPress> {
    dispatcher
        .take_terminal_sends(editor)
        .into_iter()
        .flat_map(|(_, send)| match send {
            TerminalSend::Keys(keys) => keys,
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn typing_goes_to_the_program() {
    let (mut dispatcher, mut editor) = in_terminal();
    // `C-o` too, which is `open-line` elsewhere.
    send(
        &mut dispatcher,
        &mut editor,
        "l s SPC RET C-a M-b <up> C-o C-g",
    );
    assert_eq!(
        sent(&mut dispatcher, &mut editor),
        keys("l s SPC RET C-a M-b <up> C-o C-g")
    );
    assert!(editor.current().1.text().is_empty(), "nothing is inserted");
}

#[test]
fn c_x_stays_oso_s_and_c_c_c_c_sends_c_c() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-x 2");
    assert_eq!(editor.frame().windows().len(), 2);
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    send(&mut dispatcher, &mut editor, "C-c C-c");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c"));
    // Another key after C-c sends both.
    send(&mut dispatcher, &mut editor, "C-c b");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c b"));
    // And the echo area no longer shows the prefix.
    assert!(!dispatcher.keys_in_progress());
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert_eq!(status.echo, "");
}

#[test]
fn c_q_sends_the_next_key_as_it_is() {
    let (mut dispatcher, mut editor) = in_terminal();
    // In one batch, as the dev socket and a macro's replay send keys.
    send(&mut dispatcher, &mut editor, "C-q C-x");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-x"));
    // Only the one key.
    send(&mut dispatcher, &mut editor, "C-x 2");
    assert_eq!(editor.frame().windows().len(), 2);
}

/// As ghostel's: `C-c M-d` enters char mode, every key then goes to the program as it is, `C-c`
/// and `C-c C-k` among them, and `M-RET` leaves (ADR 0203).
#[test]
fn char_mode_sends_everything_but_m_ret() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.window().buffer();
    send(
        &mut dispatcher,
        &mut editor,
        "C-c M-d C-x 2 M-x C-c C-c C-c a C-c C-k",
    );
    assert_eq!(dispatcher.terminal_input(id), Input::Char);
    assert_eq!(
        sent(&mut dispatcher, &mut editor),
        keys("C-x 2 M-x C-c C-c C-c a C-c C-k")
    );
    assert_eq!(editor.frame().windows().len(), 1);
    send(&mut dispatcher, &mut editor, "M-RET");
    assert_eq!(dispatcher.terminal_input(id), Input::SemiChar);
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    // In semi-char mode, `C-c C-k` is no key of oso's any more: both go to the program.
    send(&mut dispatcher, &mut editor, "C-c C-k");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c C-k"));
}

#[test]
fn a_prompt_takes_its_keys() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "M-x");
    assert!(editor.prompt().is_some());
    send(&mut dispatcher, &mut editor, "a b C-g");
    assert!(editor.prompt().is_none());
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
}

#[test]
fn the_mouse_is_held_from_a_program_while_its_keys_are() {
    let (mut dispatcher, mut editor) = in_terminal();
    assert!(!dispatcher.holds_the_mouse(&editor));
    send(&mut dispatcher, &mut editor, "C-x");
    assert!(dispatcher.holds_the_mouse(&editor), "a key sequence");
    send(&mut dispatcher, &mut editor, "C-g");
    assert!(!dispatcher.holds_the_mouse(&editor));
    send(&mut dispatcher, &mut editor, "M-x");
    assert!(dispatcher.holds_the_mouse(&editor), "a prompt");
    send(&mut dispatcher, &mut editor, "C-g");
    assert!(!dispatcher.holds_the_mouse(&editor));
}

/// Runs the last macro to its end.
fn replay(dispatcher: &mut Dispatcher, editor: &mut Editor) {
    send(dispatcher, editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        dispatcher.replay(editor, until);
    }
}

#[test]
fn keys_sent_to_a_program_are_recorded_into_a_macro() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-x ( l s RET C-x )");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("l s RET"));
    replay(&mut dispatcher, &mut editor);
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("l s RET"));
}

#[test]
fn text_sent_to_a_program_is_recorded_into_a_macro() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-x (");
    dispatcher.commit_text(&mut editor, "日本");
    send(&mut dispatcher, &mut editor, "C-x )");
    let texts = |dispatcher: &mut Dispatcher, editor: &mut Editor| -> Vec<String> {
        dispatcher
            .take_terminal_sends(editor)
            .into_iter()
            .filter_map(|(_, send)| match send {
                TerminalSend::Text(text) => Some(text),
                _ => None,
            })
            .collect()
    };
    assert_eq!(texts(&mut dispatcher, &mut editor), ["日本"]);
    replay(&mut dispatcher, &mut editor);
    assert_eq!(texts(&mut dispatcher, &mut editor), ["日本"]);
}

#[test]
fn a_c_c_sent_with_the_next_key_is_replayed_with_it() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-x ( C-c b C-x 2 C-x )");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c b"));
    send(&mut dispatcher, &mut editor, "C-x 1");
    replay(&mut dispatcher, &mut editor);
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c b"));
    assert_eq!(editor.frame().windows().len(), 2);
}

#[test]
fn typing_at_a_password_prompt_drops_the_recording() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    editor.set_echo_off(id, true);
    send(&mut dispatcher, &mut editor, "C-x ( s e c r e t");
    assert!(!editor.macro_recording());
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("s e c r e t"));
    send(&mut dispatcher, &mut editor, "C-x )");
    replay(&mut dispatcher, &mut editor);
    assert!(
        sent(&mut dispatcher, &mut editor).is_empty(),
        "no macro holds it"
    );
}

#[test]
fn a_password_prompt_heard_of_after_the_keys_still_drops_the_recording() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x ( s e c r e t");
    assert!(editor.macro_recording());
    // The snapshot says so of a prompt that was open when the keys went.
    dispatcher.terminal_reported(&mut editor, id, true);
    assert!(!editor.macro_recording());
}

#[test]
fn a_password_prompt_in_a_terminal_the_recording_never_typed_into_keeps_it() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x ( C-x 2");
    dispatcher.terminal_reported(&mut editor, id, true);
    assert!(editor.macro_recording());
}

#[test]
fn a_replay_stops_before_it_types_at_a_password_prompt() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x ( a b C-x )");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("a b"));
    editor.set_echo_off(id, true);
    replay(&mut dispatcher, &mut editor);
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert!(!editor.macro_replaying());
}

#[test]
fn keys_go_to_the_terminal_they_were_typed_in_whatever_is_selected_after() {
    let (mut dispatcher, mut editor) = in_terminal();
    let first = editor.window().buffer();
    send(&mut dispatcher, &mut editor, "C-x 2");
    let second = editor.add_terminal_buffer("*terminal*");
    send(&mut dispatcher, &mut editor, "C-x o");
    editor.show(second);
    send(&mut dispatcher, &mut editor, "C-x o a C-x o b C-c C-c");
    let sends = dispatcher.take_terminal_sends(&mut editor);
    assert_eq!(
        sends,
        [
            (first, TerminalSend::Keys(keys("a"))),
            (second, TerminalSend::Keys(keys("b"))),
            (second, TerminalSend::Keys(keys("C-c"))),
        ]
    );
}

#[test]
fn text_goes_like_a_key_and_waits_while_something_of_oso_s_is_open() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.window().buffer();
    dispatcher.commit_text(&mut editor, "日本");
    send(&mut dispatcher, &mut editor, "C-x");
    // With `C-x` pending, the text is oso's: an undefined sequence, as in any buffer.
    dispatcher.commit_text(&mut editor, "語");
    assert_eq!(
        dispatcher.take_terminal_sends(&mut editor),
        [(id, TerminalSend::Text("日本".into()))]
    );
    assert!(
        editor.current().1.text().is_empty(),
        "nothing went into the buffer"
    );
}

#[test]
fn typed_text_carries_no_control_character() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.window().buffer();
    dispatcher.insert_text(&mut editor, "a\u{1b}[201~b\tc\r\u{9b}d");
    assert_eq!(
        dispatcher.take_terminal_sends(&mut editor),
        [(id, TerminalSend::Text("a[201~b\tcd".into()))]
    );
}

#[test]
fn a_password_prompt_heard_of_after_the_recording_ended_drops_the_macro() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x ( s e c r e t RET C-x )");
    let _ = sent(&mut dispatcher, &mut editor);
    // The terminal's first snapshot since says it read a password then.
    dispatcher.terminal_reported(&mut editor, id, true);
    replay(&mut dispatcher, &mut editor);
    assert!(
        sent(&mut dispatcher, &mut editor).is_empty(),
        "no macro holds it"
    );
}

#[test]
fn only_the_first_snapshot_after_the_recording_counts_for_the_last_macro() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    send(&mut dispatcher, &mut editor, "C-x ( l s C-x )");
    let _ = sent(&mut dispatcher, &mut editor);
    dispatcher.terminal_reported(&mut editor, id, false);
    // A prompt that opened later says nothing of what the macro typed.
    dispatcher.terminal_reported(&mut editor, id, true);
    replay(&mut dispatcher, &mut editor);
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("l s"));
}

#[test]
fn a_replay_stops_before_a_command_sends_to_a_password_prompt() {
    let (mut dispatcher, mut editor) = in_terminal();
    let id = editor.current().0.buffer();
    // `C-c C-c` runs `terminal-send-interrupt`, whose send a command asks for.
    send(&mut dispatcher, &mut editor, "C-x ( C-c C-c C-x )");
    let _ = sent(&mut dispatcher, &mut editor);
    editor.set_echo_off(id, true);
    replay(&mut dispatcher, &mut editor);
    assert!(dispatcher.take_terminal_sends(&mut editor).is_empty());
    assert!(!editor.macro_replaying());
}

/// A terminal that hosts a session, with session mode on (ADR 0132).
pub(super) fn in_session() -> (Dispatcher, Editor) {
    let (dispatcher, mut editor) = in_terminal();
    let terminal = editor.window().buffer();
    editor.set_hosts_session(terminal, true);
    (dispatcher, editor)
}

pub(super) fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// In any terminal, `C-c a` opens the Agents menu rather than going to the program, and a Super
/// key is oso's (ADR 0143); `C-q` still sends either.
#[test]
fn c_c_a_and_super_keys_are_oso_s_in_a_terminal() {
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-c a");
    assert!(dispatcher.menu_open());
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    send(&mut dispatcher, &mut editor, "q");
    assert!(!dispatcher.menu_open());
    send(&mut dispatcher, &mut editor, "s-a");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(echo(&editor), "s-a is undefined");
    send(&mut dispatcher, &mut editor, "C-q s-a C-q C-c a");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("s-a C-c a"));
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c a");
    assert!(dispatcher.menu_open());
}

/// In a session, `C-c C-<letter>` runs the Agents menu's head of that letter, and the menu's
/// others are `C-c a` and the letter (ADR 0143).
#[test]
fn in_a_session_c_c_c_letter_and_the_agents_menu_run_the_session_commands() {
    use oso_core::editor::{RowAction, SessionRequest};
    let (mut dispatcher, mut editor) = in_session();
    let terminal = editor.window().buffer();
    send(
        &mut dispatcher,
        &mut editor,
        "C-c C-n C-c C-d C-c C-z C-c C-e C-c a K C-c a P C-c a A",
    );
    assert_eq!(
        editor.take_session_requests(),
        [
            SessionRequest::NextWaiting,
            SessionRequest::NextDone,
            SessionRequest::Zoom,
            SessionRequest::Explain(terminal),
            SessionRequest::OnBuffer(terminal, RowAction::Stop),
            SessionRequest::OnBuffer(terminal, RowAction::Pin),
            SessionRequest::OnBuffer(terminal, RowAction::Archive),
        ]
    );
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    // The terminal's own keys stay: `C-c C-c` sends one `C-c`.
    send(&mut dispatcher, &mut editor, "C-c C-c");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c"));
}

#[test]
fn in_a_session_an_unbound_c_c_key_sends_nothing() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c g");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(echo(&editor), "C-c g is undefined (C-c C-c sends C-c)");
    // The global keymap's `C-c` keys do not reach a terminal either: `C-c t` is no menu.
    send(&mut dispatcher, &mut editor, "C-c t");
    assert!(!dispatcher.menu_open());
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    // Nothing waits after it: the next key goes to the program.
    send(&mut dispatcher, &mut editor, "a");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("a"));
}

#[test]
fn in_a_session_c_z_is_kept_and_c_q_c_z_sends_it() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-z");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert!(echo(&editor).starts_with("C-z would suspend Claude Code"));
    send(&mut dispatcher, &mut editor, "C-q C-z");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-z"));
    // A plain terminal sends it.
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-z");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-z"));
}

#[test]
fn in_char_mode_a_session_s_keys_go_to_the_program() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c M-d C-c C-n C-z");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c C-n C-z"));
    assert!(editor.take_session_requests().is_empty());
}

#[test]
fn c_c_c_u_gives_a_session_key_a_prefix_argument() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c C-u");
    assert!(dispatcher.keys_in_progress());
    // `C-c C-n` reads the prefix, and nothing reaches the program.
    send(&mut dispatcher, &mut editor, "C-c C-n");
    assert!(!dispatcher.keys_in_progress());
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    // After it, the global keymap's `C-c` keys still do not apply: `C-c t` opens no menu.
    send(&mut dispatcher, &mut editor, "C-c C-u C-c t");
    assert!(!dispatcher.menu_open());
    assert!(!dispatcher.keys_in_progress());
    assert_eq!(echo(&editor), "C-c t is undefined (C-c C-c sends C-c)");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
}

#[test]
fn c_c_c_y_yanks_an_image_in_a_session_and_reaches_a_plain_terminal_s_program() {
    let (mut dispatcher, mut editor) = in_session();
    let buffer = editor.window().buffer();
    send(&mut dispatcher, &mut editor, "C-c C-y");
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
    assert_eq!(
        editor.take_session_requests(),
        [oso_core::editor::SessionRequest::YankImage(buffer)]
    );
    // ADR 0120's rule stays for a terminal that hosts no session: both keys go.
    let (mut dispatcher, mut editor) = in_terminal();
    send(&mut dispatcher, &mut editor, "C-c C-y");
    assert_eq!(sent(&mut dispatcher, &mut editor), keys("C-c C-y"));
    assert!(editor.take_session_requests().is_empty());
    dispatcher
        .run_command(&mut editor, "session-yank-image", None)
        .1
        .unwrap_err();
}

#[test]
fn c_c_question_mark_says_the_session_keys() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c ?");
    let said = echo(&editor);
    assert!(
        said.starts_with("C-c then:  a agents menu  + allow-agent-read"),
        "{said}"
    );
    for part in [
        " @ mention",
        " C-n next-waiting",
        " C-p sessions",
        " C-c send-interrupt",
        " C-u universal-argument",
        " C-y yank-image",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    // The menu's heads have left `C-c` and a letter.
    assert!(!said.contains(" K stop"), "{said}");
    assert!(!said.contains("help"), "{said}");
    // Elsewhere it says why not.
    let (mut dispatcher, mut editor) = in_terminal();
    dispatcher
        .run_command(&mut editor, "session-help", None)
        .1
        .unwrap_err();
}

#[test]
fn a_session_s_modeline_says_session() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c C-k");
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert!(status.state.starts_with("Session"), "{}", status.state);
}

#[test]
fn a_person_s_c_c_c_y_is_noted_as_theirs_and_a_lost_origin_as_the_socket_s() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-c C-y");
    assert!(!dispatcher.take_image_yank_origin(), "the person's own key");
    assert!(
        dispatcher.take_image_yank_origin(),
        "none noted: read as the socket's, which reads nothing of the person's"
    );
}

/// A socket's `C-c C-y` held behind the person's `C-y` keeps its origin when it runs, after the
/// clipboard answered (ADR 0142).
#[cfg(feature = "dev")]
#[test]
fn a_held_c_c_c_y_from_the_socket_is_noted_as_the_socket_s() {
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "C-y");
    assert_eq!(dispatcher.take_clipboard_request(), Some(false));
    dispatcher.set_input_from_socket(true);
    send(&mut dispatcher, &mut editor, "C-c C-y");
    dispatcher.set_input_from_socket(false);
    assert!(editor.take_session_requests().is_empty(), "held");
    dispatcher.clipboard_answered(&mut editor, &oso_core::kill::FromClipboard::Own);
    assert_eq!(
        editor.take_session_requests(),
        [oso_core::editor::SessionRequest::YankImage(
            editor.window().buffer()
        )]
    );
    assert!(dispatcher.take_image_yank_origin(), "the socket's");
}

/// `M-x terminal` typed in a session's buffer runs `terminal` and asks the host for the last
/// shell or a new one, as from any buffer: nothing of it reaches the session's program, and
/// the host never takes a session's buffer for the shell (ADR 0120, Q2).
#[test]
fn m_x_terminal_in_a_session_asks_the_host_for_a_shell() {
    use oso_core::editor::TerminalRequest;
    let (mut dispatcher, mut editor) = in_session();
    send(&mut dispatcher, &mut editor, "M-x t e r m i n a l RET");
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.take_terminal_requests(),
        [TerminalRequest::Open { new: false }]
    );
    assert!(sent(&mut dispatcher, &mut editor).is_empty());
}

/// A commit in isearch goes into its string in a terminal too, never to the program (ADR 0158).
#[test]
fn a_commit_in_a_search_never_goes_to_the_program() {
    let (mut dispatcher, mut editor) = in_terminal();
    let _ = dispatcher.run_command(&mut editor, "isearch-forward", None);
    assert!(editor.isearch().is_some());
    dispatcher.commit_text(&mut editor, "日本");
    assert_eq!(editor.isearch().unwrap().string(), "日本");
    assert_eq!(dispatcher.take_terminal_sends(&mut editor), []);
}
