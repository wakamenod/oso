//! Flutter's commands (ADR 0343): running a package's app, ending it and showing its log,
//! reloading its code, going by the places its log names, choosing the device it runs on,
//! getting packages, and forgetting what oso keeps for one. They are hidden until one is visited. They only ask, but for the moves in a log:
//! the host finds the SDK, runs Flutter's tool and keeps the file on threads of its own.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, FlutterRequest};
use oso_core::rope::Rope;
use oso_core::selection::SelectionSet;

use places::Place;

mod places;

/// The list `flutter-use-device` completes over: the devices, then the emulators not running.
pub const DEVICES_LIST: &str = "flutter-devices";
/// The prompt the host opens for `flutter-select-device`, and fills as rows are found.
pub const DEVICE_COMMAND: &str = "flutter-use-device";

/// The prompt the host opens for `C-u flutter-run`, once the package and what is kept are known.
pub const ARGUMENTS_COMMAND: &str = "flutter-use-arguments";

/// The command that turns reload on save on and off.
const TOGGLE: &str = "flutter-toggle-reload-on-save";

/// Whether the prompt over `list` shows its rows in the order given: the devices before the
/// emulators.
pub fn listed_in_given_order(list: &str) -> bool {
    list == DEVICES_LIST
}

/// The names the host hides until a package was visited in a trusted project (ADR 0343, Keys):
/// the commands and their menu.
pub const HIDDEN: [&str; 15] = [
    "flutter-run",
    ARGUMENTS_COMMAND,
    "flutter-hot-reload",
    "flutter-hot-restart",
    "flutter-visit-place",
    "flutter-next-place",
    "flutter-previous-place",
    "flutter-quit",
    "flutter-show-log",
    TOGGLE,
    "flutter-select-device",
    DEVICE_COMMAND,
    "flutter-pub-get",
    "flutter-forget",
    "flutter",
];

/// Flutter's commands. Each needs the person: it starts Flutter's tool, or changes what the
/// person keeps.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "flutter-run",
        doc: "Run the app of this buffer's Flutter package, the nearest directory with a `pubspec.yaml`.\n\nIt starts the Flutter SDK's own `flutter run`, in debug mode, on the device kept for the package, else on `[flutter] device`, else on the only one there is. With no device kept or named, one in a window of `device-open` is taken before that. A simulator that is off is turned on first, in such a window, and `C-g` ends the wait. With several, or when the device is not there, `flutter-select-device`'s prompt opens, and the app runs on what you choose.\n\nWhat the tool and the app write goes to `*flutter: PACKAGE*`, which `flutter-show-log` shows. One app runs for a project, and at most 4 in all. A run that fails, and the first error the app logs since its start or its last reload, show it. The headers of the project's Dart buffers say how the app does. `flutter-hot-reload` reloads its code, `flutter-quit` ends it, and so do killing its log and leaving oso. Only in a trusted project.\n\nWith `C-u`, read extra arguments for `flutter run` first, such as `--flavor dev -t lib/main_dev.dart`. They are kept for the package, over restarts, and later runs take them too; empty them with `C-u` again. No shell reads them, but quotes and backslashes keep blanks. Those that may hold a secret, such as a `--dart-define` with a value, last until oso quits, and agents never read that run's log, whose header says `private`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run,
        state: None,
    },
    Command {
        name: ARGUMENTS_COMMAND,
        doc: "Run the app with the arguments read in a prompt: what `C-u` flutter-run asks.\n\n`-d` is not taken: `flutter-select-device` chooses the device.",
        args: ArgSpec::Text {
            prompt: "Arguments of flutter run: ",
            // None: they may hold a key.
            history: "",
        },
        reach: Reach::Person,
        run: use_arguments,
        state: None,
    },
    Command {
        name: "flutter-hot-reload",
        doc: "Reload the code of the Flutter app that runs for this buffer's project, or that writes in this log.\n\nThe app keeps its state. The echo area says how long it took, or why it failed, and a failure shows the log. It takes files as they are on disk: save first. A save of yours does this by itself, unless `flutter-toggle-reload-on-save` turned that off.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hot_reload,
        state: None,
    },
    Command {
        name: "flutter-hot-restart",
        doc: "Restart the Flutter app that runs for this buffer's project, or that writes in this log, with its code as it is on disk.\n\nThe app starts afresh, without its state, and is not built again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hot_restart,
        state: None,
    },
    Command {
        name: "flutter-visit-place",
        doc: "Open the file that this line of a Flutter app's log names, at its line.\n\nIt takes the place at the cursor, else the line's first: `package:app/main.dart:34:12`, a `file:` one, or `lib/main.dart:34:12`. Only a file of the project or of the Flutter SDK opens. `xref-go-back` goes back to the log.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: visit_place,
        state: None,
    },
    Command {
        name: "flutter-next-place",
        doc: "Go to the next line of this Flutter app's log that names a place in a file.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next_place,
        state: None,
    },
    Command {
        name: "flutter-previous-place",
        doc: "Go to the previous line of this Flutter app's log that names a place in a file.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous_place,
        state: None,
    },
    Command {
        name: "flutter-quit",
        doc: "End the Flutter app that runs for this buffer's project, or that writes in this log.\n\nThe app is asked to stop. If it still runs 5 seconds later, Flutter's tool and what it started are ended. A build under way is ended at once.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quit,
        state: None,
    },
    Command {
        name: "flutter-show-log",
        doc: "Show in another window what the last `flutter-run` of this buffer's project wrote.\n\nThe log keeps its last 8 MiB, never on disk. A debugger's address in it has no token. There `r` reloads the app and `R` restarts it, `n` and `p` go by the places that lines name, `RET` opens one, and `q` closes the window, and the app runs on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show_log,
        state: None,
    },
    Command {
        name: TOGGLE,
        doc: "Turn on or off that a save reloads the Flutter app that runs, in every project.\n\nWhile it is on, each save of yours of a `.dart` file of the app's package reloads its code, as `flutter-hot-reload` does. Several files saved at once are one reload, and a save during the first build or during a reload is one more after it. Only for an app in debug mode. The reload takes every file of the app as it is on disk, also what an agent wrote there. An agent's own save through oso reloads nothing: the modeline says `waits: reload` until your next save there or the next reload.\n\nIt is on by default. `[flutter] reload-on-save` in `config.toml` sets it, and this command changes it until oso ends or that setting changes.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle_reload_on_save,
        state: Some(Editor::flutter_reload_on_save),
    },
    Command {
        name: "flutter-select-device",
        doc: "Choose the device this buffer's Flutter package runs on, or an emulator to start.\n\nA prompt opens at once with the devices last seen, and more rows come as `flutter daemon` finds them: the devices, then the iOS simulators that are off, by name, and the emulators that are not running, each with its platform. The prompt says which device is kept now. An emulator chosen is started, and becomes the device once it is up. A simulator is turned on in oso, as `device-open` does it, and no Apple window opens.\n\nThe choice is kept for the package, the nearest directory with a `pubspec.yaml`, over restarts and for every worktree of the repository; `flutter-forget` drops it. Only in a trusted project. The daemon is the Flutter SDK's own, found as the Dart language server's SDK is, and is stopped after 10 minutes with no question.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: select_device,
        state: None,
    },
    Command {
        name: DEVICE_COMMAND,
        doc: "Take the device or the emulator read in a prompt: what flutter-select-device asks.\n\nOnly one that `flutter daemon` told of is taken.",
        args: ArgSpec::Listed {
            list: DEVICES_LIST,
            prompt: "Device: ",
            history: "flutter-device",
        },
        reach: Reach::Person,
        run: use_device,
        state: None,
    },
    Command {
        name: "flutter-pub-get",
        doc: "Get what this buffer's Dart or Flutter package depends on: `flutter pub get`, in its directory.\n\nIt starts the Flutter SDK's own `flutter`, which reaches the network. The echo area says how it ended. What it wrote is in `*flutter pub get: PACKAGE*`, which shows in another window only when it fails, and which agents never read. One runs for a project, and `C-u` ends it. Only in a trusted project.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: pub_get,
        state: None,
    },
    Command {
        name: "flutter-forget",
        doc: "Forget the device and the extra arguments kept for this buffer's Flutter package.\n\nWith `C-u`, forget those of every package. They go from memory and from `flutter/projects` in oso's state directory, for other running instances of oso too.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: forget,
        state: None,
    },
];

fn run(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let with = args.prefix().is_some();
    ask(ctx, |buffer| FlutterRequest::Run { buffer, ask: with })
}

fn use_arguments(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let line = ctx.answer().unwrap_or_default().to_owned();
    let secret = ctx.answer_secret();
    ctx.editor
        .request_flutter(FlutterRequest::RunWith { line, secret });
    ctx.request_redraw();
    Ok(())
}

fn quit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::Quit { buffer })
}

fn show_log(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::ShowLog { buffer })
}

fn hot_reload(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::Reload {
        buffer,
        full: false,
    })
}

fn hot_restart(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::Reload { buffer, full: true })
}

fn toggle_reload_on_save(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let on = !ctx.editor.flutter_reload_on_save();
    ctx.editor.set_flutter_reload_on_save(on);
    ctx.editor.done(if on {
        "A save now reloads the Flutter app that runs"
    } else {
        "A save reloads no Flutter app"
    });
    ctx.request_redraw();
    Ok(())
}

/// The log in the selected window, its text and the cursor's offset.
fn log(ctx: &Ctx<'_>) -> Result<(BufferId, Rope, usize), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::FlutterLog {
        return Err(CommandError::new("Not a Flutter app's log"));
    }
    let cursor = window.selections.primary().cursor;
    Ok((window.buffer(), buffer.text().clone(), cursor))
}

fn visit_place(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (log, text, cursor) = log(ctx)?;
    let place =
        places::at(&text, cursor).ok_or(CommandError::new("This line names no place in a file"))?;
    let Place {
        name, line, column, ..
    } = place;
    ctx.editor.request_flutter(FlutterRequest::Visit {
        log,
        place: name,
        line,
        column,
    });
    ctx.request_redraw();
    Ok(())
}

fn next_place(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    go_by_places(ctx, true)
}

fn previous_place(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    go_by_places(ctx, false)
}

fn go_by_places(ctx: &mut Ctx<'_>, forward: bool) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (_, text, cursor) = log(ctx)?;
    let (to, refused) = match places::next(&text, cursor, forward) {
        places::Next::At(at) => (at, None),
        places::Next::Far(at) => (at, Some("No place near: press again to look on")),
        places::Next::None if forward => return Err(CommandError::new("No later place")),
        places::Next::None => return Err(CommandError::new("No earlier place")),
    };
    ctx.editor.current_mut().0.selections = SelectionSet::new(to);
    ctx.request_redraw();
    refused.map_or(Ok(()), |why| Err(CommandError::new(why)))
}

/// Asks the host for what `request` makes of the selected window's buffer.
fn ask(
    ctx: &mut Ctx<'_>,
    request: impl FnOnce(BufferId) -> FlutterRequest,
) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_flutter(request(buffer));
    ctx.request_redraw();
    Ok(())
}

fn pub_get(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let stop = args.prefix().is_some();
    ask(ctx, |buffer| FlutterRequest::PubGet { buffer, stop })
}

fn select_device(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::SelectDevice { buffer })
}

fn use_device(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not given to flutter")?;
    let answer = ctx.answer().unwrap_or_default().to_owned();
    ctx.editor
        .request_flutter(FlutterRequest::UseDevice { answer });
    ctx.request_redraw();
    Ok(())
}

fn forget(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_flutter(if args.prefix().is_some() {
        FlutterRequest::ForgetAll
    } else {
        FlutterRequest::Forget { buffer }
    });
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requests(name: &str, args: Args) -> Vec<FlutterRequest> {
        let mut editor = Editor::default();
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        registry
            .execute(id, &mut Ctx::new(&mut editor), args)
            .unwrap();
        editor.take_flutter_requests()
    }

    #[test]
    fn forgetting_is_for_the_package_and_with_a_prefix_for_every_one() {
        let buffer = Editor::default().window().buffer();
        assert_eq!(
            requests("flutter-forget", Args::NONE),
            [FlutterRequest::Forget { buffer }]
        );
        assert_eq!(
            requests("flutter-forget", Args::numeric(4)),
            [FlutterRequest::ForgetAll]
        );
        assert_eq!(
            requests("flutter-select-device", Args::NONE),
            [FlutterRequest::SelectDevice { buffer }]
        );
        assert_eq!(
            requests("flutter-run", Args::NONE),
            [FlutterRequest::Run { buffer, ask: false }]
        );
        assert_eq!(
            requests("flutter-run", Args::numeric(4)),
            [FlutterRequest::Run { buffer, ask: true }]
        );
    }

    #[test]
    fn a_save_s_reload_is_turned_off_and_on_again_and_said() {
        let mut editor = Editor::default();
        for (on, said) in [
            (false, "A save reloads no Flutter app"),
            (true, "A save now reloads the Flutter app that runs"),
        ] {
            let (ran, _) = crate::commands::tests::run(&mut editor, TOGGLE, Args::NONE);
            ran.unwrap();
            assert_eq!(editor.flutter_reload_on_save(), on);
            let kept = crate::commands::messages::kept_messages(&editor);
            assert_eq!(kept.last().unwrap(), said);
        }
    }

    #[test]
    fn getting_packages_is_ended_with_a_prefix() {
        let buffer = Editor::default().window().buffer();
        for (args, stop) in [(Args::NONE, false), (Args::numeric(4), true)] {
            let asked = requests("flutter-pub-get", args);
            assert_eq!(asked, [FlutterRequest::PubGet { buffer, stop }]);
        }
    }

    #[test]
    fn every_command_is_hidden_with_its_menu() {
        let mut names: Vec<_> = COMMANDS.iter().map(|command| command.name).collect();
        names.push("flutter");
        names.sort_unstable();
        let mut hidden = HIDDEN.to_vec();
        hidden.sort_unstable();
        assert_eq!(hidden, names);
    }
}
