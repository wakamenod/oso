//! Java's command (ADR 0356, step 6): importing the project's build again. It only asks: the host
//! asks the language server, which runs the build.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::ServerRequest;

/// Java's commands. Reloading runs the project's own code, so it needs the person.
pub const COMMANDS: &[Command] = &[Command {
    name: "java-reload-project",
    doc: "Import the project's Gradle or Maven build again, after a build file changed.\n\nThis runs the project's build scripts and may download what they name, each time it is used. It works from any file of the project, such as the `build.gradle` or `pom.xml` you just saved, while the project's Java server, `jdtls`, runs. The build files are read as they are on the disk, so save them first. A save alone never imports: the echo area then names this command. The modeline shows the import's progress, and an error in a build file shows as a diagnostic.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: reload,
    state: None,
}];

fn reload(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ctx.editor
        .request_server(ServerRequest::ImportAgain(buffer, Mode::Java));
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::*;

    #[test]
    fn it_asks_the_host_for_the_selected_buffer() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let registry = crate::commands::registry();
        let id = registry.lookup("java-reload-project").unwrap();
        let mut ctx = Ctx::new(&mut editor);
        registry.execute(id, &mut ctx, Args::NONE).unwrap();
        assert_eq!(
            editor.take_server_requests(),
            [ServerRequest::ImportAgain(buffer, Mode::Java)]
        );
    }
}
