//! Flutter's commands (ADR 0343): running a package's app, ending it and showing its log,
//! choosing the device it runs on, and forgetting what oso keeps for a package. They only ask:
//! the host finds the SDK, runs Flutter's tool and keeps the file on threads of its own.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::FlutterRequest;

/// The list `flutter-use-device` completes over: the devices, then the emulators not running.
pub const DEVICES_LIST: &str = "flutter-devices";
/// The prompt the host opens for `flutter-select-device`, and fills as rows are found.
pub const DEVICE_COMMAND: &str = "flutter-use-device";

/// Whether the prompt over `list` shows its rows in the order given: the devices before the
/// emulators.
pub fn listed_in_given_order(list: &str) -> bool {
    list == DEVICES_LIST
}

/// Flutter's commands. Each needs the person: it starts Flutter's tool, or changes what the
/// person keeps.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "flutter-run",
        doc: "Run the app of this buffer's Flutter package, the nearest directory with a `pubspec.yaml`.\n\nIt starts the Flutter SDK's own `flutter run`, in debug mode, on the device kept for the package, else on `[flutter] device`, else on the only one there is. With several, or when that device is not there, `flutter-select-device`'s prompt opens, and the app runs on what you choose.\n\nWhat the tool and the app write goes to `*flutter: PACKAGE*`, which `flutter-show-log` shows. One app runs for a project, and at most 4 in all. `flutter-quit` ends it, and so do killing its log and leaving oso. Only in a trusted project.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run,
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
        doc: "Show in another window what the last `flutter-run` of this buffer's project wrote.\n\nThe log keeps its last 8 MiB, never on disk. A debugger's address in it has no token. `q` there closes the window, and the app runs on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show_log,
        state: None,
    },
    Command {
        name: "flutter-select-device",
        doc: "Choose the device this buffer's Flutter package runs on, or an emulator to start.\n\nA prompt opens at once with the devices last seen, and more rows come as `flutter daemon` finds them: the devices, then the emulators that are not running, each with its platform. The prompt says which device is kept now. An emulator chosen is started, and becomes the device once it is up.\n\nThe choice is kept for the package, the nearest directory with a `pubspec.yaml`, over restarts and for every worktree of the repository; `flutter-forget` drops it. Only in a trusted project. The daemon is the Flutter SDK's own, found as the Dart language server's SDK is, and is stopped after 10 minutes with no question.",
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
        name: "flutter-forget",
        doc: "Forget the device and the extra arguments kept for this buffer's Flutter package.\n\nWith `C-u`, forget those of every package. They go from memory and from `flutter/projects` in oso's state directory, for other running instances of oso too.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: forget,
        state: None,
    },
];

fn run(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::Run { buffer })
}

fn quit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::Quit { buffer })
}

fn show_log(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| FlutterRequest::ShowLog { buffer })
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
    use oso_core::editor::Editor;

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
    }
}
