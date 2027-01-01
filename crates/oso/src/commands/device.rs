//! The device pane's commands (ADR 0357): showing a simulator, a new still, saving one, shutting
//! a device down, who has the person's keys (step 4), and lending one to an agent (steps 7 and 8). They
//! only ask: the host runs `simctl` on a thread of its own.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{DeviceLent, DeviceRequest, OSO_KEYS, Paste};
use oso_core::kill::FromClipboard;
use oso_core::minibuffer::KeyAnswer;

use super::device_keys::{MAX_PASTE, PASTE, TAKE_BACK};
use super::session::{EXIT_LEAVE_ON, EXIT_SHUT_DOWN};

/// The list [`CHOOSE_COMMAND`] completes over: the simulators and the emulators.
pub(crate) const DEVICES_LIST: &str = "simulators";
/// The prompt the host opens for `device-open`, and fills once `simctl` gave its list.
pub(crate) const CHOOSE_COMMAND: &str = "device-choose";
/// The `y` of the question before the host shuts a device down.
pub(crate) const SHUT_DOWN_COMMAND: &str = "device-shutdown-confirm";

/// The prompt of which agent to lend a device to runs this with the row chosen.
pub(crate) const LEND_ANSWER: &str = "device-lend-to";
/// What that prompt says.
pub(crate) const LEND_PROMPT: &str = "Lend this device to: ";
/// What the keys of the question whether to lend a device run.
pub(crate) const LEND_YES: &str = "device-lend-confirm";
/// The answers of that question, in the order it shows them.
pub(crate) const LEND_ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "look",
    },
    KeyAnswer {
        key: 'A',
        chip: " A ",
        verb: "look and act",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "no",
    },
];

const TOO_LARGE: &str = "Too large to paste into a device: over 1 MiB";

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
        doc: "Show an iOS simulator or an Android emulator beside the code.\n\nIt asks which one, those that are on first, and turns one on that is off, which takes most of a minute the first time. No window of its own opens. The device shows in the other window, in the buffer `*device: NAME*`, and the selection stays where it is. With one window, that is split, to the right if it has 80 columns or more, else below.\n\nAn emulator has a live picture alone, and no hint letters. An agent it is lent to sees its picture, and with `A` presses its buttons and scrolls. oso finds the Android SDK by `[device] android-sdk`, `ANDROID_HOME`, `ANDROID_SDK_ROOT` or in `~/Library/Android/sdk`.\n\nA simulator without a live picture shows a still, about two seconds behind. A new still comes 2 seconds after the last one, while a window shows the device and oso has the focus. There, `g` takes one now, `s` saves one, `k` shuts the device down and `q` closes the window. While its picture is live, the mouse touches it: a click is a tap, a drag a drag, and the wheel a drag under the pointer. `h` presses its home button and `l` its lock button. `o` turns it on its side and back. `z` closes a Pixel Fold's emulator, and opens it. `f` puts letters on what can be pressed. `a` lends it to an agent. `i` or `RET` gives it your keys, `C-g` takes them back, and `M-v` pastes into it. oso asks before it shuts down what it turned on: when the buffer is killed and when you leave oso.\n\n`flutter-run` takes the simulator shown here when its package has no device of its own. It runs `xcrun simctl`, and `xcrun devicectl` to turn a device, which come with Xcode.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open,
        state: None,
    },
    Command {
        name: CHOOSE_COMMAND,
        doc: "Show the device read in a prompt: what `device-open` asks.",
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
        name: "device-back",
        doc: "Press Back on the Android emulator in this window: to where you were before.\n\nThe device must be live, as its header says. An iPhone has no such button.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Back(buffer))
        },
        state: None,
    },
    Command {
        name: "device-recents",
        doc: "Show the apps used last on the Android emulator in this window, as its Recents button does.\n\nThe device must be live, as its header says. An iPhone has no such button.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Recents(buffer))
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
        doc: "Turn the device in this window on its side, or upright again.\n\nAn app that can turn turns with it; most home screens of an iPhone stay as they are. On an Android emulator an app turns only if auto-rotate is on in the device, and lies on its side otherwise. The next `device-rotate` turns it back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Rotate(buffer))
        },
        state: None,
    },
    Command {
        name: "device-fold",
        doc: "Close the foldable device in this window, or open it if it is closed; with a prefix argument, set it half open.\n\nThe header says `closed` or `half open` then. Only an Android emulator of a Pixel Fold, a Pixel 9 Pro Fold or the like folds, with an image that has Google APIs or Google Play. Any other foldable's Android follows only in an emulator with a window of its own, so oso says that and leaves it open.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, args| {
            let buffer = shown(ctx)?;
            let half = args.raw().is_some();
            ask(ctx, DeviceRequest::Fold { buffer, half })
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
        name: "device-hand-over",
        doc: "Give the device in this window your keys, until `C-g`.\n\nThe name in the header and a ring around the device turn orange: what you type goes to the device then. `C-x`, `C-c`, `C-g`, `C-q`, `C-u`, `C-h`, `M-x`, `M-v`, the zoom keys and every key with Super stay oso's, and `C-q` sends the next key whatever it is. Selecting another window, or showing another buffer in this one, takes the keys back too.\n\nThe keys are those of a US keyboard, and the Mac's input method is off. Not while a keyboard macro is recorded or runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hand_over,
        state: None,
    },
    Command {
        name: "device-hints",
        doc: "Put letters on what can be pressed on the device in this window, and tap what you choose by them.\n\nThe device's screen is searched first, which takes about a second, and the header says `looking`. Then the letters show, and typing them taps. Letters typed before they show count too: if they name one thing, it is tapped at once. A text field gets your keys as well, as by `device-hand-over`, and what you typed after its letters. `DEL` takes the last letter back, `C-g` or `ESC` ends it, and so does any key that is no letter of a hint; it does nothing else.\n\nThe device must be live, as its header says. An Android emulator has no hint letters. Not while a keyboard macro is recorded or runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hints,
        state: None,
    },
    Command {
        name: TAKE_BACK,
        doc: "Take your keys back from the device: they are oso's again.\n\nKeys the device has not begun to press are dropped.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            if !ctx.editor.take_device_keys_back() {
                return Err(CommandError::new("No device has the keys"));
            }
            ctx.editor.echo("oso has the keys again");
            ctx.request_redraw();
            Ok(())
        },
        state: None,
    },
    Command {
        name: "device-send-next-key",
        doc: "Send the next key to the device that has your keys whatever it is, one of oso's own among them.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            super::not_in_prompt(ctx)?;
            if ctx.editor.device_with_keys().is_none() {
                return Err(CommandError::new(
                    "The device does not have the keys: i hands them over",
                ));
            }
            ctx.editor.quote_device_key(true);
            Ok(())
        },
        state: None,
    },
    Command {
        name: PASTE,
        doc: "Paste the newest kill, or what another app put on the clipboard, into the device in this window.\n\nWith N, paste the Nth newest kill. It goes on the device's pasteboard, at most 1 MiB, and then the device gets Command-V. It stays on that pasteboard, where any app on the device can ask for it, also when it counts as secret. It runs `xcrun simctl pbcopy`. An Android emulator has a clipboard instead, which the device helper fills, and gets Control-V; any app in front can read it there, and a field may take less of a long text.",
        args: ArgSpec::CountAndClipboard,
        reach: Reach::Person,
        run: paste,
        state: None,
    },
    Command {
        name: "device-lend",
        doc: "Lend the device in this window to an agent the agent channel let in; on a lent device, end its loan.\n\nA prompt reads which when there are several: the session on the screen first, then those of this space, of other spaces, and agents from outside oso. A running session that has not connected its tools yet is listed too, and choosing it lends nothing and says what to do. oso asks first. `y` lends it to look: that agent sees all the device shows, accounts signed in there and what you type there, also while its window is not shown, with its tool `device_look`. `A` lends it to act as well: with its tool `device_act` it also taps, types and scrolls there as you, in password fields too, only while a window shows the device, and oso does not ask before each act. On an Android emulator it gets the picture alone, and can press Home, Back and Recents and scroll. `n` and `C-g` lend nothing.\n\nThe device must be live, as its header says. An agent has one device at a time, and the header says `lent` or `lent to act` meanwhile. To let it act on a device lent to look, end the loan and lend again. While you use the device an act waits, at most 10 s. The loan ends when the buffer is killed, the device goes off, the agent leaves, at a restart and with `device-lend-end`; `*Device log*` lists each loan, look, act and end.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::Lend(buffer))
        },
        state: None,
    },
    Command {
        name: "device-lend-end",
        doc: "End the loan of the device in this window to an agent.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let buffer = shown(ctx)?;
            ask(ctx, DeviceRequest::EndLoan(buffer))
        },
        state: None,
    },
    Command {
        name: LEND_ANSWER,
        doc: "Lend a device to the agent chosen, which `device-lend` reads when there are several.\n\nRun by itself, it reads the agent with no completion; oso asks first.",
        args: ArgSpec::Text {
            prompt: LEND_PROMPT,
            history: "",
        },
        reach: Reach::Person,
        run: |ctx, _| {
            let row = ctx.answer().unwrap_or_default().trim().to_owned();
            if row.is_empty() {
                return Err(CommandError::new("No agent was read"));
            }
            ask(ctx, DeviceRequest::LendTo(row))
        },
        state: None,
    },
    Command {
        name: LEND_YES,
        doc: "Lend a device to an agent, to look or to act as well.\n\nWhat `y` and `A` to `device-lend`'s question do; `n` and `C-g` lend nothing. Run otherwise, it does nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| match ctx.key_char().filter(|_| ctx.confirmed()) {
            Some('y') => ask(ctx, DeviceRequest::ConfirmLend(DeviceLent::Look)),
            Some('A') => ask(ctx, DeviceRequest::ConfirmLend(DeviceLent::Act)),
            Some('n') => Ok(()),
            _ => Err(CommandError::new("Nothing was asked: device-lend asks")),
        },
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

fn hand_over(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = shown(ctx)?;
    no_macro(ctx)?;
    // At once, so that a key that comes with this one, held behind something else, is the device's
    // and runs nothing here. The host takes them back if the device takes none after all.
    if ctx.editor.current().1.mode_note() == OSO_KEYS {
        ctx.editor.give_device_keys();
    }
    ask(ctx, DeviceRequest::HandOver(buffer))
}

fn hints(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = shown(ctx)?;
    no_macro(ctx)?;
    // At once, as in `hand_over`: a key that comes with this one is the letters'.
    if ctx.editor.current().1.mode_note() == OSO_KEYS {
        ctx.editor.hint_device(true);
    }
    ask(ctx, DeviceRequest::Hints(buffer))
}

fn paste(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let buffer = shown(ctx)?;
    no_macro(ctx)?;
    // Not the newest kill in its place: that would be another text than the person copied last.
    if ctx.clipboard() == Some(&FromClipboard::TooLarge) {
        return Err(CommandError::new(TOO_LARGE));
    }
    let (text, secret, unread) = super::kill::to_paste(ctx, args)?;
    if text.len() > MAX_PASTE {
        return Err(CommandError::new(TOO_LARGE));
    }
    if text.is_empty() {
        return Err(CommandError::new("Nothing to paste"));
    }
    let paste = Paste { text, secret };
    ask(ctx, DeviceRequest::Paste { buffer, paste })?;
    if let Some(unread) = unread {
        ctx.editor.echo(unread);
    }
    Ok(())
}

/// A macro would keep, or bring back, what was typed on a device.
fn no_macro(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    if ctx.editor.macro_recording() || ctx.editor.macro_replaying() {
        return Err(CommandError::new(
            "Not while a keyboard macro is recorded or runs",
        ));
    }
    Ok(())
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
mod tests;
