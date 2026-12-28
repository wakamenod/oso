//! An agent's `session_wake` (ADR 0302, step 3): a space's current orchestrator sets which turn
//! ends of a worker of its space wake it. It changes the worker's `wake` in oso's record, no
//! more, with no question.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk or
//! starts a process; the record is written by the saver, as for a rename.
//!
//! - The rules are `sessions::tools::wake`'s: this gives them the facts and carries out what
//!   they allow.
//! - The call is admitted, and counted, only once it is the caller's to make, as a rename's is.

use serde_json::json;

use super::super::super::App;
use super::space::Role;
use super::{Caller, Pending};
use crate::channel::protocol::sessions::RunMode;
use crate::sessions::hosted::Hosted;
use crate::sessions::tools::{self as rules, Tool, wake::Wakeable};
use crate::sessions::wake::Rule;

impl App {
    /// `session_wake` of `session` to the rule named `wake`, from `caller`.
    pub(super) fn tool_session_wake(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        (session, wake): (&str, &'static str),
    ) {
        let Some(rule) = Rule::parse(wake) else {
            return pending.answer(Err("that is no wake rule".into()));
        };
        let found = match self.find_session(Some(caller), session) {
            Ok(found) => found,
            Err(why) => return pending.answer(Err(why)),
        };
        let (key, id, name) = (found.key, found.id.clone(), found.name.clone());
        let checked = (rules::wake::wakeable(self.wakeable_by(caller, found)))
            .map_err(str::to_owned)
            .and_then(|()| self.admit_tool(tool, caller, id.as_str()));
        if let Err(why) = checked {
            return pending.answer(Err(why));
        }
        let Some(worker) = self.hosting.table().get(key) else {
            return pending.answer(Err("that session is gone".into()));
        };
        let was = self.wake_rule_of(worker);
        let orchestrator = self.hosting.table().get(caller.key);
        let off = orchestrator.and_then(|session| self.wakes_off_for(session));
        let both_native = worker.native && orchestrator.is_some_and(|session| session.native);
        if let Some(worker) = self.hosting.table.get_mut(key) {
            worker.wake.rule = Some(rule);
        }
        self.remember_sessions();
        let said = format!(
            "{} set {}'s wake rule to {}",
            rules::quoted(&caller.name),
            rules::quoted(&name),
            rule.name()
        );
        self.say_of_agent(&said, false);
        self.agent_log("session_wake: set");
        let mut reply = json!({
            "id": id.as_str(),
            "name": name,
            "wake": rule.name(),
            "was": was.name(),
        });
        if let Some(note) = rules::wake::wake_note(off, both_native) {
            reply["note"] = json!(note);
        }
        pending.answer(Ok(reply));
    }

    /// Whether a worker `caller` starts now, as `mode` asks, with the rule `rule` if given,
    /// wakes `caller` at its turn's end (ADR 0302, section 7).
    pub(super) fn wakes_caller(
        &self,
        caller: &Caller,
        mode: Option<RunMode>,
        rule: Option<Rule>,
    ) -> bool {
        (self.hosting.table().get(caller.key))
            .is_some_and(|starter| self.wakes_starter(starter, self.natively(mode), rule))
    }

    /// What [`rules::wake::wakeable`] needs to know of hosted session `session` and `caller`.
    fn wakeable_by(&self, caller: &Caller, session: &Hosted) -> Wakeable {
        let reach = self.reach_over(Some(caller), session);
        Wakeable {
            caller_orchestrates: caller.orchestrator(),
            orchestrator: reach.recorded
                || matches!(reach.role, Some(Role::Orchestrator | Role::Former)),
            callers_worker: (self.workers_space(session))
                .is_some_and(|space| caller.own_space() == Some(&space)),
        }
    }
}

/// Puts a start's `wake` on `pending`, to be set on its session as it starts: only from its
/// space's current orchestrator (ADR 0302).
///
/// # Errors
///
/// That the caller is no space's current orchestrator, for the agent.
pub(super) fn wake_of(
    pending: &mut Pending,
    caller: &Caller,
    wake: Option<&'static str>,
) -> Result<(), &'static str> {
    let Some(name) = wake else {
        return Ok(());
    };
    if !caller.orchestrator() {
        return Err(rules::wake::START_NOT_ORCHESTRATOR);
    }
    pending.wake = Rule::parse(name);
    Ok(())
}
