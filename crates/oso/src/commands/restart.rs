//! Moving this instance to the binary installed in its place, with its terminals, sessions and
//! unsaved text (ADR 0133). The command only asks: the host checks the binary, starts it and
//! hands everything over, and says in the echo area if it stays.
//!
//! Must not depend on: processes, sockets or `bindings`; a command asks the host through the
//! editor.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, TerminalRequest};

/// The restart's command.
pub const COMMANDS: &[Command] = &[Command {
    name: "oso-restart",
    doc: "Move to the oso installed in this one's place, keeping terminals, sessions and unsaved text.\n\nStarts the binary this instance came from, once it is owned by you or root and no one else can change it or a directory above it, and hands it the buffers, the windows, the kill ring, the histories and every running terminal and session. Then this instance exits. If the new one does not start or take over, everything stays here and the terminals read again. A full-screen program's other screen is redrawn by it. A native session's `claude` goes on in the new oso, with its turn, its questions to you and its background work; off Unix, or if the new oso cannot take it over or attach its host, it ends and resumes there; one on opencode always ends and resumes there, once neither it nor a subagent of its has a turn. While git commits or a shell command or a Flutter app runs, a program is debugged or one waits for a file to be edited, it asks first, as that work ends with this instance, and so does a native session's background work where the sessions end; a terminal's session keeps its work. Background work that starts while it waits, in a session you were not asked about, stops the restart, and the echo area says where. While a native session is starting, being interrupted or switched, or waits for an answer to a request oso sent it or to a side question, or while git or a file operation runs, it waits until nothing has for 2 seconds, while what is queued goes as it would, and the echo area names what it waits for; where the sessions end, it waits for their turns and their questions to you too. `C-g` where oso has the keys, `C-x C-c` or `quit-when-idle` cancels the wait.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: restart,
    state: None,
}];

fn restart(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if !ctx.confirmed()
        && let Some(question) = question(ctx.editor, carries())
    {
        super::session::ask(ctx, question, "oso-restart", ["restart", "stay"])?;
        ctx.editor.request_terminal(TerminalRequest::RestartAsks);
        return Ok(());
    }
    ctx.editor.request_terminal(TerminalRequest::Restart);
    ctx.request_redraw();
    Ok(())
}

/// Whether this build carries native sessions running, keeping their background work (ADR 0281).
fn carries() -> bool {
    crate::carry::native_carried::native_pipes().is_some()
}

/// The native sessions whose background work `oso-restart` would end, as far as is known: those
/// whose host the new oso's last look could not attach (ADR 0312, "The hosts looked at before a
/// restart, as amended"), or every one where this build carries none running.
pub(crate) fn background_ended(editor: &Editor) -> Vec<BufferId> {
    ended(editor, carries())
}

/// [`background_ended`], for a build that `carries` native sessions running, or not.
fn ended(editor: &Editor, carries: bool) -> Vec<BufferId> {
    let unattachable: Vec<BufferId> = editor.unattachable_sessions().collect();
    (editor.background_sessions())
        .filter(|id| !carries || unattachable.contains(id))
        .collect()
}

/// What the restart asks first, if anything: git's runs end with this instance, as with
/// `C-x C-c`, which asks first (ADR 0127, Q7), and so do shell commands, whose pipes have no
/// screen to carry (ADR 0261), a Flutter app's (ADR 0343), a program under the debugger (ADR 0371),
/// and a native session's background work where the restart ends its process (ADR 0165, part 4b). A terminal's session is carried, its work running on, as a
/// native session's is where this build `carries` it (ADR 0281) and the new oso can attach its
/// host, if it has one (ADR 0312).
fn question(editor: &Editor, carries: bool) -> Option<String> {
    let runs: Vec<_> = editor.git_runs().collect();
    let background = ended(editor, carries);
    let shells: Vec<_> = editor.shell_runs().collect();
    let apps: Vec<_> = editor.flutter_runs().collect();
    let debugged: Vec<_> = editor.debug_sessions().collect();
    let names = |ids: &[_]| super::session::names(editor, ids);
    let mut what = Vec::new();
    if !runs.is_empty() {
        what.push(format!("git runs in {}", names(&runs)));
    }
    if !shells.is_empty() {
        let shells = super::session::running(editor, &shells);
        what.push(format!("a shell command runs in {shells}"));
    }
    if !apps.is_empty() {
        what.push(format!("a Flutter app runs in {}", names(&apps)));
    }
    if !debugged.is_empty() {
        what.push(format!("a program is debugged in {}", names(&debugged)));
    }
    if !background.is_empty() {
        let named = names(&background);
        let it = if background.len() == 1 { "it" } else { "them" };
        what.push(if carries {
            format!("background work in {named} ends, as the new oso cannot attach {it}")
        } else if what.is_empty() {
            format!("background work runs in {named}")
        } else {
            format!("background work in {named}")
        });
    }
    what.extend(super::waited::lost_at_exit(editor));
    what.extend(outputs_held(editor));
    (!what.is_empty()).then(|| format!("{}; restart anyway?", what.join(", and ")))
}

/// What is said of the output of a session's shell commands that a restart does not carry, as it may hold a
/// secret (ADR 0374): how many and where, never the command. An agent's restart that asks says it too.
pub(crate) fn outputs_held(editor: &Editor) -> Option<String> {
    let (sessions, counts): (Vec<BufferId>, Vec<usize>) = editor.sessions_outputs_held().unzip();
    let named = super::session::names(editor, &sessions);
    match counts.iter().sum() {
        0 => None,
        1 => Some(format!(
            "1 output that may hold a secret in {named} is not kept"
        )),
        n => Some(format!(
            "{n} outputs that may hold a secret in {named} are not kept"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{TerminalRequest, ended, question};
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;

    #[test]
    fn a_restart_while_a_flutter_app_runs_asks_first() {
        let mut editor = editor("text");
        let log = editor.add_flutter_log("*flutter: app*");
        editor.set_flutter_running(log, true);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("a Flutter app runs in *flutter: app*; restart anyway?")
        );
    }

    #[test]
    fn a_restart_says_how_many_outputs_it_does_not_keep() {
        let mut editor = editor("text");
        let first = editor.add_native_session_buffer("*claude: a*");
        let second = editor.add_native_session_buffer("*claude: b*");
        assert_eq!(question(&editor, true), None);
        editor.set_session_outputs_held(second, 1);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("1 output that may hold a secret in *claude: b* is not kept; restart anyway?")
        );
        editor.set_session_outputs_held(first, 2);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some(
                "3 outputs that may hold a secret in *claude: a*, *claude: b* are not kept; restart anyway?"
            )
        );
    }

    #[test]
    fn a_restart_while_a_program_is_debugged_asks_first() {
        let mut editor = editor("text");
        let output = editor.add_debug_output(std::path::Path::new("/p/shop"));
        editor.set_debugging(output, true);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("a program is debugged in *debug output: shop*; restart anyway?")
        );
        editor.set_debugging(output, false);
        assert_eq!(question(&editor, true), None);
    }

    #[test]
    fn a_restart_while_a_program_waits_for_a_file_asks_first() {
        let mut editor = editor("text");
        let id = editor.window().buffer();
        let wait = Some("*terminal*".to_owned());
        editor.buffer_mut(id).unwrap().set_waited_by(wait);
        let name = editor.buffer(id).unwrap().name().to_owned();
        assert_eq!(
            question(&editor, true),
            Some(format!("a program waits for {name}; restart anyway?"))
        );
    }

    #[test]
    fn a_restart_while_git_runs_asks_first() {
        let mut editor = editor("text");
        let log = editor.add_internal_buffer("*git log: p*", oso_core::buffer::Mode::GitLog);
        editor.set_git_running(log, true);
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        // The host is told that it asks, and not yet to restart.
        assert_eq!(
            editor.take_terminal_requests(),
            [TerminalRequest::RestartAsks]
        );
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
            question(&editor, false).as_deref(),
            Some("background work runs in *claude: a*, *claude: b*; restart anyway?")
        );
        // A build that carries native sessions running keeps their work.
        assert_eq!(question(&editor, true), None);
        // But that of one whose host the new oso's last look could not attach.
        editor.set_session_unattachable(first, true);
        assert_eq!(ended(&editor, true), [first]);
        assert_eq!(ended(&editor, false), [first, second]);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some(
                "background work in *claude: a* ends, as the new oso cannot attach it; restart \
                 anyway?"
            )
        );
        // With no work, nothing is asked: the session ends and resumes.
        editor.set_session_background(first, false);
        assert_eq!(question(&editor, true), None);
        // With git running too, one question.
        let mut editor = crate::commands::tests::editor("text");
        let native = editor.add_native_session_buffer("*claude: a*");
        editor.set_running(native, true);
        editor.set_session_background(native, true);
        let log = editor.add_internal_buffer("*git log: p*", oso_core::buffer::Mode::GitLog);
        editor.set_git_running(log, true);
        assert_eq!(
            question(&editor, false).as_deref(),
            Some("git runs in *git log: p*, and background work in *claude: a*; restart anyway?")
        );
        assert_eq!(
            question(&editor, true).as_deref(),
            Some("git runs in *git log: p*; restart anyway?")
        );
        editor.set_session_unattachable(native, true);
        assert_eq!(
            question(&editor, true).as_deref(),
            Some(
                "git runs in *git log: p*, and background work in *claude: a* ends, as the new \
                 oso cannot attach it; restart anyway?"
            )
        );
    }

    /// Past three sessions, the question counts the rest rather than leave them out.
    #[test]
    fn every_session_whose_work_ends_is_named_or_counted() {
        let mut editor = editor("text");
        for n in 0..5 {
            let id = editor.add_native_session_buffer(format!("*claude: {n}*"));
            editor.set_running(id, true);
            editor.set_session_background(id, true);
            editor.set_session_unattachable(id, true);
        }
        assert_eq!(
            question(&editor, true).as_deref(),
            Some(
                "background work in *claude: 0*, *claude: 1*, *claude: 2* and 2 more ends, as \
                 the new oso cannot attach them; restart anyway?"
            )
        );
    }

    #[test]
    fn it_asks_the_host_once() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(editor.take_terminal_requests(), [TerminalRequest::Restart]);
    }
}
