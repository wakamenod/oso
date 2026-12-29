//! What goes when an agent's connection goes (ADR 0121, step 6): its calls get no reply, its
//! question closes, and nothing it asked for and the person has not allowed runs.
//!
//! Must not depend on: key presses or how a frame is drawn.

use super::{Job, Lister};
use crate::app::App;
use crate::channel::Connection;

impl App {
    /// The connection `connection` went, or every one did when it is `None`: its calls get no
    /// reply, its question closes, and nothing it asked for and the person has not allowed
    /// runs. What the person's `y` started goes on, as the person's, but for an archive's stop,
    /// which waits for one more look at the registry and is dropped, saying so (ADR 0179).
    pub(in crate::app) fn session_tools_gone(&mut self, connection: Option<Connection>) {
        let ours = |of: Connection| connection.is_none_or(|gone| gone == of);
        // A call that waits for the configuration's first look runs no more.
        self.drop_held_calls(ours);
        // Nor one that waits for the person to stop typing.
        self.hosting.tools.typing.drop_of(ours);
        let dropped: Vec<u64> = self
            .hosting
            .tools
            .jobs
            .iter()
            .filter(|(_, job)| {
                !matches!(job, Job::Creating(_) | Job::Removing(_))
                    && job.connection().is_some_and(ours)
            })
            .map(|(&token, _)| token)
            .collect();
        for token in dropped {
            self.hosting.tools.jobs.remove(&token);
            self.stop_agent_listing(token);
        }
        // A removal goes on unanswered, and the echo area still says how it went.
        for job in self.hosting.tools.jobs.values_mut() {
            if let Job::Removing(removing) = job
                && ours(removing.connection)
            {
                removing.pending = None;
            }
        }
        // A finish's plan the person has not answered stays theirs (ADR 0275).
        self.agent_finish_gone(ours);
        // An add's look the person has not allowed yet (ADR 0161).
        self.abandon_agent_looks(ours);
        // A close's look; a close that waits for its caller's turn stays, unless the channel
        // stopped (ADR 0219).
        self.drop_close_looks(ours, connection.is_none());
        let tools = &mut self.hosting.tools;
        // An archive's look whose call is gone stops nothing, even one the person allowed,
        // which the echo area says (ADR 0179).
        let mut dropped_allowed = false;
        tools.archive_looks.retain(|_, look| {
            let gone = ours(look.pending.connection);
            dropped_allowed |= gone && look.allowed;
            !gone
        });
        if dropped_allowed {
            self.editor.message(
                "Agent: an archive you allowed was dropped, as its session's connection went; nothing was stopped",
            );
        }
        let tools = &mut self.hosting.tools;
        tools
            .listings
            .retain(|lister, _| !matches!(lister, Lister::Outside(of) if ours(*of)));
        // A move's look that waits for nothing any more (ADR 0151), and a restart's (ADR 0230).
        tools.looking.take_if(|looking| ours(looking.connection()));
        (tools.restart_look).take_if(|looking| ours(looking.pending.connection));
        let closes = tools
            .question
            .as_ref()
            .is_some_and(|question| ours(question.pending.connection));
        if closes {
            self.close_tool_question();
        }
    }
}
