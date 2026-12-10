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
    doc: "Move to the oso installed in this one's place, keeping terminals, sessions and unsaved text.\n\nStarts the binary this instance came from, once it is owned by you or root and no one else can change it or a directory above it, and hands it the buffers, the windows, the kill ring, the histories and every running terminal and session. Then this instance exits. If the new one does not start or take over, everything stays here and the terminals read again. A full-screen program's other screen is redrawn by it. While git commits, or a native session runs background work such as a shell its tools left running, it asks first, as that work ends with this instance; a terminal's session keeps its work. Background work that starts while it waits, in a session you were not asked about, stops the restart, and the echo area says where. While a native session has a turn under way, asks you something, is starting or is being interrupted, or while git or a file operation runs, it waits until nothing has for 2 seconds, while what is queued goes as it would, and the echo area names what it waits for: `C-g` where oso has the keys, `C-x C-c` or `quit-when-idle` cancels the wait.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: restart,
    state: None,
}];

fn restart(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // git's runs end with this instance, as with `C-x C-c`, which asks first (ADR 0127, Q7),
    // and so does a native session's background work, as the restart ends its process (ADR
    // 0165, part 4b). A terminal's session is carried, its work running on.
    let runs: Vec<_> = ctx.editor.git_runs().collect();
    let background: Vec<_> = ctx.editor.background_sessions().collect();
    // A shell command's pipe has no screen to carry: it ends too (ADR 0261).
    let shells: Vec<_> = ctx.editor.shell_runs().collect();
    if !(ctx.confirmed() || runs.is_empty() && background.is_empty() && shells.is_empty()) {
        let names = |ids: &[_]| super::session::names(ctx.editor, ids);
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
        let question = format!("{}; restart anyway?", what.join(", and "));
        return super::session::ask(ctx, question, "oso-restart", ["restart", "stay"]);
    }
    ctx.editor
        .request_terminal(oso_core::editor::TerminalRequest::Restart);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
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
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_terminal_requests().is_empty());
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "background work runs in *claude: a*, *claude: b*; restart anyway? (y or n)"
        );
        // With git running too, one question.
        let mut editor = crate::commands::tests::editor("text");
        let native = editor.add_native_session_buffer("*claude: a*");
        editor.set_running(native, true);
        editor.set_session_background(native, true);
        let log = editor.add_internal_buffer("*git log: p*", oso_core::buffer::Mode::GitLog);
        editor.set_git_running(log, true);
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "git runs in *git log: p*, and background work in *claude: a*; restart anyway? \
             (y or n)"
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
