//! `restart` (ADR 0230): a hosted session asks oso to restart, as `oso-restart` does. What
//! `oso-restart` would refuse is refused first, with its reason; then the installed binary and
//! the configuration a start would apply are looked at off this thread; then the person is
//! asked, or, as their configuration lets a session they started, the restart goes without
//! asking. The reply comes once it is agreed to, before the restart begins, which waits as
//! `oso-restart`'s does and stops the agent channel first (ADR 0133, T-agent).
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk:
//! the look runs on its own thread.
//!
//! - Every rule is looked at again once the look ends, and after the person's `y`.
//! - One look at a time, answered within [`LOOK_WITHIN`].

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use serde_json::json;

use super::super::super::App;
use super::super::super::restart::Looked;
use super::asks::Plan;
use super::question::details;
use super::{Caller, Pending};
use crate::sessions::tools::restart::{self as rules, Decision, Found, Host};
use crate::sessions::tools::{Asks, Tool};
use crate::sessions::worker::SessionKey;

/// How long the look may take before the call is answered that nothing restarts: a few
/// `stat`s and one small file, unless a disk hangs.
const LOOK_WITHIN: Duration = Duration::from_secs(5);

/// A restart's look that runs, with the call that waits for it.
#[derive(Debug)]
pub(in crate::app) struct Looking {
    pub(super) pending: Pending,
    token: u64,
    caller: SessionKey,
    started: Instant,
}

/// A restart the person is asked about.
#[derive(Debug)]
pub(in crate::app) struct Restarting {
    caller: SessionKey,
    /// The native sessions with background work the question named, which `y` agrees to end.
    agreed: Vec<BufferId>,
    new_binary: bool,
}

impl App {
    /// `restart` from `caller`.
    pub(super) fn tool_restart(&mut self, pending: Pending, tool: &Tool, caller: &Caller) {
        if let Some(why) = self.restart_refused() {
            self.agent_log("restart: refused");
            return pending.answer(Err(why));
        }
        if self.hosting.tools.restart_look.is_some() {
            return pending.answer(Err(
                "another agent's restart is being looked at; try again".into()
            ));
        }
        if let Err(why) = self.admit_asking(tool, Asks::Each, caller, "oso") {
            return pending.answer(Err(why));
        }
        let tools = &mut self.hosting.tools;
        tools.restart_token += 1;
        let token = tools.restart_token;
        if let Err(e) = self.look_for_restart(token) {
            log::warn!("cannot look for an agent's restart: {e}");
            return pending.answer(Err("oso cannot look at its installed binary now".into()));
        }
        self.wake_after(LOOK_WITHIN);
        self.hosting.tools.restart_look = Some(Looking {
            pending,
            token,
            caller: caller.key,
            started: Instant::now(),
        });
    }

    /// Answers a look that took longer than [`LOOK_WITHIN`]: nothing restarts, and what its
    /// thread finds later is dropped.
    pub(super) fn end_slow_restart_look(&mut self) {
        let tools = &mut self.hosting.tools;
        if let Some(looking) =
            (tools.restart_look).take_if(|looking| looking.started.elapsed() >= LOOK_WITHIN)
        {
            self.agent_log("restart: not looked at in time");
            looking.pending.answer(Err(
                "oso could not look at its installed binary in time; nothing restarts".into(),
            ));
        }
    }

    /// The caller of `pending`, if it is still session `key`.
    fn restart_caller(&self, pending: &Pending, key: SessionKey) -> Result<Caller, String> {
        let table = self.hosting.table();
        (table.by_connection(pending.connection))
            .filter(|session| session.key == key)
            .map(|session| self.caller_of(session))
            .ok_or_else(|| "your session is gone".to_owned())
    }

    /// The look of `token` ended: the rules are looked at again, then the person is asked, or
    /// the restart goes without asking, or is refused.
    pub(in crate::app) fn restart_looked(&mut self, token: u64, looked: Looked) {
        let tools = &mut self.hosting.tools;
        let Some(Looking {
            mut pending,
            caller,
            ..
        }) = (tools.restart_look).take_if(|looking| looking.token == token)
        else {
            return;
        };
        let caller = match self.restart_caller(&pending, caller) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        let changed = self.launched().changed(&looked.next);
        let found = Found {
            binary_refused: looked.refused.as_deref(),
            new_binary: looked.new_binary,
            changed: &changed,
        };
        let agent = &self.restart.agent;
        let allowed = agent.allowed && !agent.held;
        let decision = rules::decide(&Here(self), (&caller.name, caller.origin), allowed, found);
        let restarting = Restarting {
            caller: caller.key,
            agreed: self.restart_would_end().0,
            new_binary: looked.new_binary,
        };
        match decision {
            Decision::Refused(why) => {
                self.agent_log("restart: refused");
                pending.answer(Err(why));
            }
            Decision::Unasked => {
                pending.unasked = true;
                self.agent_log("restart: going without asking");
                self.agent_restart_agreed(pending, &caller, restarting);
            }
            Decision::Asks(label) => {
                let details = details(&caller.name, &label, rules::DETAILS);
                self.queue_question(
                    pending,
                    (caller.id.clone(), "oso".to_owned()),
                    (label, details),
                    Plan::Restart(restarting),
                );
            }
        }
    }

    /// The person's `y`: the restart's rules are looked at again, as the question may have
    /// waited.
    pub(super) fn carry_out_restart(&mut self, pending: Pending, restarting: Restarting) {
        let caller = match self.restart_caller(&pending, restarting.caller) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        if let Some(why) = self.restart_refused() {
            return pending.answer(Err(why));
        }
        self.agent_restart_agreed(pending, &caller, restarting);
    }

    /// The restart `caller` asked for is agreed to, or goes without asking: it waits, then
    /// begins, and the call is answered now.
    fn agent_restart_agreed(&mut self, pending: Pending, caller: &Caller, restarting: Restarting) {
        let unasked = pending.unasked;
        self.restart_for_agent(caller.name.clone(), restarting.agreed);
        let said = rules::said(&caller.name, unasked);
        self.editor.message(format!("Agent: {said}"));
        self.agent_log("restart: waits to begin");
        pending.answer(Ok(json!({
            "restarting": true,
            "asked": !unasked,
            "new_binary": restarting.new_binary,
            "waits_for": self.restart_waits_for(),
            "note": rules::NOTE,
        })));
    }
}

/// The app as the host a restart's rules ask.
struct Here<'a>(&'a App);

impl Host for Here<'_> {
    fn refused(&self) -> Option<String> {
        self.0.restart_refused()
    }

    fn would_end(&self) -> Option<String> {
        self.0.restart_would_end().1
    }

    fn would_leave(&self) -> Option<String> {
        crate::commands::restart::outputs_held(&self.0.editor)
    }

    fn busy(&self) -> Option<String> {
        self.0.agent_waits().map(str::to_owned)
    }

    fn question_waits(&self) -> bool {
        self.0.agent_question_waits()
    }
}
