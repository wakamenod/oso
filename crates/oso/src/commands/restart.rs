//! Moving this instance to the binary installed in its place, with its terminals, sessions and
//! unsaved text (ADR 0133). The command only asks: the host checks the binary, starts it and
//! hands everything over, and says in the echo area if it stays.
//!
//! Must not depend on: processes, sockets or `bindings`; a command asks the host through the
//! editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The restart's command.
pub const COMMANDS: &[Command] = &[Command {
    name: "oso-restart",
    doc: "Move to the oso installed in this one's place, keeping terminals, sessions and unsaved text.\n\nStarts the binary this instance came from, once it is owned by you or root and no one else can change it or a directory above it, and hands it the buffers, the windows, the kill ring, the histories and every running terminal and session. Then this instance exits. If the new one does not start or take over, everything stays here and the terminals read again. A full-screen program's other screen is redrawn by it. A native session's `claude` goes on in the new oso, with its turn, its questions to you and its background work; off Unix, or if the new oso cannot take it over, it ends and resumes there. While git commits or a shell command runs, it asks first, as that work ends with this instance, and so does a native session's background work where the sessions end; a terminal's session keeps its work. Background work that starts while it waits, in a session you were not asked about, stops the restart, and the echo area says where. While a native session is starting, being interrupted or switched, or waits for an answer to a request oso sent it or to a side question, or while git or a file operation runs, it waits until nothing has for 2 seconds, while what is queued goes as it would, and the echo area names what it waits for; where the sessions end, it waits for their turns and their questions to you too. `C-g` where oso has the keys, `C-x C-c` or `quit-when-idle` cancels the wait.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: restart,
    state: None,
}];

fn restart(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // A build that carries native sessions running keeps their background work (ADR 0281).
    let ends_background = crate::carry::native_carried::native_pipes().is_none();
    if !ctx.confirmed()
        && let Some(question) = question(ctx.editor, ends_background)
    {
        return super::session::ask(ctx, question, "oso-restart", ["restart", "stay"]);
    }
    ctx.editor
        .request_terminal(oso_core::editor::TerminalRequest::Restart);
    ctx.request_redraw();
    Ok(())
}

/// What the restart asks first, if anything: git's runs end with this instance, as with
/// `C-x C-c`, which asks first (ADR 0127, Q7), and so do shell commands, whose pipes have no
/// screen to carry (ADR 0261), and a native session's background work where the restart
/// `ends_background`, ending its process (ADR 0165, part 4b). A terminal's session is carried,
/// its work running on, as a native session's is where this build carries it (ADR 0281).
fn question(editor: &oso_core::editor::Editor, ends_background: bool) -> Option<String> {
    let runs: Vec<_> = editor.git_runs().collect();
    let background: Vec<_> = match ends_background {
        true => editor.background_sessions().collect(),
        false => Vec::new(),
    };
    let shells: Vec<_> = editor.shell_runs().collect();
    if runs.is_empty() && background.is_empty() && shells.is_empty() {
        return None;
    }
    let names = |ids: &[_]| super::session::names(editor, ids);
    let mut what = Vec::new();
    if !runs.is_empty() {
        what.push(format!("git runs in {}", names(&runs)));
    }
    if !shells.is_empty() {
        what.push(format!("a shell command runs in {}", names(&shells)));
    }
    if !background.is_empty() {
        what.push(if what.is_empty() {
            format!("background work runs in {}", names(&background))
        } else {
            format!("background work in {}", names(&background))
        });
    }
    Some(format!("{}; restart anyway?", what.join(", and ")))
}

#[cfg(test)]
mod tests {
    use super::question;
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;

    #[test]
    fn a_restart_while_git_runs_asks_first() {
        let mut editor = editor("text");
        let log = editor.add_internal_buffer("*git log: p*", oso_core::buffer::Mode::GitLog);
        editor.set_git_running(log, true);
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_terminal_requests().is_empty());
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "git runs in *git log: p*; restart anyway? (y or n)"
        );
    }

    #[test]
    fn a_restart_while_a_native_session_has_background_work_asks_first() {
        let mut editor = editor("text");
        let first = editor.add_native_session_buffer("*claude: a*");
        let second = editor.add_native_session_buffer("*claude: b*");
        // A terminal's session is carried, its work running on.
        let shell = editor.add_terminal_buffer("*terminal*");
        for id in [first, second, shell] {
            editor.set_running(id, true);
            editor.set_session_background(id, true);
        }
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("background work runs in *claude: a*, *claude: b*; restart anyway?")
        );
        // A build that carries native sessions running keeps their work.
        assert_eq!(question(&editor, false), None);
        // With git running too, one question.
        let mut editor = crate::commands::tests::editor("text");
        let native = editor.add_native_session_buffer("*claude: a*");
        editor.set_running(native, true);
        editor.set_session_background(native, true);
        let log = editor.add_internal_buffer("*git log: p*", oso_core::buffer::Mode::GitLog);
        editor.set_git_running(log, true);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("git runs in *git log: p*, and background work in *claude: a*; restart anyway?")
        );
        assert_eq!(
            question(&editor, false).as_deref(),
            Some("git runs in *git log: p*; restart anyway?")
        );
    }

    #[test]
    fn it_asks_the_host_once() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_terminal_requests(),
            [oso_core::editor::TerminalRequest::Restart]
        );
    }
}
