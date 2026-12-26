//! The commands of the window of previews (ADR 0360, step 3): listing a file's named previews,
//! choosing one, and going to it. They only ask: the host keeps the list.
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

/// The commands of the window of previews.
pub(super) const COMMANDS: &[Command] = &[
    command(
        "preview-open",
        "List this file's previews in the other window: SwiftUI's in Swift, and in Kotlin each `@Preview` of a function.\n\nThey are listed, not drawn yet. The list follows the code as it is typed, and the preview the cursor is in is the chosen one. The selection stays in the code. With one window, that is split, to the right if it has 80 columns or more, else below. In the list, `n` and `p` choose another, `RET` goes to it in the code and `q` closes the window.",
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
        for name in ["preview-next", "preview-previous", "preview-visit"] {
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
            ]
        );
    }
}
