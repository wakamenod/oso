//! Turning the agent channel on and off, letting a connection in, allowing what an agent's
//! session tool asks, and whether agents' session starts and restarts ask (ADR 0085, ADR 0121,
//! ADR 0135, ADR 0230). Each is `Person`: only someone at the keyboard decides who may drive the
//! editor, and what an agent may start.
//!
//! Must not depend on: the channel's socket or threads, or `bindings`; a command asks the
//! host through the editor, and the host starts or stops the channel.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The agent channel's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "agent-channel-start",
        doc: "Let an agent, such as Claude Code through `oso mcp`, drive this editor.\n\nTurns the agent channel on for this session. Each agent that connects asks you first, and the modeline shows `Agent` while it is on. An agent runs registered commands only, never one that needs you at the keyboard, and nothing while a buffer that may hold secrets is shown. `*Agent*` lists what it asked.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: start,
        state: None,
    },
    Command {
        name: "agent-channel-stop",
        doc: "Turn the agent channel off, and close the agents' connections.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: stop,
        state: None,
    },
    Command {
        name: "agent-channel-allow",
        doc: "Let in the agent whose connection waits, allow what an agent's session tool asks, or let agents read your pages on the sites `[browser] agent_read_sites` lists, as `y` to its question does.\n\nRun on its own, it says that the question answers this.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: allow,
        state: None,
    },
    Command {
        name: "agent-question-details",
        doc: "Show what the agent's open question would run, as `?` in it does: the session that asks, and the whole brief it would start a session with.\n\nThe question stays open; answer it with `y` or `n`. `*Agent request*` is read-only, and no agent reads it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: question_details,
        state: None,
    },
    Command {
        name: "request-go",
        doc: "Go to what an agent asks you, as `⚠ Agent asks · C-c C-j` says: its question opens, and takes `y` or `n`.\n\nAn agent's question never opens by itself, and `C-g` puts it off: it waits until you come back to it. In a native session's transcript or composer, `C-c C-j` goes to that session's own request first; in a terminal in semi-char mode, it goes here while a question waits.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: request_go,
        state: None,
    },
    Command {
        name: "agent-starts-ask",
        doc: "Make every session an agent starts ask you first, until oso restarts.\n\nWith `[sessions] agents_start_without_asking` in `config.toml`, a session you started may start sessions, and stop an idle one to archive it, without asking; this takes that back for now. `agent-starts-allow` gives it again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: agent_starts_ask,
        state: None,
    },
    Command {
        name: "agent-starts-allow",
        doc: "Let sessions you started start sessions without asking again, as `config.toml` says, after `agent-starts-ask`.\n\nThe same goes for an agent's archive that stops an idle session. It changes nothing unless `[sessions] agents_start_without_asking` was set when oso started.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: agent_starts_allow,
        state: None,
    },
    Command {
        name: "agent-restarts-ask",
        doc: "Make every agent's restart of oso ask you first, from now on, across restarts.\n\nWith `[sessions] agents_restart_without_asking` in `config.toml`, a session you started may restart oso into a newly installed build without asking; this takes that back until `agent-restarts-allow`, and the restarts in between keep it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: agent_restarts_ask,
        state: None,
    },
    Command {
        name: "agent-restarts-allow",
        doc: "Let sessions you started restart oso without asking again, as `config.toml` says, after `agent-restarts-ask`.\n\nIt changes nothing unless `[sessions] agents_restart_without_asking` was set when oso started.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: agent_restarts_allow,
        state: None,
    },
];

fn agent_starts_ask(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    agent_starts(ctx, false)
}

fn agent_starts_allow(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    agent_starts(ctx, true)
}

fn agent_starts(ctx: &mut Ctx<'_>, allow: bool) -> Result<(), CommandError> {
    ctx.editor
        .request_session(oso_core::editor::SessionRequest::AgentStarts(allow));
    ctx.request_redraw();
    Ok(())
}

fn agent_restarts_ask(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    agent_restarts(ctx, false)
}

fn agent_restarts_allow(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    agent_restarts(ctx, true)
}

fn agent_restarts(ctx: &mut Ctx<'_>, allow: bool) -> Result<(), CommandError> {
    ctx.editor
        .request_session(oso_core::editor::SessionRequest::AgentRestarts(allow));
    ctx.request_redraw();
    Ok(())
}

fn question_details(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx
        .editor
        .prompt()
        .is_some_and(oso_core::minibuffer::Prompt::from_agent)
    {
        return Err(CommandError::new("No question of an agent's is open"));
    }
    ctx.editor
        .request_session(oso_core::editor::SessionRequest::QuestionDetails);
    ctx.request_redraw();
    Ok(())
}

pub(super) fn request_go(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    match ctx.editor.open_waiting_prompt() {
        Ok(_) => {
            ctx.request_redraw();
            Ok(())
        }
        Err(oso_core::minibuffer::PromptError::TooDeep) => Err(CommandError::new(
            "Too many prompts are open: close one first",
        )),
        // A request beneath an open prompt may wait, which only its own keys go to.
        Err(_) => {
            super::not_in_prompt(ctx).and_then(|()| Err(CommandError::new("Nothing waits for you")))
        }
    }
}

fn start(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_agent_channel(true);
    ctx.request_redraw();
    Ok(())
}

fn stop(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_agent_channel(false);
    ctx.request_redraw();
    Ok(())
}

fn allow(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "An agent's connection asks you when it comes",
        ));
    }
    ctx.editor.allow_agent();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::SessionRequest;
    use oso_core::minibuffer::Kind;

    #[test]
    fn start_and_stop_ask_the_host() {
        let mut editor = editor("");
        assert_eq!(
            run(&mut editor, "agent-channel-start", Args::NONE).0,
            Ok(())
        );
        assert_eq!(editor.take_agent_channel_request(), Some(true));
        assert_eq!(run(&mut editor, "agent-channel-stop", Args::NONE).0, Ok(()));
        assert_eq!(editor.take_agent_channel_request(), Some(false));
    }

    #[test]
    fn question_details_need_an_agents_question_open() {
        let mut editor = editor("");
        let (result, _) = run(&mut editor, "agent-question-details", Args::NONE);
        assert!(result.is_err(), "no question is open");
        assert!(editor.take_session_requests().is_empty());
        editor
            .ask_for_agent(
                "let session \"a\" start a session?",
                "agent-channel-allow",
                ["allow", "refuse"],
            )
            .unwrap();
        // It waits for the person until they go to it (ADR 0315).
        assert!(
            run(&mut editor, "agent-question-details", Args::NONE)
                .0
                .is_err()
        );
        assert_eq!(run(&mut editor, "request-go", Args::NONE).0, Ok(()));
        assert_eq!(
            run(&mut editor, "agent-question-details", Args::NONE).0,
            Ok(())
        );
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::QuestionDetails]
        );
        assert!(editor.prompt().is_some(), "the question stays open");
    }

    #[test]
    fn request_go_opens_the_agents_question_that_waits() {
        let mut editor = editor("");
        let (result, _) = run(&mut editor, "request-go", Args::NONE);
        assert!(result.is_err(), "nothing waits");
        editor
            .for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer"))
            .unwrap();
        assert!(editor.prompt().is_none());
        assert_eq!(run(&mut editor, "request-go", Args::NONE).0, Ok(()));
        assert!(editor.prompt().is_some_and(|prompt| prompt.from_agent()));
        assert!(editor.waiting_prompts().is_empty());
        // `C-g` puts it off, and it comes back.
        editor.quit();
        assert_eq!(editor.waiting_prompts().len(), 1);
        assert_eq!(run(&mut editor, "request-go", Args::NONE).0, Ok(()));
        assert!(editor.prompt().is_some());
    }

    #[test]
    fn request_go_says_nothing_waits_only_with_no_prompt_open() {
        let mut editor = editor("");
        let said = |editor: &mut oso_core::editor::Editor| run(editor, "request-go", Args::NONE).0;
        let nothing = Err("Nothing waits for you".to_owned());
        assert_eq!(said(&mut editor), nothing);
        // What waits in the buffer beneath has keys of its own, which the prompt's stand in for.
        (editor.open_prompt("Deny with a note: ", Kind::Text { history: None })).unwrap();
        assert_eq!(said(&mut editor), Err("Not in the minibuffer".to_owned()));
        // An agent's question that waits still opens over it.
        (editor.for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer"))).unwrap();
        assert_eq!(said(&mut editor), Ok(()));
    }

    #[test]
    fn agent_starts_ask_and_allow_ask_the_host() {
        let mut editor = editor("");
        assert_eq!(run(&mut editor, "agent-starts-ask", Args::NONE).0, Ok(()));
        assert_eq!(run(&mut editor, "agent-starts-allow", Args::NONE).0, Ok(()));
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::AgentStarts(false),
                SessionRequest::AgentStarts(true)
            ]
        );
    }

    #[test]
    fn agent_restarts_ask_and_allow_ask_the_host() {
        let mut editor = editor("");
        assert_eq!(run(&mut editor, "agent-restarts-ask", Args::NONE).0, Ok(()));
        assert_eq!(
            run(&mut editor, "agent-restarts-allow", Args::NONE).0,
            Ok(())
        );
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::AgentRestarts(false),
                SessionRequest::AgentRestarts(true)
            ]
        );
    }

    #[test]
    fn only_a_question_lets_an_agent_in() {
        let mut editor = editor("");
        let (result, _) = run(&mut editor, "agent-channel-allow", Args::NONE);
        assert!(result.is_err());
        assert!(!editor.take_agent_allowed());
    }
}
