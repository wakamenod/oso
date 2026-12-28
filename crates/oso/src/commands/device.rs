//! The device pane's commands (ADR 0357, step 1): showing a simulator, a new still, saving one,
//! and shutting a device down. They only ask: the host runs `simctl` on a thread of its own.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::DeviceRequest;

use super::session::{EXIT_LEAVE_ON, EXIT_SHUT_DOWN};

/// The list [`CHOOSE_COMMAND`] completes over: the simulators.
pub(crate) const DEVICES_LIST: &str = "simulators";
/// The prompt the host opens for `device-open`, and fills once `simctl` gave its list.
pub(crate) const CHOOSE_COMMAND: &str = "device-choose";
/// The `y` of the question before the host shuts a device down.
pub(crate) const SHUT_DOWN_COMMAND: &str = "device-shutdown-confirm";

/// Whether the prompt over `list` shows its rows in the order given: the devices that are on
/// before the others.
pub(super) fn listed_in_given_order(list: &str) -> bool {
    list == DEVICES_LIST
}

/// The device pane's commands. Each needs the person: it starts `simctl`, which turns devices on
/// and off and shows what is on them.
pub(super) const COMMANDS: &[Command] = &[
    Command {
        name: "device-open",
        doc: "Show an iOS simulator beside the code: a still picture, about two seconds behind.\n\nIt asks which one, those that are on first, and turns one on that is off, which takes most of a minute the first time. No Apple window opens. The device shows in the other window, in the buffer `*device: NAME*`, and the selection stays where it is. With one window, that is split, to the right if it has 80 columns or more, else below.\n\nA new still comes 2 seconds after the last one, while a window shows the device and oso has the focus. There, `g` takes one now, `s` saves one, `k` shuts the device down and `q` closes the window. While its picture is live, the mouse touches it: a click is a tap, a drag a drag, and the wheel a drag under the pointer. `h` presses its home button and `l` its lock button. `o` turns it on its side and back. oso asks before it shuts down what it turned on: when the buffer is killed and when you leave oso.\n\nIt runs `xcrun simctl`, and `xcrun devicectl` to turn a device, which come with Xcode.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open,
        state: None,
    },
    Command {
        name: CHOOSE_COMMAND,
        doc: "Show the simulator read in a prompt: what `device-open` asks.",
        args: ArgSpec::Listed {
            list: DEVICES_LIST,
            prompt: "Device: ",
            history: "simulator",
        },
        reach: Reach::Person,
        run: choose,
        state: None,
    },
    Command {
        name: "device-refresh",
        doc: "Take a new still of the device in this window now, and see again whether it is on.\n\nAfter `C-g` or a failure, it starts the stills again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: refresh,
        state: None,
    },
    Command {
        name: "device-home",
        doc: "Go to the home screen of the device in this window, as its home button or a swipe up does.\n\nThe device must be live, as its header says.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Home(buffer))
        },
        state: None,
    },
    Command {
        name: "device-lock",
        doc: "Press the lock button of the device in this window: its screen goes off, or on again.\n\nThe device must be live, as its header says.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Lock(buffer))
        },
        state: None,
    },
    Command {
        name: "device-rotate",
        doc: "Turn the device in this window on its side, or upright again.\n\nAn app that can turn turns with it; most home screens of an iPhone stay as they are. The next `device-rotate` turns it back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Rotate(buffer))
        },
        state: None,
    },
    Command {
        name: "device-save-picture",
        doc: "Save a picture of the device in this window as a new PNG file, its name read in a prompt.\n\nThe picture is taken then, at the device's own size, with square corners and without the frame. A file there already is never written over.",
        args: ArgSpec::File {
            prompt: "Save the picture to:",
            history: "file",
        },
        reach: Reach::Person,
        run: save_picture,
        state: None,
    },
    Command {
        name: "device-shutdown",
        doc: "Shut the device in this window down, after a question.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: shut_down,
        state: None,
    },
    Command {
        name: SHUT_DOWN_COMMAND,
        doc: "Shut down the device a question asked about.\n\nThe `y` of `device-shutdown`'s question, and of the one after the buffer of a device that oso turned on is killed. It does nothing when nothing waits.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, DeviceRequest::ConfirmShutDown),
        state: None,
    },
    Command {
        name: EXIT_SHUT_DOWN,
        doc: "Leave oso and shut down the devices it turned on.\n\nThe `y` of the question at an exit. Run any other way, it asks as `C-x C-c` does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| super::session::leave_devices(ctx, true),
        state: None,
    },
    Command {
        name: EXIT_LEAVE_ON,
        doc: "Leave oso and leave the devices it turned on as they are.\n\nThe `n` of the question at an exit. Run any other way, it asks as `C-x C-c` does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| super::session::leave_devices(ctx, false),
        state: None,
    },
];

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, DeviceRequest::Open)
}

fn choose(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not given to simctl")?;
    let row = ctx.answer().unwrap_or_default().to_owned();
    ask(ctx, DeviceRequest::Choose(row))
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = shown(ctx)?;
    ask(ctx, DeviceRequest::Refresh(buffer))
}

fn save_picture(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(
        ctx,
        "A name holding what may be secret is not written to disk",
    )?;
    let buffer = shown(ctx)?;
    let path = ctx.answer().unwrap_or_default().to_owned();
    ask(ctx, DeviceRequest::SavePicture { buffer, path })
}

fn shut_down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = shown(ctx)?;
    ask(ctx, DeviceRequest::ShutDown(buffer))
}

/// The device's buffer that the selected window shows.
fn shown(ctx: &Ctx<'_>) -> Result<BufferId, CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::Device || !buffer.is_internal() {
        return Err(CommandError::new(
            "No device in this window (M-x device-open)",
        ));
    }
    Ok(window.buffer())
}

fn ask(ctx: &mut Ctx<'_>, request: DeviceRequest) -> Result<(), CommandError> {
    ctx.editor.request_device(request);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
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
        run(&mut editor, "device-rotate", Args::NONE).0.unwrap();
        run(&mut editor, "device-shutdown", Args::NONE).0.unwrap();
        run(&mut editor, "device-open", Args::NONE).0.unwrap();
        assert_eq!(
            editor.take_device_requests(),
            [
                DeviceRequest::Refresh(id),
                DeviceRequest::Home(id),
                DeviceRequest::Lock(id),
                DeviceRequest::Rotate(id),
                DeviceRequest::ShutDown(id),
                DeviceRequest::Open
            ]
        );
    }

    #[test]
    fn every_command_of_a_device_needs_the_person() {
        let commands: Vec<_> = (super::COMMANDS.iter())
            .map(|command| (command.name, command.reach))
            .collect();
        assert!(commands.len() >= 11);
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
}
