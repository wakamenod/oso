//! Swift's commands (ADR 0346, step 6): binding an Xcode project, so that its language server
//! has the project's compile flags, with the prompts and the question that takes. They only ask:
//! the host looks for the project and runs `xcode-build-server` on threads of its own.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{ServerRequest, XcodeRequest};

/// The list `swift-use-xcode-project` completes over: the workspaces or projects of a directory.
pub const PROJECTS_LIST: &str = "xcode-projects";
/// The list `swift-use-xcode-scheme` completes over: the names of the scheme files there.
pub const SCHEMES_LIST: &str = "xcode-schemes";
/// The prompt the host opens when a directory holds several projects.
pub const PROJECT_COMMAND: &str = "swift-use-xcode-project";
/// The prompt the host opens for the scheme.
pub const SCHEME_COMMAND: &str = "swift-use-xcode-scheme";
/// The `y` of the question before a `buildServer.json` there is written again.
pub const AGAIN_COMMAND: &str = "swift-bind-xcode-again";

/// Swift's commands. Each needs the person: it leads to a program that writes in the project.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "swift-bind-xcode",
        doc: "Bind the Xcode project of this file, so that the language server of Swift and Objective-C reads it.\n\n`sourcekit-lsp` reads no Xcode project by itself: it needs a `buildServer.json`, which the program `xcode-build-server` writes. That program is not part of oso: install it first. This command looks for the nearest directory with an `.xcworkspace` or an `.xcodeproj`, from the file up to the project's root, a workspace before a project. It asks which one, if there are several, then the scheme. A scheme that has no file, as one Xcode makes by itself, can be typed. Then it runs `xcode-build-server config` in that directory and starts the server again.\n\nIt asks before it writes a `buildServer.json` that is there. The file holds this computer's paths, so you may want git to ignore it. The program asks Xcode's `xcodebuild` for the build's settings, which may fetch the project's packages over the network. `C-g` stops it, and it stops by itself after 2 minutes. What it says goes to `*LSP*`. Only in a trusted project.\n\nThe compile flags come from the project's last build: build it once in Xcode.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: bind,
        state: None,
    },
    Command {
        name: PROJECT_COMMAND,
        doc: "Take the Xcode workspace or project read in a prompt: what `swift-bind-xcode` asks when a directory holds several.",
        args: ArgSpec::Listed {
            list: PROJECTS_LIST,
            prompt: "Xcode project: ",
            history: "xcode-project",
        },
        reach: Reach::Person,
        run: use_project,
        state: None,
    },
    Command {
        name: SCHEME_COMMAND,
        doc: "Take the scheme read in a prompt: what `swift-bind-xcode` asks.\n\nThe rows are the scheme files' names; `M-RET` gives a name as typed.",
        args: ArgSpec::Listed {
            list: SCHEMES_LIST,
            prompt: "Scheme: ",
            history: "xcode-scheme",
        },
        reach: Reach::Person,
        run: use_scheme,
        state: None,
    },
    Command {
        name: AGAIN_COMMAND,
        doc: "Write the `buildServer.json` that is there again, as the question before it asks.\n\nThe question `swift-bind-xcode` opens runs it with `y`; it does nothing when nothing waits.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: again,
        state: None,
    },
];

fn bind(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ask(ctx, XcodeRequest::Bind(buffer));
    Ok(())
}

fn use_project(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx)?;
    ask(ctx, XcodeRequest::Project(name));
    Ok(())
}

fn use_scheme(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx)?;
    ask(ctx, XcodeRequest::Scheme(name));
    Ok(())
}

fn again(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, XcodeRequest::Again);
    Ok(())
}

/// What the prompt read, refused if it may hold a secret: it would be on a command line.
fn answer(ctx: &mut Ctx<'_>) -> Result<String, CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not given to xcode-build-server")?;
    Ok(ctx.answer().unwrap_or_default().to_owned())
}

fn ask(ctx: &mut Ctx<'_>, request: XcodeRequest) {
    ctx.editor.request_server(ServerRequest::Xcode(request));
    ctx.request_redraw();
}

#[cfg(test)]
mod tests {
    use oso_core::command::Invocation;
    use oso_core::editor::Editor;

    use super::*;

    #[test]
    fn each_asks_the_host() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let registry = crate::commands::registry();
        for command in COMMANDS {
            let id = registry.lookup(command.name).unwrap();
            let invocation = Invocation {
                answer: Some("App"),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            registry.execute(id, &mut ctx, Args::NONE).unwrap();
        }
        let asked = [
            XcodeRequest::Bind(buffer),
            XcodeRequest::Project("App".into()),
            XcodeRequest::Scheme("App".into()),
            XcodeRequest::Again,
        ];
        assert_eq!(
            editor.take_server_requests(),
            asked.map(ServerRequest::Xcode)
        );
    }
}
