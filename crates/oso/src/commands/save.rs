//! Saving the buffer (ADR 0013, ADR 0059), and reading it again from its file (ADR 0083).
//!
//! Must not depend on: winit, the GPU, `bindings` or files; the command decides and
//! queues, and the host writes on a thread of its own.

use std::sync::Arc;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::decode::Encoding;
use oso_core::editor::SaveRefused;
use oso_core::minibuffer;

/// The most cells of a file's name a question says.
const NAME_CELLS: usize = 40;

/// The save commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "save-buffer",
        doc: "Save the buffer to its file, if it is modified.\n\nEnsures a final newline first, as an edit of its own. With `[save] trim-whitespace = true` in `config.toml`, that edit also deletes the spaces and tabs at the ends of the lines edited since the file was read or saved, and the blank lines at the end if they were edited; with `\"all\"`, at the ends of every line, and every blank line at the end. Either way, whitespace before a cursor on its line stays. In a mode `[save] format` names, `dart` by default, the buffer's language server formats it first, for at most a second; the file is written whatever comes, and `C-g` writes it at once. With `[save] indent = true`, the save of a buffer not formatted first reindents the lines edited since by the mode's rules, as `TAB` does, in the modes `TAB` reindents in; with `\"all\"`, every line, as `C-x h C-M-\\` does. A line inside a string or a heredoc, a blank line with a cursor on it, and the lines past what one command may reindent keep their indentation. The file is written in the background, and replaced at once and whole. If it has changed on disk since it was read, it is kept and the buffer stays modified, and the next save asks whether to save over it. `y` replaces it only if it is still the file that save found. A second save while one runs is refused.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: save_buffer,
        state: None,
    },
    Command {
        name: "save-buffer-the-agent-opened",
        doc: "Save a buffer the agent channel opened, as the person's `y` to the agent's question does.\n\nRun on its own, it says that the question answers this (ADR 0085).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: save_buffer_the_agent_opened,
        state: None,
    },
    Command {
        name: "revert-buffer",
        doc: "Read the buffer again from its file.\n\nA buffer with unsaved edits asks first, and `y` discards them. The text read goes in as one undo step, so undo brings the edits back. Cursors keep their place around what changed. The file is read in the background.",
        args: ArgSpec::None,
        // It discards edits after a question, which stays the person's.
        reach: Reach::Person,
        run: revert_buffer,
        state: None,
    },
    Command {
        name: "revert-buffer-with-coding-system",
        doc: "Read the buffer again from its file, in another encoding: `utf-8`, `shift_jis` or `euc-jp`.\n\noso finds out from a file's bytes which of them it is in, and this says otherwise where it is wrong; `undecided` lets it find out again. The choice holds until the buffer is killed, for each reading of the file and over a restart of oso. A file in Shift_JIS or EUC-JP is read-only, as oso cannot save it yet. A buffer with unsaved edits is refused.",
        args: ArgSpec::Listed {
            list: ENCODINGS_LIST,
            prompt: "Encoding: ",
            history: "coding-system",
        },
        reach: Reach::Look,
        run: revert_in_encoding,
        state: None,
    },
];

/// The agent channel saves without asking only a buffer the person visited: any other asks
/// the person first, as a question that is the agent's (ADR 0085).
fn save_buffer_the_agent_opened(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "The agent's question about saving answers this",
        ));
    }
    start_save(ctx, false)
}

fn revert_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = ctx.editor.current().1;
    if buffer.path().is_none() || buffer.is_internal() {
        return Err(CommandError::new(
            "Buffer does not seem to be associated with any file",
        ));
    }
    if buffer.loading().is_some() {
        return Err(CommandError::new("The file is still loading"));
    }
    if buffer.is_modified() && !ctx.confirmed() {
        let (name, cut) = minibuffer::cut_to(buffer.name(), NAME_CELLS);
        let question = format!("Discard your edits and reload {name}{cut}?");
        return super::session::ask(ctx, question, "revert-buffer", ["reload", "keep"]);
    }
    ctx.editor.request_revert();
    Ok(())
}

/// The list `revert-buffer-with-coding-system` completes over, which the host gives the editor once.
pub const ENCODINGS_LIST: &str = "encodings";

/// The answer that lets oso find out.
const UNDECIDED: &str = "undecided";

/// The rows of [`ENCODINGS_LIST`].
pub fn encoding_rows() -> Arc<[Candidate]> {
    let encodings = Encoding::ALL.into_iter().map(|encoding| {
        let note = match encoding {
            Encoding::Utf8 => "",
            Encoding::ShiftJis => "As Windows writes it",
            Encoding::EucJp => "Old Unix files",
        };
        Candidate::new(encoding.name().to_lowercase(), "", note)
    });
    let found_out = Candidate::new(UNDECIDED, "", "What the file's bytes say");
    encodings.chain([found_out]).collect()
}

fn revert_in_encoding(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = ctx.answer().unwrap_or_default();
    let encoding = Encoding::named(name);
    if encoding.is_none() && !name.eq_ignore_ascii_case(UNDECIDED) {
        return Err(CommandError::new("No such coding system"));
    }
    let buffer = ctx.editor.current().1;
    let why_not = if buffer.path().is_none() || buffer.is_internal() {
        Some("Buffer does not seem to be associated with any file")
    } else if buffer.loading().is_some() {
        Some("The file is still loading")
    } else if buffer.is_modified() {
        Some("The buffer has unsaved edits: save it, or drop them with revert-buffer")
    } else {
        None
    };
    if let Some(why_not) = why_not {
        return Err(CommandError::new(why_not));
    }
    let id = ctx.editor.window().buffer();
    if let Some(buffer) = ctx.editor.buffer_mut(id) {
        buffer.choose_encoding(encoding);
    }
    ctx.editor.request_revert();
    Ok(())
}

fn save_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::results::not_an_edited_list(ctx)?;
    let buffer = ctx.editor.current().1;
    if ctx.editor.runs_for_agent() && buffer.opened_by_agent() && !ctx.confirmed() {
        // Where the save writes, which a link may have put far from the name: the end of it
        // shows, home as `~`.
        let place = buffer
            .baseline()
            .map(|baseline| baseline.location.clone())
            .or_else(|| buffer.path().map(std::path::Path::to_path_buf))
            .unwrap_or_default();
        let question = format!(
            "Save {}, which the agent opened?",
            super::shown_place(&place, ctx.editor.home(), PLACE_CELLS)
        );
        return super::session::ask(
            ctx,
            question,
            "save-buffer-the-agent-opened",
            ["save", "keep"],
        );
    }
    let confirmed = ctx.confirmed();
    start_save(ctx, confirmed)
}

/// The cells of a place the agent's save question shows: its end, which names the file.
const PLACE_CELLS: usize = 48;

/// Starts saving the selected buffer, over a file changed on disk if `over`.
fn start_save(ctx: &mut Ctx<'_>, over: bool) -> Result<(), CommandError> {
    let started = if over {
        ctx.editor.start_save_over()
    } else {
        ctx.editor.start_save()
    };
    match started {
        Ok(edited) => {
            if edited {
                ctx.request_redraw();
            }
            Ok(())
        }
        // Not a failure: there is just nothing to do, as in Emacs.
        Err(SaveRefused::Unmodified) => {
            ctx.editor.message(SaveRefused::Unmodified.to_string());
            Ok(())
        }
        Err(SaveRefused::ChangedOnDisk) => {
            // The name comes from a file, so it is cut to 40 cells. It follows the question's
            // opening, which a float too small for the whole label keeps first with as much of
            // the name as its row holds.
            let (name, cut) = minibuffer::cut_to(ctx.editor.current().1.name(), NAME_CELLS);
            let question = format!("Save over {name}{cut}? It changed on disk since it was read.");
            super::session::ask(ctx, question, "save-buffer", ["save over", "keep"])
        }
        Err(refused) => Err(CommandError::failed(refused.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor, run};
    use super::*;
    use oso_core::buffer::{Buffer, Replacement};
    use oso_core::command::{ExecuteError, Invocation};
    use oso_core::display_map::TabWidth;
    use oso_core::editor::Editor;
    use oso_core::load::decode_all;

    /// Reads the file again as `name` says.
    fn read_as(editor: &mut Editor, name: &str) -> Result<(), String> {
        let registry = super::super::registry();
        let id = registry.lookup("revert-buffer-with-coding-system").unwrap();
        let invocation = Invocation {
            answer: Some(name),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        let ran = registry.execute(id, &mut ctx, Args::NONE);
        ran.map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
    }

    /// A choice is kept for the file's next readings, until `undecided` takes it back.
    #[test]
    fn a_chosen_encoding_is_what_the_file_is_read_again_as() {
        let mut editor = editor("text");
        let no_file = "Buffer does not seem to be associated with any file";
        assert_eq!(read_as(&mut editor, "euc-jp"), Err(no_file.to_owned()));
        let mut file = Buffer::visiting("a.txt".into());
        file.apply_load(decode_all(b"text", TabWidth::default()));
        let file = editor.add_buffer(file);
        editor.show(file);
        let chosen = |editor: &Editor| editor.buffer(file).unwrap().chosen_encoding();
        for row in encoding_rows().iter() {
            assert_eq!(read_as(&mut editor, row.text()), Ok(()));
            assert_eq!(chosen(&editor), Encoding::named(row.text()));
            assert_eq!(editor.take_revert_requests().len(), 1);
        }
        assert_eq!(read_as(&mut editor, "Shift_JIS"), Ok(()));
        assert_eq!(
            read_as(&mut editor, "latin-1"),
            Err("No such coding system".to_owned())
        );
        let edit = Replacement {
            range: 0..0,
            text: "x",
        };
        editor.apply_edits(file, &[edit]).unwrap();
        assert!(
            read_as(&mut editor, "utf-8")
                .unwrap_err()
                .starts_with("The buffer has unsaved edits")
        );
        assert_eq!(chosen(&editor), Some(Encoding::ShiftJis));
    }

    #[test]
    fn the_agent_saves_a_buffer_it_opened_only_once_the_person_agrees() {
        let mut editor = editor("text");
        let (window, _) = editor.current_mut();
        let id = window.buffer();
        editor.buffer_mut(id).unwrap().mark_opened_by_agent();
        editor
            .for_agent(|editor| run(editor, "save-buffer", Args::NONE).0)
            .unwrap();
        // It waits for the person (ADR 0315).
        assert!(editor.prompt().is_none());
        let prompt = &editor.waiting_prompts()[0];
        assert!(prompt.from_agent());
        assert!(
            prompt.label().contains("which the agent opened?"),
            "{}",
            prompt.label()
        );
        let asked = prompt.id();
        assert!(editor.withdraw_agent_question(asked));
        // The person's own save of it asks nothing.
        let _ = run(&mut editor, "save-buffer", Args::NONE);
        assert!(editor.prompt().is_none());
        // Nor does the agent's save of a buffer the person visited.
        let mut visited = super::super::tests::editor("text");
        let _ = visited.for_agent(|editor| run(editor, "save-buffer", Args::NONE));
        assert!(visited.prompt().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn the_place_shows_its_end_and_home_as_a_tilde() {
        use super::super::shown_place;
        let home = std::path::Path::new("/home/me");
        let shown = shown_place(&home.join("notes.md"), Some(home), super::PLACE_CELLS);
        assert_eq!(shown, "~/notes.md");
        let long = std::path::PathBuf::from(format!("/{}/settings.json", "d".repeat(80)));
        let shown = shown_place(&long, Some(home), super::PLACE_CELLS);
        assert!(
            shown.starts_with('…') && shown.ends_with("settings.json"),
            "{shown}"
        );
    }

    #[test]
    fn the_answer_alone_runs_nothing() {
        let mut editor = editor("text");
        assert!(
            run(&mut editor, "save-buffer-the-agent-opened", Args::NONE)
                .0
                .is_err()
        );
    }
}
