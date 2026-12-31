//! Tests of the keys for a device that has them, through the dispatcher (ADR 0357, step 4): which
//! go on and in which order, which stay oso's, and that none is recorded, kept or said; and which keys
//! lend a device (step 8).
//!
//! Must not depend on: `app`, a window or the device's helper; the host's part is the requests the
//! editor holds.

use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::{DeviceAnswer, DeviceLent, DeviceRequest, Editor, OSO_KEYS};
use oso_core::frame::FrameSize;
use oso_core::kill::{Fingerprint, FromClipboard};
use oso_core::minibuffer::Kind;

use super::super::Dispatcher;
use super::super::paste_guard::PasteGuard;
use super::super::terminal_tests::{echo, keys, send};
use super::*;
use crate::commands::device::{LEND_ANSWERS, LEND_YES};
use crate::commands::device_ask;

/// A live device in the one window, with `a.txt` behind it; it has the keys if `has`.
fn device(has: bool) -> (Dispatcher, Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "text\n"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.set_mode_note(id, OSO_KEYS.to_owned());
    editor.show(id);
    if has {
        assert!(editor.give_device_keys());
    }
    (Dispatcher::new(), editor, id)
}

/// The keys the device was sent since the last look.
fn sent(editor: &mut Editor) -> Vec<KeyPress> {
    (editor.take_device_requests().into_iter())
        .filter_map(|request| match request {
            DeviceRequest::Key { key, .. } => Some(key.0),
            _ => None,
        })
        .collect()
}

/// The text of the internal buffer `name`, which there must be.
fn shown(editor: &Editor, name: &str) -> String {
    let named = |id: &BufferId| editor.buffer(*id).is_some_and(|b| b.name() == name);
    let id = (editor.windows().map(|window| window.buffer()).find(named))
        .or_else(|| (editor.buffer_named(name)).filter(named));
    let id = id.unwrap_or_else(|| panic!("no {name}: {}", echo(editor)));
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn what_oso_does_not_keep_goes_to_the_device_in_order() {
    let (mut d, mut editor, _) = device(true);
    let typed = "h k l q g RET TAB DEL ESC <up> <f5> C-SPC C-a M-c M-a M-z M-V A";
    for one in typed.split(' ') {
        send(&mut d, &mut editor, one);
    }
    assert_eq!(sent(&mut editor), keys(typed));
    // The system gives a key's several characters as text.
    d.insert_text(&mut editor, "ab");
    assert_eq!(sent(&mut editor), keys("a b"));
    assert!(d.device_has_keys(&editor));
}

/// While its hint letters are asked for, and while they show (step 5).
#[test]
fn every_key_goes_to_the_hint_letters_and_none_runs_a_command() {
    for text in [true, false] {
        let (mut d, mut editor, id) = device(false);
        assert!(editor.hint_device(text));
        assert!(
            !d.device_has_keys(&editor),
            "the header says so of the device"
        );
        let typed = "s h k 1 DEL ESC RET C-x C-c C-g C-q C-u C-h M-x M-v s-d";
        for one in typed.split(' ') {
            send(&mut d, &mut editor, one);
        }
        d.insert_text(&mut editor, "ab");
        assert_eq!(sent(&mut editor), keys(&format!("{typed} a b")), "{text}");
        assert_eq!(editor.device_hinted(), Some(id), "the host ends them");
        assert!(editor.prompt().is_none() && !d.waits_for_clipboard());
        editor.take_device_keys_back();
        send(&mut d, &mut editor, "C-h");
        send(&mut d, &mut editor, "l");
        let lines = shown(&editor, "*Lossage*");
        assert!(!lines.contains('1'), "{lines}");
        assert!(!text || !lines.contains("C-x"), "{lines}");
    }
}

#[test]
fn each_key_oso_keeps_reaches_the_device_after_c_q_alone() {
    let kept = [
        "C-x", "C-c", "C-g", "C-q", "C-u", "C-h", "M-x", "M-v", "M-=", "M-+", "M--", "M-0", "C-`",
        "C-~", "C-M-`", "s-d", "s-<left>",
    ];
    for one in kept {
        let (mut d, mut editor, _) = device(true);
        send(&mut d, &mut editor, one);
        assert!(sent(&mut editor).is_empty(), "{one} is oso's");
        let (mut d, mut editor, id) = device(true);
        send(&mut d, &mut editor, "C-q");
        send(&mut d, &mut editor, one);
        assert_eq!(sent(&mut editor), keys(one));
        assert_eq!(editor.device_with_keys(), Some(id));
        send(&mut d, &mut editor, one);
        assert!(sent(&mut editor).is_empty(), "{one}: once");
    }
}

#[test]
fn c_g_takes_the_keys_back_and_closes_only_what_is_open_first() {
    let (mut d, mut editor, id) = device(true);
    send(&mut d, &mut editor, "M-x");
    assert!(editor.prompt().is_some() && !d.device_has_keys(&editor));
    send(&mut d, &mut editor, "a");
    send(&mut d, &mut editor, "C-g");
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.device_with_keys(),
        Some(id),
        "that closed the prompt"
    );
    // A sequence begun ends the same way, and its keys are oso's.
    send(&mut d, &mut editor, "C-x");
    assert!(!d.device_has_keys(&editor));
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.device_with_keys(), Some(id));
    assert!(sent(&mut editor).is_empty());
    send(&mut d, &mut editor, "h");
    assert_eq!(sent(&mut editor), keys("h"));
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.device_with_keys(), None);
    send(&mut d, &mut editor, "h");
    assert_eq!(editor.take_device_requests(), [DeviceRequest::Home(id)]);
}

/// Two keys that come as one, as those held behind something else do: `h` would press the home
/// button, and `k` ask to shut the device down.
#[test]
fn a_letter_replayed_with_the_i_before_it_is_the_devices_and_runs_nothing_of_oso_s() {
    for letter in ["h", "k"] {
        let (mut d, mut editor, id) = device(false);
        // Behind a look at the clipboard, whose end replays both at once.
        d.guard_pastes(PasteGuard::Until(Instant::now() + Duration::from_secs(60)));
        send(&mut d, &mut editor, "M-v");
        send(&mut d, &mut editor, "i");
        send(&mut d, &mut editor, letter);
        assert!(d.take_paste_check().is_some());
        assert!(editor.take_device_requests().is_empty(), "held");
        d.paste_checked(&mut editor, Some(true));
        let asked = editor.take_device_requests();
        let key = TypedKey(keys(letter)[0]);
        let wanted = [
            DeviceRequest::HandOver(id),
            DeviceRequest::Key { buffer: id, key },
        ];
        assert!(asked == wanted, "{letter}: {asked:?}");
    }
}

/// The clipboard's own thread stops at the bound, and nothing else is pasted in its place.
#[test]
fn a_clipboard_past_a_mib_is_refused_and_the_newest_kill_is_not_pasted_for_it() {
    let (mut d, mut editor, _) = device(true);
    editor.take_from_clipboard("older".into(), false, Fingerprint { len: 5, hash: 5 });
    send(&mut d, &mut editor, "M-v");
    assert!(d.take_clipboard_request().is_some());
    assert_eq!(d.clipboard_bound(), 1024 * 1024);
    d.clipboard_answered(&mut editor, &FromClipboard::TooLarge);
    assert!(editor.take_device_requests().is_empty());
    let said = echo(&editor);
    assert!(
        said.contains("Too large to paste into a device: over 1 MiB"),
        "{said}"
    );
    // A yank elsewhere takes what it did.
    let other = editor.add_buffer(Buffer::from_text("b.txt", ""));
    editor.show(other);
    send(&mut d, &mut editor, "C-y");
    assert!(d.take_clipboard_request().is_some());
    assert_eq!(d.clipboard_bound(), oso_core::kill::MAX_CLIPBOARD);
}

#[test]
fn another_window_s_keys_are_its_own() {
    let (mut d, mut editor, _) = device(true);
    let file = (editor.buffers())
        .find(|(_, buffer)| buffer.name() == "a.txt")
        .map(|(id, _)| id)
        .unwrap();
    editor.show(file);
    send(&mut d, &mut editor, "x");
    assert!(sent(&mut editor).is_empty());
    assert_eq!(editor.current().1.text().to_string(), "xtext\n");
}

#[test]
fn a_macro_holds_nothing_that_went_to_a_device() {
    let (mut d, mut editor, id) = device(true);
    // Its start takes the keys back.
    send(&mut d, &mut editor, "C-x");
    send(&mut d, &mut editor, "(");
    assert!(editor.macro_recording());
    assert_eq!(editor.device_with_keys(), None);
    // A hand-over in it is refused, and what follows is oso's.
    send(&mut d, &mut editor, "i");
    assert_eq!(editor.device_with_keys(), None);
    assert!(
        echo(&editor).contains("keyboard macro"),
        "{}",
        echo(&editor)
    );
    if editor.macro_recording() {
        send(&mut d, &mut editor, "C-x");
        send(&mut d, &mut editor, ")");
    }
    assert!(sent(&mut editor).is_empty());
    // With the keys given, a replay takes them back and types nothing there.
    editor.give_device_keys();
    let _ = editor.macro_call(Some(1));
    assert!(!editor.macro_replaying() || editor.device_with_keys().is_none());
    assert!(sent(&mut editor).is_empty(), "{id:?}");
}

#[test]
fn no_key_for_a_device_is_part_of_a_sequence_or_opens_the_key_list() {
    let (mut d, mut editor, _) = device(true);
    d.set_key_list(true, Vec::new());
    for one in ["h", "C-a", "ESC", "M-c"] {
        send(&mut d, &mut editor, one);
        assert!(
            !d.key_list_waits(&editor) && d.key_list().is_none(),
            "{one}"
        );
    }
}

#[test]
fn describe_key_says_where_a_key_goes_and_sends_nothing() {
    let (mut d, mut editor, id) = device(true);
    for one in ["7", "RET"] {
        send(&mut d, &mut editor, "C-h");
        send(&mut d, &mut editor, "k");
        assert!(!d.device_has_keys(&editor), "oso reads it");
        send(&mut d, &mut editor, one);
        let said = echo(&editor);
        assert!(said.ends_with("goes to the device"), "{said}");
        assert!(sent(&mut editor).is_empty());
        assert_eq!(editor.device_with_keys(), Some(id));
    }
}

/// In both states: a password's first letters may be typed too early.
#[test]
fn view_lossage_hides_what_is_typed_over_a_device_in_one_line() {
    let (mut d, mut editor, _) = device(false);
    for one in ["7", "8", "9"] {
        send(&mut d, &mut editor, one);
        assert!(!echo(&editor).contains(one), "{}", echo(&editor));
    }
    assert!(editor.give_device_keys());
    for one in ["4", "RET", "5", "6"] {
        send(&mut d, &mut editor, one);
    }
    editor.take_device_keys_back();
    send(&mut d, &mut editor, "C-h");
    send(&mut d, &mut editor, "l");
    let text = shown(&editor, "*Lossage*");
    // One line for all of both states, then the `C-h l` typed there, whose letter is hidden too.
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    assert_eq!(lines, ["<hidden>", "C-h", "<hidden>"]);
    let said = shown(&editor, "*Messages*");
    assert!(!said.contains(|c: char| ('4'..='9').contains(&c)), "{said}");
}

/// The letter after a prefix that leads nowhere: it too may be a password's, typed too early.
#[test]
fn a_key_undefined_over_a_device_is_not_said() {
    let (mut d, mut editor, _) = device(false);
    send(&mut d, &mut editor, "C-c");
    send(&mut d, &mut editor, "7");
    let said = echo(&editor);
    assert!(said.ends_with("is undefined"), "{said}");
    assert!(!said.contains('7'), "{said}");
    assert!(!shown(&editor, "*Messages*").contains('7'));
}

/// Its Command-V is looked at before the device gets any key, and those typed meanwhile go on in
/// order (ADR 0175).
#[test]
fn a_dictations_own_command_v_is_dropped_and_the_keys_behind_it_go_on() {
    let (mut d, mut editor, _) = device(true);
    d.guard_pastes(PasteGuard::Until(Instant::now() + Duration::from_secs(60)));
    send(&mut d, &mut editor, "M-v");
    send(&mut d, &mut editor, "a");
    send(&mut d, &mut editor, "b");
    assert!(d.take_paste_check().is_some());
    assert!(editor.take_device_requests().is_empty(), "held");
    d.paste_checked(&mut editor, Some(true));
    assert_eq!(sent(&mut editor), keys("a b"));
    assert!(!d.waits_for_clipboard(), "no paste began");
}

#[test]
fn keys_held_behind_a_look_run_nothing_once_the_device_lost_the_keys() {
    let (mut d, mut editor, _) = device(true);
    d.guard_pastes(PasteGuard::Until(Instant::now() + Duration::from_secs(60)));
    send(&mut d, &mut editor, "M-v");
    send(&mut d, &mut editor, "h");
    assert!(d.take_paste_check().is_some());
    editor.take_device_keys_back();
    d.paste_checked(&mut editor, Some(true));
    assert!(editor.take_device_requests().is_empty(), "no home either");
}

#[test]
fn m_v_pastes_whoever_has_the_keys_and_keys_typed_behind_it_stay_behind() {
    for has in [false, true] {
        let (mut d, mut editor, _) = device(has);
        send(&mut d, &mut editor, "M-v");
        if has {
            send(&mut d, &mut editor, "a");
        }
        assert!(d.take_clipboard_request().is_some());
        let answer = FromClipboard::Text {
            text: "hunter2".into(),
            concealed: true,
            fingerprint: Fingerprint { len: 7, hash: 1 },
        };
        d.clipboard_answered(&mut editor, &answer);
        let asked = editor.take_device_requests();
        let DeviceRequest::Paste { paste, .. } = &asked[0] else {
            panic!("{asked:?}");
        };
        assert!(paste.text == "hunter2" && paste.secret);
        assert_eq!(asked.len(), if has { 2 } else { 1 });
        assert_eq!(editor.device_with_keys().is_some(), has);
        assert!(!echo(&editor).contains("hunter2"));
    }
}

#[test]
fn a_device_of_another_mode_is_none() {
    let (_, mut editor, _) = device(false);
    assert!(over_a_device(&editor));
    let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
    editor.show(other);
    assert!(!over_a_device(&editor));
}

/// The question whether to lend a device, as the host asks it.
#[test]
fn only_y_and_a_capital_a_lend_a_device() {
    let asks = || {
        let (d, mut editor, _) = device(false);
        let kind = Kind::Keyed {
            command: LEND_YES,
            answers: LEND_ANSWERS,
        };
        editor.open_prompt("Lend iPhone 17?", kind).unwrap();
        (d, editor)
    };
    for (key, lent) in [("y", DeviceLent::Look), ("A", DeviceLent::Act)] {
        let (mut d, mut editor) = asks();
        send(&mut d, &mut editor, key);
        assert!(editor.prompt().is_none(), "{key}");
        let asked = editor.take_device_requests();
        assert_eq!(asked, [DeviceRequest::ConfirmLend(lent)], "{key}");
    }
    for refuses in ["n", "C-g"] {
        let (mut d, mut editor) = asks();
        send(&mut d, &mut editor, refuses);
        assert!(editor.prompt().is_none(), "{refuses}");
        assert_eq!(editor.take_device_requests(), [], "{refuses}");
        // It is over: a key that would have lent does not any more.
        send(&mut d, &mut editor, "A");
        assert_eq!(editor.take_device_requests(), [], "{refuses}");
    }
    let (mut d, mut editor) = asks();
    for other in "a Y N w ! . q x SPC RET DEL TAB ESC <f5> M-y M-A C-a".split(' ') {
        send(&mut d, &mut editor, other);
        assert!(editor.prompt().is_some(), "{other} answers nothing");
        assert_eq!(editor.take_device_requests(), [], "{other}");
    }
}

/// The same question as the agent channel would ask it: it takes no key until the person goes to it,
/// `C-g` puts it off, and what a key runs is the agent's.
#[test]
fn an_agents_question_to_lend_takes_a_key_only_once_the_person_went_to_it() {
    let asks = || {
        let (d, mut editor, _) = device(false);
        let kind = Kind::Keyed {
            command: LEND_YES,
            answers: LEND_ANSWERS,
        };
        let asked = editor.for_agent(|editor| editor.open_prompt("Lend iPhone 17?", kind));
        asked.unwrap();
        (d, editor)
    };
    for (key, lent) in [("y", DeviceLent::Look), ("A", DeviceLent::Act)] {
        let (mut d, mut editor) = asks();
        send(&mut d, &mut editor, "A");
        assert_eq!(editor.waiting_prompts().len(), 1, "it waits");
        assert_eq!(editor.take_device_requests(), [], "and took no key");
        editor.open_waiting_prompt().unwrap();
        send(&mut d, &mut editor, "C-g");
        assert_eq!(editor.waiting_prompts().len(), 1, "it is put off");
        assert_eq!(editor.take_device_requests(), []);
        editor.open_waiting_prompt().unwrap();
        send(&mut d, &mut editor, key);
        assert!(editor.prompt().is_none() && editor.waiting_prompts().is_empty());
        let asked = editor.take_device_requests();
        assert_eq!(asked, [DeviceRequest::ConfirmLend(lent)], "{key}");
    }
    let (mut d, mut editor) = asks();
    editor.open_waiting_prompt().unwrap();
    send(&mut d, &mut editor, "n");
    assert!(editor.prompt().is_none() && editor.waiting_prompts().is_empty());
    assert_eq!(editor.take_device_requests(), [], "n lends nothing");
}

/// Each key that an agent's question for a device shows is taken, and tells the host which it was.
#[test]
fn each_key_of_an_agents_ask_for_a_device_answers_it() {
    let answers = [
        ("y", DeviceAnswer::Lend(DeviceLent::Look)),
        ("A", DeviceAnswer::Lend(DeviceLent::Act)),
        ("d", DeviceAnswer::Another),
        ("n", DeviceAnswer::Refuse),
    ];
    assert_eq!(answers.len(), device_ask::ANSWERS.len());
    for (key, answer) in answers {
        let (mut d, mut editor, _) = device(false);
        let kind = Kind::Keyed {
            command: device_ask::ANSWER,
            answers: device_ask::ANSWERS,
        };
        let asked = editor.for_agent(|editor| editor.open_prompt("Lend it?", kind));
        asked.unwrap();
        editor.open_waiting_prompt().unwrap();
        for other in ["a", "Y", "D", "RET", "!"] {
            send(&mut d, &mut editor, other);
        }
        assert_eq!(editor.take_device_requests(), [], "none is its key");
        send(&mut d, &mut editor, key);
        assert!(editor.prompt().is_none(), "{key}");
        let asked = editor.take_device_requests();
        assert_eq!(asked, [DeviceRequest::AnswerAsk(answer)], "{key}");
    }
}
