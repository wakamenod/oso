//! The commands that end a program's wait for a file (ADR 0394): done with it, or given up; and the
//! question that `C-x k` asks there.
//!
//! Must not depend on: winit, the terminals, or the program: a command asks the host through
//! `Editor::request_terminal`.
//!
//! - Each is `Person`: an agent neither answers for the person nor lets a program go on, as a line of
//!   a rebase's list can run a command.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::TerminalRequest;
use oso_core::minibuffer::{Third, cut_to};

/// The commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "waited-file-done",
        doc: "Save this file and tell the program that waits for it that you are done.\n\nA program in one of oso's terminals, such as `git commit`, asked oso to edit the file and waits. With several files, the next one shows. If the save does not go through, the program is told nothing and waits on. The file is saved as you typed it, with a final newline and nothing else that `[save]` names.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: done,
        state: None,
    },
    Command {
        name: "waited-file-give-up",
        doc: "Give up the file that a program waits for, and tell the program so.\n\nThe file stays as it was last saved. `git` then makes no commit, and stops a rebase where it is. A commit's message is kept for `M-p`; other unsaved text is asked about first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: give_up,
        state: None,
    },
];

/// The cells of a file's name in a question.
const NAME_CELLS: usize = 40;

/// The buffer a command is for: the one `C-x k`'s question was asked of, or the selected one.
fn asked_of(ctx: &Ctx<'_>) -> Result<BufferId, CommandError> {
    let id = (ctx.confirmed().then(|| ctx.editor.kill_asked()).flatten())
        .unwrap_or_else(|| ctx.editor.window().buffer());
    let waited = (ctx.editor.buffer(id)).is_some_and(|buffer| buffer.waited_by().is_some());
    waited
        .then_some(id)
        .ok_or_else(|| CommandError::new("No program waits for this file"))
}

fn done(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = asked_of(ctx)?;
    (ctx.editor).request_terminal(TerminalRequest::WaitedDone { buffer });
    Ok(())
}

fn give_up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = asked_of(ctx)?;
    let shown = ctx.editor.buffer(buffer);
    let lost = shown.is_some_and(|shown| {
        shown.is_modified() && !shown.path().is_some_and(crate::vcs::commit::is_message)
    });
    if lost && !ctx.confirmed() {
        let name = shown.map_or("", |shown| shown.name());
        let (name, cut) = cut_to(name, NAME_CELLS);
        let question = format!("Give up {name}{cut} and its unsaved changes?");
        let verbs = ["give up", "go on"];
        return super::session::ask(ctx, question, "waited-file-give-up", verbs);
    }
    (ctx.editor).request_terminal(TerminalRequest::WaitedGivenUp { buffer });
    Ok(())
}

/// The question of `C-x k` on the file called `name` (ADR 0394): `n` changes nothing there, as in
/// its other questions.
pub(super) fn ask_at_kill(ctx: &mut Ctx<'_>, id: BufferId, name: &str) -> Result<(), CommandError> {
    let terminal = (ctx.editor.buffer(id))
        .and_then(|buffer| buffer.waited_by())
        .unwrap_or_default()
        .to_owned();
    let (name, cut) = cut_to(name, NAME_CELLS);
    let third = Third {
        command: "waited-file-give-up",
        verb: "give up",
    };
    let question = format!("{terminal} waits for {name}{cut}: done?");
    ctx.editor
        .ask_with_third(question, "waited-file-done", ["done", "go on"], third)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

/// What an exit or a restart, which end the waits, says of the files that programs wait for, if any.
pub(super) fn lost_at_exit(editor: &oso_core::editor::Editor) -> Option<String> {
    let waits = (editor.buffers())
        .filter(|(_, buffer)| buffer.waited_by().is_some())
        .count();
    let named = waited_files(editor)?;
    let who = if waits == 1 {
        "a program waits"
    } else {
        "programs wait"
    };
    Some(format!("{who} for {named}"))
}

/// The files that programs wait for, the first by its name, if any.
pub(crate) fn waited_files(editor: &oso_core::editor::Editor) -> Option<String> {
    let mut names = (editor.buffers())
        .filter(|(_, buffer)| buffer.waited_by().is_some())
        .map(|(_, buffer)| buffer.name());
    let first = names.next()?;
    Some(match names.count() {
        0 => first.to_owned(),
        more => format!("{first} and {more} more"),
    })
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, BufferId, Replacement};
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{Editor, KillRefused, TerminalRequest};
    use oso_core::load::decode_all;
    use oso_core::minibuffer::Outcome;

    use crate::commands::tests::run;

    /// An editor showing the file `path`, which a program waits for, with unsaved text if `edited`.
    fn waited(path: &str, edited: bool) -> (Editor, BufferId) {
        let mut buffer = Buffer::visiting(path.into());
        buffer.apply_load(decode_all(b"text\n", Default::default()));
        buffer.set_waited_by(Some("*terminal*".into()));
        let mut editor = Editor::with_buffer(buffer);
        let id = editor.window().buffer();
        if edited {
            let typed = Replacement {
                range: 0..0,
                text: "x",
            };
            editor.apply_edits(id, &[typed]).unwrap();
        }
        (editor, id)
    }

    fn question(editor: &Editor) -> String {
        (editor.prompt()).map_or_else(String::new, |prompt| prompt.label().to_owned())
    }

    /// Gives the question `answer` and runs the command it names, confirmed as the dispatcher runs it.
    fn answers(editor: &mut Editor, answer: &str) {
        run(editor, answer, Args::NONE).0.unwrap();
        let Some(Outcome::Run(name)) = editor.take_prompt_outcome() else {
            return;
        };
        let registry = crate::commands::registry();
        let confirmed = Invocation {
            confirmed: true,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, confirmed);
        registry
            .execute(registry.lookup(name).unwrap(), &mut ctx, Args::NONE)
            .unwrap();
    }

    #[test]
    fn the_two_keys_ask_the_host_and_only_where_a_program_waits() {
        let (mut editor, buffer) = waited("/p/list", false);
        run(&mut editor, "waited-file-done", Args::NONE).0.unwrap();
        run(&mut editor, "waited-file-give-up", Args::NONE)
            .0
            .unwrap();
        let both = [
            TerminalRequest::WaitedDone { buffer },
            TerminalRequest::WaitedGivenUp { buffer },
        ];
        assert_eq!(editor.take_terminal_requests(), both);
        editor.buffer_mut(buffer).unwrap().set_waited_by(None);
        for command in ["waited-file-done", "waited-file-give-up"] {
            assert!(run(&mut editor, command, Args::NONE).0.is_err());
        }
        assert!(editor.take_terminal_requests().is_empty());
    }

    #[test]
    fn giving_up_asks_about_unsaved_text_but_not_a_commits_message() {
        let (mut editor, buffer) = waited("/p/.git/COMMIT_EDITMSG", true);
        run(&mut editor, "waited-file-give-up", Args::NONE)
            .0
            .unwrap();
        let given_up = [TerminalRequest::WaitedGivenUp { buffer }];
        assert_eq!(editor.take_terminal_requests(), given_up);

        let (mut editor, buffer) = waited("/p/table", true);
        run(&mut editor, "waited-file-give-up", Args::NONE)
            .0
            .unwrap();
        assert!(question(&editor).contains("its unsaved changes"));
        assert!(editor.take_terminal_requests().is_empty());
        answers(&mut editor, "answer-yes");
        let given_up = [TerminalRequest::WaitedGivenUp { buffer }];
        assert_eq!(editor.take_terminal_requests(), given_up);
    }

    /// `y` done, `w` give up, and `n` changes nothing (the author, 2027-01-02).
    #[test]
    fn a_kill_asks_what_it_means() {
        for answer in ["answer-yes", "answer-third", "answer-no"] {
            let (mut editor, buffer) = waited("/p/.git/COMMIT_EDITMSG", true);
            assert_eq!(
                editor.kill_by_person(buffer, false),
                Err(KillRefused::Waited)
            );
            super::ask_at_kill(&mut Ctx::new(&mut editor), buffer, "COMMIT_EDITMSG").unwrap();
            let asked = question(&editor);
            assert!(
                asked.contains("*terminal* waits for COMMIT_EDITMSG: done?"),
                "{asked}"
            );
            answers(&mut editor, answer);
            let asked = editor.take_terminal_requests();
            match answer {
                "answer-yes" => assert_eq!(asked, [TerminalRequest::WaitedDone { buffer }]),
                "answer-third" => assert_eq!(asked, [TerminalRequest::WaitedGivenUp { buffer }]),
                _ => assert!(asked.is_empty()),
            }
            assert!(
                editor.buffer(buffer).is_some(),
                "the host ends the wait first"
            );
        }
    }

    #[test]
    fn an_exit_names_what_is_waited_for() {
        let (mut editor, buffer) = waited("/p/list", false);
        let said = super::lost_at_exit(&editor);
        assert_eq!(said.as_deref(), Some("a program waits for list"));
        editor.buffer_mut(buffer).unwrap().set_waited_by(None);
        assert_eq!(super::lost_at_exit(&editor), None);
    }
}
