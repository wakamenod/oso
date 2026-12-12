//! An agent's `space_finish` (ADR 0275, step 6b): the plan is the request (Q6-2 (B)). It is
//! shown to the person as `space-finish` shows it, the echo area naming the agent; the person
//! may mark it, and `x` or `y` asks the one question, named as the agent's. `n` to it, `q`,
//! killing the plan or showing another buffer in its place refuses the call. A finish of the
//! caller's own space waits for its turn to end before anything stops, as a close of one's own
//! space does (ADR 0219), and its reply comes at the person's `y`.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::printable;
use super::run::Phase;
use crate::app::App;
use crate::app::sessions::tools::Pending;
use crate::app::sessions::worktrees::settled;
use crate::channel::Connection;
use crate::sessions::spaces::finish::{Plan, Verdict};
use crate::sessions::tools::quoted;
use crate::sessions::worker::SessionKey;

/// How long a finish of the caller's own space waits for its turn to end, as a close does.
const TURN_ENDS_WITHIN: Duration = Duration::from_secs(600);

/// The agent's call a finish answers.
#[derive(Debug)]
pub(in crate::app) struct AgentAsk {
    pending: Pending,
    /// The calling session and its name, as the question and the echo area say it.
    key: SessionKey,
    name: String,
    /// Whether the space is the caller's own: it runs once the caller's turn ends.
    own: bool,
    /// Whether the plan was seen in a window: from then, one not shown refuses the call.
    shown: bool,
}

impl AgentAsk {
    /// Answers the call.
    pub(super) fn answer(self, reply: crate::channel::Reply) {
        self.pending.answer(reply);
    }
}

/// A finish of the caller's own space that the person agreed to, waiting for the caller's turn
/// to end.
#[derive(Debug)]
pub(in crate::app) struct Waiting {
    pub(super) caller: SessionKey,
    pub(super) since: Instant,
    /// oso saw the caller at work since the `y`: only a turn's end after that counts.
    pub(super) seen_busy: bool,
}

impl App {
    /// The plan of open space `at`'s finish, read and shown for the agent `caller`'s call,
    /// which the person's answer, or its carrying out, answers.
    pub(in crate::app) fn agent_finish(
        &mut self,
        at: usize,
        pending: Pending,
        (key, name): (SessionKey, &str),
        own: bool,
    ) {
        self.space_finish_at(at);
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return pending.answer(Err("the plan could not be read".into()));
        };
        finishing.agent = Some(AgentAsk {
            pending,
            key,
            name: name.to_owned(),
            own,
            shown: false,
        });
        let space = self.space_label(at);
        self.editor.message(format!(
            "Agent {} asks to finish space {}: m marks, x or y answers, q refuses",
            quoted(name),
            printable(&space)
        ));
        self.request_redraw();
    }

    /// Why an agent's finish may not start now: one is under way, asked, or waits for an
    /// agent.
    pub(in crate::app) fn finish_busy(&self) -> Option<String> {
        let finishing = self.hosting.spaces.finish.as_ref()?;
        let busy = finishing.phase.runs()
            || matches!(finishing.phase, Phase::Asked(_))
            || finishing.agent.is_some();
        busy.then(|| "a space's finish is under way or asked; try again once it ends".to_owned())
    }

    /// Whether a finish waits for the person's answer to an agent's call: no other agent's
    /// question opens meanwhile.
    pub(in crate::app) fn finish_waits_on_agent(&self) -> bool {
        (self.hosting.spaces.finish.as_ref()).is_some_and(|f| f.agent.is_some() && !f.phase.runs())
    }

    /// The question an agent's finish asks, its plan's, named as the agent's.
    pub(super) fn agent_question(&self, plan: &Plan) -> String {
        match self
            .hosting
            .spaces
            .finish
            .as_ref()
            .and_then(|f| f.agent.as_ref())
        {
            Some(agent) => format!("Agent {} asks: {}", quoted(&agent.name), plan.question()),
            None => plan.question(),
        }
    }

    /// The agent's call is refused, and why: the plan stays the person's.
    pub(super) fn refuse_agent_finish(&mut self, why: &str) {
        let agent = (self.hosting.spaces.finish.as_mut()).and_then(|f| f.agent.take());
        if let Some(agent) = agent {
            agent.pending.answer(Err(why.to_owned()));
        }
    }

    /// At the person's `y`: whether the finish waits for the caller's turn, its own space's,
    /// having answered it with what it will do.
    pub(super) fn agent_finish_waits(&mut self, plan: &Plan) -> bool {
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return false;
        };
        if !finishing.agent.as_ref().is_some_and(|agent| agent.own) {
            return false;
        }
        let Some(agent) = finishing.agent.take() else {
            return false;
        };
        let mut reply = planned(plan);
        reply["finished"] = json!(false);
        reply["note"] = json!(
            "The person said yes. Your space is finished once your turn ends: you are stopped and archived with it. End your turn now."
        );
        agent.pending.answer(Ok(reply));
        finishing.phase = Phase::Waiting(Waiting {
            caller: agent.key,
            since: Instant::now(),
            seen_busy: false,
        });
        self.editor.message(format!(
            "Finishing once session {}'s turn ends\u{2026}",
            printable(&agent.name)
        ));
        true
    }

    /// After each event, for an agent's finish: a plan no longer shown, or a question answered
    /// `n`, refuses its call; an own space's finish starts once the caller's turn ended.
    pub(super) fn sync_agent_finish(&mut self) {
        let Some(finishing) = self.hosting.spaces.finish.as_ref() else {
            return;
        };
        let answered_no = match finishing.phase {
            Phase::Waiting(_) => return self.sync_own_finish_wait(),
            Phase::Asked(prompt) => !self.editor.prompts().iter().any(|p| p.id() == prompt),
            _ => false,
        };
        if answered_no {
            if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
                finishing.phase = Phase::Ready;
            }
            return self.refuse_agent_finish("the person said no to finishing the space");
        }
        if !matches!(finishing.phase, Phase::Reading | Phase::Ready) {
            return;
        }
        let shown = crate::app::loads::shown_in_a_window(&self.editor, finishing.buffer);
        let Some(agent) = (self.hosting.spaces.finish.as_mut()).and_then(|f| f.agent.as_mut())
        else {
            return;
        };
        if shown {
            agent.shown = true;
        } else if agent.shown {
            self.refuse_agent_finish(
                "the person left the plan unanswered: the space is not finished",
            );
        }
    }

    /// An own space's finish waiting for its caller's turn: it goes once the caller worked and
    /// then settled, or the caller stopped; past [`TURN_ENDS_WITHIN`] the plan is the person's
    /// again.
    fn sync_own_finish_wait(&mut self) {
        let Some(Phase::Waiting(waiting)) = self.hosting.spaces.finish.as_ref().map(|f| &f.phase)
        else {
            return;
        };
        let (caller, since, seen_busy) = (waiting.caller, waiting.since, waiting.seen_busy);
        let state = (self.hosting.table().get(caller))
            .filter(|session| session.runs())
            .map(|session| self.shown_state(session));
        let ended = match state {
            None => true,
            Some(state) => seen_busy && settled(Some(state)),
        };
        if let Some(Phase::Waiting(waiting)) =
            self.hosting.spaces.finish.as_mut().map(|f| &mut f.phase)
            && state.is_some_and(|state| !settled(Some(state)))
        {
            waiting.seen_busy = true;
        }
        if ended {
            if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
                finishing.phase = Phase::Ready;
            }
            return self.finish_go_ahead();
        }
        if since.elapsed() >= TURN_ENDS_WITHIN {
            if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
                finishing.phase = Phase::Ready;
            }
            self.editor.message(
                "The finish waited 10 minutes for its caller's turn to end: x finishes it now"
                    .to_owned(),
            );
        }
    }

    /// The connection `ours` names went: its finish's call is dropped, the plan staying the
    /// person's.
    pub(in crate::app) fn agent_finish_gone(&mut self, ours: impl Fn(Connection) -> bool) {
        if let Some(finishing) = self.hosting.spaces.finish.as_mut() {
            finishing
                .agent
                .take_if(|agent| ours(agent.pending.connection()));
        }
    }
}

/// What the plan does, as the agent reads it: each worktree removed or kept with why, and the
/// sessions archived and kept.
pub(super) fn planned(plan: &Plan) -> Value {
    let rows: Vec<Value> = (plan.rows.iter())
        .map(|row| {
            let why = match &row.verdict {
                _ if row.removes() => None,
                Verdict::Kept { why, .. } => Some(why.clone()),
                Verdict::Remove => Some("unmarked by the person".to_owned()),
            };
            json!({
                "path": row.path.display().to_string(),
                "removed": row.removes(),
                "kept_because": why,
            })
        })
        .collect();
    let kept: Vec<Value> = (plan.sessions.kept.iter())
        .map(|running| json!({ "name": running.name, "kept_because": running.kept }))
        .collect();
    json!({
        "space": plan.name,
        "worktrees": rows,
        "archived_sessions": plan.sessions.archived,
        "stopped_busy_sessions": plan.sessions.busy.iter().map(|r| &r.name).collect::<Vec<_>>(),
        "kept_sessions": kept,
    })
}
