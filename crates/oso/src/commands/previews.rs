//! The commands of the window of previews (ADR 0360, step 3): listing a file's named previews,
//! choosing one, going to it, and its picture. They only ask: the host keeps the list.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Reach};
use oso_core::editor::PreviewRequest;

const fn command(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        // Drawing one will build and run the project's code (ADR 0360).
        reach: Reach::Person,
        run,
        state: None,
    }
}

/// What the host's question before a project's first drawing runs with `y`.
pub const DRAW_COMMAND: &str = "preview-draw-project";
/// The prompt the host opens in its place where a Swift project has several schemes, or none with a
/// file, and the list it completes over.
pub const SCHEME_COMMAND: &str = "preview-use-scheme";
pub const SCHEMES_LIST: &str = "preview-schemes";
/// What the question before the simulator is deleted runs with `y`.
#[cfg(target_os = "macos")]
pub const DELETE_SIMULATOR_COMMAND: &str = "preview-delete-simulator-confirm";

/// What the question before the simulator is made runs with `y`.
#[cfg(target_os = "macos")]
pub const MAKE_SIMULATOR_COMMAND: &str = "preview-make-simulator";

/// The prompt the host opens over the iPhones and iPads there are, and that list.
pub const MODEL_COMMAND: &str = "preview-use-model";
pub const MODELS_LIST: &str = "preview-models";

/// Whether the prompt over `list` shows its rows as they come: the schemes, and the iPhones and iPads.
pub(crate) fn listed_in_given_order(list: &str) -> bool {
    lists_schemes(list) || list == MODELS_LIST
}

/// Whether the prompt over `list` shows its rows as they come, the likeliest first, and takes other
/// text too: a scheme Xcode made by itself has no file.
pub(crate) fn lists_schemes(list: &str) -> bool {
    list == SCHEMES_LIST
}

/// The commands of the window of previews.
pub(super) const COMMANDS: &[Command] = &[
    command(
        "preview-open",
        "List this file's previews in the other window: SwiftUI's in Swift, and in Kotlin each `@Preview` of a function.\n\nIn a trusted project, a Compose preview is drawn with Google's `android` program, which you install yourself. oso asks before a project's first drawing, as that builds the project and runs its code. On the Mac, a SwiftUI preview is drawn with your Xcode, from a copy of the app that oso builds in a folder of its own. With several schemes, oso asks for one. A Swift package with no Xcode project is listed, not drawn yet.\n\nThe chosen preview is drawn when you choose it, after each of your saves, and at `g`. What an agent changes only makes the picture old.\n\nThe list follows the code as it is typed, and the preview the cursor is in is the chosen one. The selection stays in the code. With one window, that is split, to the right if it has 80 columns or more, else below. In the list, `n` and `p` choose another, `RET` goes to it in the code and `q` closes the window.",
        open,
    ),
    command(
        "preview-next",
        "Choose the preview after the chosen one in the list of previews.",
        |ctx, _| in_list(ctx, PreviewRequest::Step { forward: true }),
    ),
    command(
        "preview-previous",
        "Choose the preview before the chosen one in the list of previews.",
        |ctx, _| in_list(ctx, PreviewRequest::Step { forward: false }),
    ),
    command(
        "preview-visit",
        "Go to the chosen preview of the list in the code.",
        |ctx, _| in_list(ctx, PreviewRequest::Visit),
    ),
    command(
        "preview-refresh",
        "Draw the chosen preview of the list again.\n\nIt also draws again after three failures in a row, and asks again if the question before a project's first drawing had no `y`. `C-g` ends a drawing.",
        |ctx, _| in_list(ctx, PreviewRequest::Refresh),
    ),
    command(
        "preview-dark",
        "Show the SwiftUI previews of the list in dark mode, or in light mode again.\n\nIt holds for every preview of the list. `preview-save-picture` saves the one that is shown. A Compose preview is dark where the code says so, as with `@PreviewLightDark` above its function.",
        |ctx, _| in_list(ctx, PreviewRequest::Dark),
    ),
    command(
        "preview-whole-screen",
        "Show the whole screen that a small SwiftUI preview stands on, or the view alone again.\n\nIt holds for every preview of the list. `preview-save-picture` saves the one that is shown. A Compose preview has its own size only.",
        |ctx, _| in_list(ctx, PreviewRequest::WholeScreen),
    ),
    command(
        "preview-iphone",
        "Show the SwiftUI previews of the list as on an iPhone, or as on the Mac again.\n\nThey are drawn in a simulator of oso's own, which shows no window. Before oso makes it, it asks. The simulators you made in Xcode are never touched. An app that does not build for the Mac is drawn there by itself. It is shut down 10 minutes after the last drawing, once no window shows the list, and when oso ends. `preview-delete-simulator` deletes it.",
        |ctx, _| in_list(ctx, PreviewRequest::IPhone),
    ),
    command(
        "preview-text-size",
        "Show the iPhone's previews of the list with the largest text size that iOS has, or with the usual one again.\n\nIt holds for every preview of the list, and each is drawn once at each size. On the Mac a text ignores its size setting: `preview-iphone` first shows the iPhone's look. A preview that sets its own size keeps it. For a Compose preview, put `@PreviewFontScale` above its function.",
        |ctx, _| in_list(ctx, PreviewRequest::TextSize),
    ),
    command(
        "preview-landscape",
        "Show the iPad's previews of the list in landscape, or in portrait again.\n\nIt holds for every preview of the list, and each is drawn once each way. `preview-model` picks an iPad. An iPhone is shown in portrait alone.",
        |ctx, _| in_list(ctx, PreviewRequest::Landscape),
    ),
    command(
        "preview-model",
        "Pick the iPhone or iPad that the SwiftUI previews of the list are shown as on, by its name.\n\nThey are those of the newest iOS that Xcode has installed. Each that you pick is a simulator of its own, of about 2 GB, which oso makes after a question; `made` stands beside one that is there. Only one is on at a time. `preview-iphone` shows the Mac's look again.",
        |ctx, _| in_list(ctx, PreviewRequest::Models),
    ),
    Command {
        name: MODEL_COMMAND,
        doc: "Show the previews as on the iPhone or iPad read in a prompt.\n\n`preview-model` opens the prompt. It does nothing when nothing waits.",
        args: ArgSpec::Listed {
            list: MODELS_LIST,
            prompt: "Show the previews on: ",
            history: "preview-model",
        },
        reach: Reach::Person,
        run: |ctx, _| {
            let name = ctx.answer().unwrap_or_default().to_owned();
            ask(ctx, PreviewRequest::Model(name))
        },
        state: None,
    },
    command(
        DRAW_COMMAND,
        "Agree that this project's previews are drawn, as the question before its first drawing asks.\n\nThe question runs it with `y`; it does nothing when nothing waits.",
        |ctx, _| ask(ctx, PreviewRequest::Draw),
    ),
    Command {
        name: SCHEME_COMMAND,
        doc: "Agree that this project's SwiftUI previews are drawn, built with the scheme read in a prompt.\n\nThe prompt opens before a project's first drawing if it has several schemes, or none with a file. The one that `swift-bind-xcode` was given comes first; `M-RET` gives a name as typed. It does nothing when nothing waits.",
        args: ArgSpec::Listed {
            list: SCHEMES_LIST,
            prompt: "Scheme to build (runs its code, may fetch packages): ",
            history: "preview-scheme",
        },
        reach: Reach::Person,
        run: use_scheme,
        state: None,
    },
    Command {
        name: "preview-save-picture",
        doc: "Save the picture of the chosen preview as a new PNG file, its name read in a prompt.\n\nIt is saved at its own size, as it was drawn. A file there already is never written over.",
        args: ArgSpec::File {
            prompt: "Save the picture to:",
            history: "file",
        },
        reach: Reach::Person,
        run: save_picture,
        state: None,
    },
    #[cfg(target_os = "macos")]
    command(
        MAKE_SIMULATOR_COMMAND,
        "Agree that oso makes a simulator for iPhone previews, as a question asks before the first.\n\nThe question runs it with `y`; it does nothing when nothing waits.",
        |ctx, _| ask(ctx, PreviewRequest::MakeSimulator),
    ),
    #[cfg(target_os = "macos")]
    command(
        "preview-delete-simulator",
        "Delete every simulator that oso made for previews, after a question.\n\nThey are oso's own: the simulators you made in Xcode are never touched. While another oso is using one, all stay.",
        |ctx, _| ask(ctx, PreviewRequest::DeleteSimulator),
    ),
    #[cfg(target_os = "macos")]
    command(
        DELETE_SIMULATOR_COMMAND,
        "Delete the simulators that a question asked about.\n\nThe `y` of `preview-delete-simulator`'s question. It does nothing when nothing waits.",
        |ctx, _| ask(ctx, PreviewRequest::ConfirmDeleteSimulator),
    ),
];

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if !matches!(ctx.editor.current().1.mode(), Mode::Swift | Mode::Kotlin) {
        return Err(CommandError::new(
            "Only a Swift or Kotlin file's previews are listed",
        ));
    }
    ask(ctx, PreviewRequest::Open)
}

fn use_scheme(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not given to xcodebuild")?;
    let scheme = ctx.answer().unwrap_or_default().to_owned();
    ask(ctx, PreviewRequest::Scheme(scheme))
}

fn save_picture(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(
        ctx,
        "A name holding what may be secret is not written to disk",
    )?;
    let path = ctx.answer().unwrap_or_default().to_owned();
    in_list(ctx, PreviewRequest::SavePicture(path))
}

fn in_list(ctx: &mut Ctx<'_>, request: PreviewRequest) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.mode() != Mode::Previews {
        return Err(CommandError::new(
            "Not in a list of previews (M-x preview-open)",
        ));
    }
    ask(ctx, request)
}

fn ask(ctx: &mut Ctx<'_>, request: PreviewRequest) -> Result<(), CommandError> {
    ctx.editor.request_preview(request);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::Args;
    use oso_core::editor::PreviewRequest;

    use super::super::tests::{editor, run};

    #[test]
    fn a_files_previews_are_asked_for_and_the_lists_keys_work_in_it_alone() {
        let mut editor = editor("#Preview { Text(\"a\") }\n");
        let no = run(&mut editor, "preview-open", Args::NONE).0;
        assert!(no.unwrap_err().contains("Only a Swift or Kotlin file"));
        let id = editor.window().buffer();
        for mode in [Mode::Kotlin, Mode::Swift] {
            assert!(editor.set_buffer_mode(id, mode));
            run(&mut editor, "preview-open", Args::NONE).0.unwrap();
        }
        let elsewhere = run(&mut editor, "preview-next", Args::NONE).0;
        assert!(elsewhere.unwrap_err().contains("Not in a list of previews"));
        let list = editor.add_previews();
        editor.show(list);
        for name in [
            "preview-next",
            "preview-previous",
            "preview-visit",
            "preview-refresh",
            "preview-text-size",
            "preview-landscape",
            "preview-model",
            super::DRAW_COMMAND,
        ] {
            run(&mut editor, name, Args::NONE).0.unwrap();
        }
        assert_eq!(
            editor.take_preview_requests(),
            [
                PreviewRequest::Open,
                PreviewRequest::Open,
                PreviewRequest::Step { forward: true },
                PreviewRequest::Step { forward: false },
                PreviewRequest::Visit,
                PreviewRequest::Refresh,
                PreviewRequest::TextSize,
                PreviewRequest::Landscape,
                PreviewRequest::Models,
                PreviewRequest::Draw,
            ]
        );
    }
}
