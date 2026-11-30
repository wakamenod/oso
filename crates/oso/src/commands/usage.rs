//! Claude Code's plan usage in `*usage*` (ADR 0208): how much of each rate limit window is
//! used and when it resets, the usage credits, what the session asked cost, and what has been
//! spending the limits. The commands only ask: the host asks a running native session's CLI,
//! else starts one for the question alone, and draws the answer in a float.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::SessionRequest;

/// The usage's commands. Each needs the person: it may start a `claude`, which asks claude.ai.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "claude-usage",
        doc: "Show Claude Code's plan usage in a float: each rate limit window as a bar, with how much of it is used and when it resets, the usage credits, what the session asked cost, and what has been spending the limits.

The figures are the CLI's, as its own `/usage` shows them and claude.ai's Settings > Usage: the native session of the selected window is asked, else another one that runs. With none running, oso starts a `claude` for the question alone, with no tool, no MCP server and no session kept, and ends it once it answered: no prompt is sent, so it costs no tokens.

In the float, `g` asks again, `b` turns the breakdown of what spends the limits on or off, and `q` closes it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show,
        state: None,
    },
    Command {
        name: "usage-refresh",
        doc: "Ask again for the usage `*usage*` shows.\n\nThe same session is asked as `claude-usage` would ask now.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: refresh,
        state: None,
    },
    Command {
        name: "usage-toggle-breakdown",
        doc: "Turn the breakdown of what has been spending the limits on or off in `*usage*`, and ask again.\n\nThe breakdown is the CLI's reading of the transcripts on this machine over the last day and week: the share of long contexts, of subagents and of sessions run at once, and the agents, skills, plugins and MCP servers that spent the most. It is the slow part of the answer, and approximate: it knows nothing of other machines or of claude.ai.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle_breakdown,
        state: None,
    },
];

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SessionRequest::Usage)
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SessionRequest::UsageRefresh)
}

fn toggle_breakdown(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SessionRequest::UsageBreakdown)
}

/// Asks the host for `request`.
fn ask(ctx: &mut Ctx<'_>, request: SessionRequest) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_session(request);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::SessionRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_commands_ask_the_host() {
        let mut editor = editor("text");
        for name in ["claude-usage", "usage-refresh", "usage-toggle-breakdown"] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Usage,
                SessionRequest::UsageRefresh,
                SessionRequest::UsageBreakdown,
            ]
        );
    }
}
