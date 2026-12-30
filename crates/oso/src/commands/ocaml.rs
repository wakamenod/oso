//! OCaml's commands (ADR 0378): from an implementation to its interface, and back.
//!
//! Must not depend on: winit, the GPU or `bindings`, or the file system; the host looks for the file.
//!
//! - The other file is told by its name alone, in the same directory: no server is asked and no project
//!   trusted.
//! - One that is not there is not made: the echo area says so.

use std::path::{Path, PathBuf};

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::FirstVisit;

/// OCaml's commands.
pub const COMMANDS: &[Command] = &[Command {
    name: "ocaml-find-alternate-file",
    doc: "Visit the interface of this implementation, or the implementation of this interface.\n\nFrom `tide.ml` it goes to `tide.mli` in the same directory, and from there back. When there is no such file, it says so and makes none.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: find_alternate_file,
    state: None,
}];

fn find_alternate_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    let window = window.id();
    let other =
        (buffer.path().and_then(alternate)).ok_or(CommandError::new("Not a .ml or .mli file"))?;
    let open = (ctx.editor.buffers()).any(|(_, buffer)| buffer.path() == Some(other.as_path()));
    if open {
        // Its place stays, and a new file that is not saved yet counts as there.
        return super::files::visit(ctx, other);
    }
    let name = other.file_name().unwrap_or_default().to_string_lossy();
    let missing = format!("No {} beside this file", super::files::name_asked(&name));
    ctx.editor.request_first_visit(FirstVisit {
        candidates: vec![other],
        line: 1,
        column: 0,
        missing,
        window,
    });
    Ok(())
}

/// The interface of the implementation at `path`, or the implementation of the interface there.
fn alternate(path: &Path) -> Option<PathBuf> {
    let extension = path.extension()?;
    let other = if extension.eq_ignore_ascii_case("ml") {
        "mli"
    } else if extension.eq_ignore_ascii_case("mli") {
        "ml"
    } else {
        return None;
    };
    Some(path.with_extension(other))
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::command::ExecuteError;
    use oso_core::editor::Editor;

    use super::*;

    fn at(name: &str) -> PathBuf {
        let root = if cfg!(windows) { "C:/w" } else { "/w" };
        PathBuf::from(format!("{root}/{name}"))
    }

    fn visiting(name: &str) -> Buffer {
        Buffer::visiting(at(name))
    }

    fn run(editor: &mut Editor) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup("ocaml-find-alternate-file").unwrap();
        match registry.execute(id, &mut Ctx::new(editor), Args::NONE) {
            Err(ExecuteError::Failed { error, .. }) => Err(error.message().to_owned()),
            result => {
                result.unwrap();
                Ok(())
            }
        }
    }

    #[test]
    fn the_other_file_has_the_other_ending() {
        for (name, other) in [
            ("tide.ml", Some("tide.mli")),
            ("tide.mli", Some("tide.ml")),
            ("TIDE.ML", Some("TIDE.mli")),
            ("tide.pp.ml", Some("tide.pp.mli")),
            (".ocamlinit", None),
            ("tide.mll", None),
            ("ml", None),
        ] {
            assert_eq!(alternate(&at(name)), other.map(at), "{name}");
        }
    }

    #[test]
    fn a_file_not_open_is_looked_for_beside_this_one() {
        let mut editor = Editor::with_buffer(visiting("tide.ml"));
        run(&mut editor).unwrap();
        let asked = editor.take_first_visits();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].candidates, [at("tide.mli")]);
        assert_eq!(asked[0].missing, "No tide.mli beside this file");
        assert_eq!(asked[0].window, editor.window().id());
        assert!(editor.take_visits().is_empty());
    }

    #[test]
    fn a_file_open_already_is_shown() {
        let mut editor = Editor::with_buffer(visiting("tide.mli"));
        let other = editor.add_buffer(visiting("tide.ml"));
        run(&mut editor).unwrap();
        assert_eq!(editor.window().buffer(), other);
        assert!(editor.take_first_visits().is_empty());
    }

    #[test]
    fn a_buffer_with_no_such_file_says_so() {
        for buffer in [Buffer::from_text("t", ""), visiting("tide.rs")] {
            let mut editor = Editor::with_buffer(buffer);
            assert_eq!(run(&mut editor), Err("Not a .ml or .mli file".to_owned()));
            assert!(editor.take_first_visits().is_empty());
        }
    }
}
