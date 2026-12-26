//! `C-x s`: saving the modified buffers that visit a file, one question a file.
//!
//! Must not depend on: winit, the GPU, `bindings` or files; the editor keeps the run and
//! queues the saves, and the host writes on threads of its own.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, SaveSomeAnswer, SaveSomeAsk};
use oso_core::minibuffer::KeyAnswer;

/// The most cells of a file's place a question says: its end, which names the file.
const PLACE_CELLS: usize = 40;

/// The command's name, which its questions run.
const NAME: &str = "save-some-buffers";

/// The command.
pub const COMMANDS: &[Command] = &[Command {
    name: NAME,
    doc: "Save the modified files, asking about each.\n\nEach file with unsaved edits gets a question: `y` saves it, `n` leaves it, `!` saves it and all that are left, `.` saves it and asks no more, and `q` or `C-g` stops. What was saved stays saved. A file that a save found changed on disk is asked about as such, and `y` or `.` then saves over it, if it is still the file that save found; `!` never does, and asks about it by itself. With `C-u`, save all without asking, as `!` does. In the end the echo area says how many files were saved and how many are left. Unlike `save-buffer`, this does not have the language server format a file, and does not reindent, whatever `[save] format` and `[save] indent` say; whitespace cleanup and the final newline are as in every save. A buffer with no file, a read-only one and one that is being saved are not asked about.",
    args: ArgSpec::None,
    // Its questions are the person's to answer, and it saves files the agent channel may not.
    reach: Reach::Person,
    run: save_some_buffers,
    state: None,
}];

/// The answers of a question, in the order it shows them.
const ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "save",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "skip",
    },
    KeyAnswer {
        key: '!',
        chip: " ! ",
        verb: "save all left",
    },
    KeyAnswer {
        key: '.',
        chip: " . ",
        verb: "save, stop",
    },
    KeyAnswer {
        key: 'q',
        chip: " q ",
        verb: "stop",
    },
];

/// Begins, or takes the answer to its own question, and asks about the next file.
fn save_some_buffers(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let mut rest = false;
    if ctx.confirmed() {
        let answer = match ctx.key_char() {
            Some('y') => SaveSomeAnswer::Save,
            Some('n') => SaveSomeAnswer::Skip,
            Some('!') => SaveSomeAnswer::Rest,
            Some('.') => SaveSomeAnswer::Last,
            _ => SaveSomeAnswer::Stop,
        };
        rest = answer == SaveSomeAnswer::Rest;
        ctx.editor.save_some_answer(answer);
    } else {
        if ctx.editor.save_some_begin() == 0 {
            ctx.editor.message("(No files need saving)");
            return Ok(());
        }
        if args.raw().is_some() {
            rest = true;
            ctx.editor.save_some_rest();
        }
    }
    ctx.request_redraw();
    let Some(ask) = ctx.editor.save_some_next() else {
        ctx.editor.save_some_say(None);
        return Ok(());
    };
    let question = question(ctx.editor, ask);
    match ctx.editor.ask_keyed(question, NAME, ANSWERS) {
        Ok(prompt) => {
            ctx.editor.save_some_asked(prompt);
            if rest {
                ctx.editor.prompt_says("! leaves this one to you");
            }
            Ok(())
        }
        Err(error) => {
            ctx.editor.save_some_answer(SaveSomeAnswer::Stop);
            ctx.editor.save_some_say(None);
            Err(CommandError::new(error.to_string()))
        }
    }
}

/// What is asked about a file: its place from its project's root, or from home, cut at its
/// start.
fn question(editor: &Editor, ask: SaveSomeAsk) -> String {
    let SaveSomeAsk {
        buffer,
        over,
        at,
        of,
    } = ask;
    let place = editor.buffer(buffer).map_or_else(String::new, |buffer| {
        let path = buffer.path().unwrap_or(std::path::Path::new(""));
        let root = (buffer.project())
            .and_then(|project| editor.project(project))
            .map(|project| project.root());
        let in_project = root.and_then(|root| path.strip_prefix(root).ok());
        super::shown_place(in_project.unwrap_or(path), editor.home(), PLACE_CELLS)
    });
    if over {
        format!("Save over {place}? It changed on disk since it was read. ({at} of {of})")
    } else {
        format!("Save {place}? ({at} of {of})")
    }
}

#[cfg(test)]
mod tests {
    use oso_core::frame::CellRect;
    use oso_core::minibuffer::{Kind, layout};

    use super::*;

    #[test]
    fn the_keys_say_what_they_do_where_a_prompt_has_its_full_width() {
        let kind = Kind::Keyed {
            command: NAME,
            answers: ANSWERS,
        };
        let label = format!("Save src/app.rs? (1 of 3) ({})", kind.keys_said());
        for columns in [30, 59, 72, 120] {
            let area = CellRect {
                row: 0,
                column: 0,
                rows: 24,
                columns,
            };
            let placed = layout(area, &label, kind, None);
            // The keys stay whole in a narrow window, and lose what they do.
            assert!(placed.keys.iter().all(|key| key.columns == 3), "{columns}");
            let says = placed.verbs.iter().all(|verb| verb.columns > 0);
            assert_eq!(says, columns >= 72, "{columns}");
        }
    }
}
