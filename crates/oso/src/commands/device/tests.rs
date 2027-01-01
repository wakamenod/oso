//! Tests of what the devices' commands ask of the host, and of when they are there.
//!
//! Must not depend on: the host, or a device.

use oso_core::command::{Args, Ctx, Invocation, Prefix};
use oso_core::editor::{DeviceRequest, Editor};
use oso_core::minibuffer::Kind;

use super::super::registry;
use super::super::tests::{editor, run};

fn answered(editor: &mut Editor, name: &str) -> bool {
    let registry = registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        confirmed: true,
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    registry.execute(id, &mut ctx, Args::NONE).unwrap();
    ctx.effects().exit
}

#[test]
fn a_devices_commands_ask_for_the_device_the_window_shows() {
    let mut editor = editor("");
    let elsewhere = run(&mut editor, "device-refresh", Args::NONE).0;
    assert!(elsewhere.unwrap_err().contains("No device in this window"));
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.show(id);
    run(&mut editor, "device-refresh", Args::NONE).0.unwrap();
    run(&mut editor, "device-home", Args::NONE).0.unwrap();
    run(&mut editor, "device-lock", Args::NONE).0.unwrap();
    run(&mut editor, "device-back", Args::NONE).0.unwrap();
    run(&mut editor, "device-recents", Args::NONE).0.unwrap();
    run(&mut editor, "device-rotate", Args::NONE).0.unwrap();
    run(&mut editor, "device-fold", Args::NONE).0.unwrap();
    let half = Args::with_prefix(Some(Prefix::Universal(4)));
    run(&mut editor, "device-fold", half).0.unwrap();
    run(&mut editor, "device-lend", Args::NONE).0.unwrap();
    run(&mut editor, "device-lend-end", Args::NONE).0.unwrap();
    // Only the question's own keys lend.
    let unasked = run(&mut editor, "device-lend-confirm", Args::NONE).0;
    assert!(unasked.unwrap_err().contains("Nothing was asked"));
    run(&mut editor, "device-shutdown", Args::NONE).0.unwrap();
    run(&mut editor, "device-open", Args::NONE).0.unwrap();
    assert_eq!(
        editor.take_device_requests(),
        [
            DeviceRequest::Refresh(id),
            DeviceRequest::Home(id),
            DeviceRequest::Lock(id),
            DeviceRequest::Back(id),
            DeviceRequest::Recents(id),
            DeviceRequest::Rotate(id),
            DeviceRequest::Fold {
                buffer: id,
                half: false
            },
            DeviceRequest::Fold {
                buffer: id,
                half: true
            },
            DeviceRequest::Lend(id),
            DeviceRequest::EndLoan(id),
            DeviceRequest::ShutDown(id),
            DeviceRequest::Open
        ]
    );
}

/// An editor that shows a live device, whose keys oso has.
fn live() -> (Editor, oso_core::buffer::BufferId) {
    let mut editor = editor("");
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.set_mode_note(id, super::OSO_KEYS.to_owned());
    editor.show(id);
    (editor, id)
}

#[test]
fn the_keys_go_over_at_once_to_a_live_device_and_come_back() {
    let (mut editor, id) = live();
    run(&mut editor, "device-hand-over", Args::NONE).0.unwrap();
    assert_eq!(editor.device_with_keys(), Some(id));
    assert_eq!(editor.take_device_requests(), [DeviceRequest::HandOver(id)]);
    run(&mut editor, "device-take-back", Args::NONE).0.unwrap();
    assert_eq!(editor.device_with_keys(), None);
    let again = run(&mut editor, "device-take-back", Args::NONE).0;
    assert!(again.unwrap_err().contains("No device has the keys"));
    // One that takes none: the host says why.
    editor.set_mode_note(id, "live · no touch".to_owned());
    run(&mut editor, "device-hand-over", Args::NONE).0.unwrap();
    assert_eq!(editor.device_with_keys(), None);
    assert_eq!(editor.take_device_requests(), [DeviceRequest::HandOver(id)]);
}

#[test]
fn the_letters_read_the_keys_at_once_on_a_live_device_alone() {
    let (mut editor, id) = live();
    run(&mut editor, "device-hints", Args::NONE).0.unwrap();
    assert_eq!(editor.device_hinted(), Some(id));
    assert!(editor.shows_secret(), "text for a field may come");
    assert_eq!(editor.take_device_requests(), [DeviceRequest::Hints(id)]);
    editor.take_device_keys_back();
    editor.set_mode_note(id, "still 14:26:05".to_owned());
    run(&mut editor, "device-hints", Args::NONE).0.unwrap();
    assert_eq!(editor.device_hinted(), None, "the host says why");
    assert_eq!(editor.take_device_requests(), [DeviceRequest::Hints(id)]);
}

#[test]
fn neither_the_keys_nor_a_paste_goes_to_a_device_around_a_keyboard_macro() {
    let (mut editor, _) = live();
    kill(&mut editor, "text", false);
    let refused = |editor: &mut Editor, when: &str| {
        for name in ["device-hand-over", "device-paste", "device-hints"] {
            let said = run(editor, name, Args::NONE).0.unwrap_err();
            assert!(said.contains("keyboard macro"), "{when}: {name}: {said}");
        }
        assert!(editor.take_device_requests().is_empty(), "{when}");
        assert_eq!(editor.device_with_keys(), None);
    };
    editor.macro_start().unwrap();
    refused(&mut editor, "recorded");
    editor.macro_record([oso_core::editor::MacroEvent::Text {
        text: "y".into(),
        commit: false,
    }]);
    editor.macro_end().unwrap();
    editor.macro_call(None).unwrap();
    refused(&mut editor, "replayed");
}

fn kill(editor: &mut Editor, text: &str, concealed: bool) {
    let fingerprint = oso_core::kill::Fingerprint {
        len: text.len(),
        hash: 7,
    };
    editor.take_from_clipboard(text.into(), concealed, fingerprint);
}

#[test]
fn a_paste_is_the_newest_kill_secret_or_not_and_at_most_a_mib() {
    let (mut editor, id) = live();
    let none = run(&mut editor, "device-paste", Args::NONE).0.unwrap_err();
    assert!(none.contains("Kill ring is empty"), "{none}");
    for secret in [false, true] {
        kill(&mut editor, "あ text", secret);
        run(&mut editor, "device-paste", Args::NONE).0.unwrap();
        let paste = super::Paste {
            text: "あ text".into(),
            secret,
        };
        let asked = editor.take_device_requests();
        assert!(
            asked == [DeviceRequest::Paste { buffer: id, paste }],
            "{secret}"
        );
        assert!(editor.kill_ring().get(0).unwrap().is_secret() == secret);
    }
    assert_eq!(
        editor.device_with_keys(),
        None,
        "a paste hands nothing over"
    );
    kill(&mut editor, &"a".repeat(super::MAX_PASTE), false);
    run(&mut editor, "device-paste", Args::NONE).0.unwrap();
    assert_eq!(editor.take_device_requests().len(), 1);
    kill(&mut editor, &"a".repeat(super::MAX_PASTE + 1), false);
    let large = run(&mut editor, "device-paste", Args::NONE).0.unwrap_err();
    assert!(large.contains("over 1 MiB"), "{large}");
    assert!(editor.take_device_requests().is_empty());
}

#[test]
fn every_command_of_a_device_needs_the_person() {
    let commands: Vec<_> = (super::COMMANDS.iter())
        .map(|command| (command.name, command.reach))
        .collect();
    assert!(commands.len() >= 20);
    for (name, reach) in commands {
        assert_eq!(reach, super::Reach::Person, "{name}");
    }
}

#[test]
fn an_exit_asks_once_about_every_device_oso_turned_on() {
    for (answer, asked) in [
        (
            "device-exit-shut-down",
            &[DeviceRequest::ShutDownAtExit][..],
        ),
        ("device-exit-leave-on", &[]),
    ] {
        let mut editor = editor("");
        editor.set_devices_turned_on(vec!["iPhone 17".into(), "iPad mini".into()]);
        let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert!(result.is_ok() && !effects.exit);
        let prompt = editor.prompt().unwrap();
        assert_eq!(
            prompt.label(),
            "Shut down iPhone 17 and iPad mini? (y or n)"
        );
        let Kind::Question { yes, no, .. } = prompt.kind() else {
            panic!("a question");
        };
        assert_eq!(
            (yes, no),
            ("device-exit-shut-down", Some("device-exit-leave-on"))
        );
        editor.quit();
        assert!(answered(&mut editor, answer), "{answer} exits");
        assert_eq!(editor.take_device_requests(), asked);
    }
}

#[test]
fn c_g_ends_the_wait_for_a_boot_only_when_it_has_nothing_else_to_end() {
    let mut editor = editor("");
    editor.set_device_waits(true);
    editor.ask("Really?", "ignore").unwrap();
    run(&mut editor, "keyboard-quit", Args::NONE).0.ok();
    assert!(editor.take_device_requests().is_empty());
    run(&mut editor, "keyboard-quit", Args::NONE).0.ok();
    assert_eq!(editor.take_device_requests(), [DeviceRequest::StopWaiting]);
}
