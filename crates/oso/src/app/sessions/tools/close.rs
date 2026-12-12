//! `space_close` (ADR 0219): an agent's session closes an open space, as the person's
//! `space-close` does, which `space-reopen` undoes. It asks no one; the echo area and
//! `*Messages*` say which session closed which space.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk:
//! Claude Code's registry is read on `oso-session-idle`, and the space is archived and its
//! sessions stopped by the space commands' own `App::archive_space`.
//!
//! - **Who keeps it open:** each session of the space that runs must be settled on screen
//!   (idle, done or ready for review) and idle by its registry entry, `session_archive`'s rule
//!   for a stop (ADR 0179); one starting, being stopped, or whose process oso does not know
//!   keeps it open too. Every rule is looked at again on the UI thread once the registry is read.
//! - **The caller's own space:** the caller's running turn does not keep it open. The call is
//!   answered once the others pass, and the close waits ([`Deferred`]) until the caller's screen
//!   says its turn ended and its registry entry says idle; then every session, the caller's too,
//!   is checked again and stopped with the space. Another turn that starts before oso sees the
//!   end leaves it waiting for that turn's end. It is dropped, saying so, when the caller stops
//!   or leaves the space first, when another session keeps the space open then, or when the
//!   registry does not say the caller is idle within [`REGISTRY_AGREES_WITHIN`] of its screen;
//!   it is memory only, so oso's restart drops it, as the reply says.
//! - **The person first:** a close waits while the person types or a prompt is open
//!   (`App::agent_waits`): an immediate one is refused, saying so; a waiting one waits on.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use super::super::super::{App, UserEvent};
use super::super::worktrees::{hosted_state, settled};
use super::{Caller, Pending};
use crate::sessions::hosted::Run;
use crate::sessions::identity::SessionId;
use crate::sessions::registry_look::Found;
use crate::sessions::send::InputBox;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::edit::NotNamed;
use crate::sessions::tools::close::{
    self as rules, Standing, close_waits_said, closed_said, keeps_open, registry_keeps_open,
};
use crate::sessions::tools::{Tool, quoted, registry_idle};
use crate::sessions::worker::SessionKey;

mod waiting;

use waiting::Deferred;

/// How long a look at the registry may take before it is given up: a few small files, unless
/// the registry's disk hangs.
const LOOK_WITHIN: Duration = Duration::from_secs(5);
/// How long after a waiting close's look found the caller not idle by its registry it looks
/// again.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// How long a waiting close gives the caller's registry entry to say idle once its screen says
/// its turn ended: Claude Code writes it as the turn ends, unless a background shell still runs.
const REGISTRY_AGREES_WITHIN: Duration = Duration::from_secs(30);
/// How long a close of the caller's own space waits for the caller's turn to end: the reply
/// tells the agent to end it now, so a longer wait is a turn the person may have started.
const TURN_ENDS_WITHIN: Duration = Duration::from_secs(10 * 60);

/// The agents' space closes under way.
#[derive(Debug, Default)]
pub(in crate::app) struct Closes {
    /// The registry looks that run, by token.
    looks: HashMap<u64, Look>,
    /// The last look's token.
    token: u64,
    /// The closes that wait for their caller's turn to end, one a space.
    deferred: Vec<Deferred>,
}

/// A look at the registry entries of a space's running sessions.
#[derive(Debug)]
struct Look {
    /// The call that waits for it; none for a waiting close's.
    pending: Option<Pending>,
    space: SpaceId,
    caller: SessionKey,
    caller_id: SessionId,
    /// The sessions looked at, and their processes then, in the order of the entries.
    sessions: Vec<(SessionKey, u32)>,
    started: Instant,
}

impl App {
    /// `space_close` of the open space called `space`, from `caller`.
    pub(super) fn tool_space_close(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        space: &str,
    ) {
        // Admitted first, so that every answer, a refusal naming another space's session
        // too, counts toward the rate (ADR 0178).
        if let Err(why) = self.admit_tool(tool, caller, space) {
            return pending.answer(Err(why));
        }
        let at = match self.watch.spaces().open_named(space) {
            Ok(at) => at,
            Err(NotNamed::Nothing) => {
                return pending.answer(Err(format!("no open space is called {}", quoted(space))));
            }
            Err(NotNamed::Several) => {
                return pending.answer(Err(format!(
                    "two open spaces are called {}: only the person closes one of them",
                    quoted(space)
                )));
            }
        };
        let Some(id) = self.watch.spaces().stored(at).map(|s| s.id.clone()) else {
            return pending.answer(Err("that space is gone".into()));
        };
        if let Some(why) = self.permanent_refusal(at) {
            return pending.answer(Err(why));
        }
        let closes = &self.hosting.tools.closes;
        if let Some(waiting) = closes.deferred.iter().find(|d| d.space == id) {
            return pending.answer(Err(format!(
                "a close of that space waits for session {}'s turn to end",
                quoted(&waiting.caller_name)
            )));
        }
        if (closes.looks.values()).any(|look| look.caller == caller.key) {
            return pending.answer(Err(
                "another close of yours waits for Claude Code's registry; try again".into(),
            ));
        }
        let own = self.in_space(caller.key, at);
        let sessions = match self.closing_sessions(at, own.then_some(caller.key)) {
            Ok(sessions) => sessions,
            Err(why) => return pending.answer(Err(why)),
        };
        let look = Look {
            pending: Some(pending),
            space: id,
            caller: caller.key,
            caller_id: caller.id.clone(),
            sessions,
            started: Instant::now(),
        };
        self.look_before_close(look);
    }

    /// Why an agent may not close space `at`: the person marked it permanent (ADR 0275).
    pub(super) fn permanent_refusal(&self, at: usize) -> Option<String> {
        let permanent = self.watch.spaces().stored(at).is_some_and(|s| s.permanent);
        permanent.then(|| {
            let name = quoted(&self.space_label(at));
            format!("space {name} is permanent: only the person closes it")
        })
    }

    /// Whether session `key` is one of open space `at`'s.
    pub(super) fn in_space(&self, key: SessionKey, at: usize) -> bool {
        (self.hosting.table().get(key)).is_some_and(|s| self.space_of_session(s) == Some(at))
    }

    /// Space `at`'s running sessions but `except`, with their processes, if each lets the space
    /// close on screen; else why one keeps it open.
    fn closing_sessions(
        &self,
        at: usize,
        except: Option<SessionKey>,
    ) -> Result<Vec<(SessionKey, u32)>, String> {
        let space = self.space_label(at);
        let mut sessions = Vec::new();
        for session in self.hosting.table().iter() {
            if !session.runs()
                || Some(session.key) == except
                || self.space_of_session(session) != Some(at)
            {
                continue;
            }
            let standing = self.close_standing(session.key);
            if let Some(why) = keeps_open(&session.name, &space, standing) {
                return Err(why);
            }
            if let Standing::Settled { pid } = standing {
                sessions.push((session.key, pid));
            }
        }
        Ok(sessions)
    }

    /// Whether session `key`'s screen says idle, done or ready for review.
    fn settled_on_screen(&self, key: SessionKey) -> bool {
        (self.hosting.table().get(key)).is_some_and(|s| settled(hosted_state(s, &self.watch)))
    }

    /// How running session `key` stands for a close, or for a removal of its worktree (ADR
    /// 0221).
    pub(super) fn close_standing(&self, key: SessionKey) -> Standing {
        let Some(session) = self.hosting.table().get(key) else {
            return Standing::NoProcess;
        };
        match session.run {
            Run::Starting => Standing::Starting,
            Run::Running { .. } if self.watch.is_hung_up(key) => Standing::Stopping,
            Run::Running { child: None } => Standing::NoProcess,
            Run::Running { child: Some(pid) } => {
                let drafted = (session.buffer)
                    .is_some_and(|buffer| self.input_box_of(buffer) == InputBox::Held);
                // A view scrolled back shows no input box: its draft is unread, so it fails
                // closed (ADR 0248).
                let scrolled = (session.buffer).is_some_and(|buffer| self.scrolled_back(buffer));
                match (
                    settled(hosted_state(session, &self.watch)),
                    scrolled,
                    drafted,
                ) {
                    (false, _, _) => Standing::Busy,
                    (true, true, _) => Standing::ScrolledBack,
                    (true, false, true) => Standing::Drafting,
                    (true, false, false) => Standing::Settled { pid },
                }
            }
            // A stopped session is no running one: nothing of it is looked at.
            Run::Stopped | Run::Failed => Standing::Busy,
        }
    }

    /// Reads the registry entries of `look`'s sessions on `oso-session-idle`.
    fn look_before_close(&mut self, look: Look) -> Option<u64> {
        let closes = &mut self.hosting.tools.closes;
        closes.token += 1;
        let token = closes.token;
        let pids = look.sessions.iter().map(|&(_, pid)| pid).collect();
        let waker = Mutex::new(self.waker.clone());
        let spawned = crate::sessions::registry_look::spawn_looks(pids, move |found| {
            (waker.lock().unwrap_or_else(PoisonError::into_inner))
                .send(UserEvent::SpaceCloseLooked(token, found));
        });
        if let Err(e) = spawned {
            log::warn!("cannot read the registry for a space close: {e}");
            if let Some(pending) = look.pending {
                pending.answer(Err("oso cannot read Claude Code's registry now".into()));
            }
            return None;
        }
        self.wake_after(LOOK_WITHIN);
        self.hosting.tools.closes.looks.insert(token, look);
        Some(token)
    }

    /// The registry entries of look `token` were read.
    pub(in crate::app) fn space_close_looked(&mut self, token: u64, found: Vec<Found>) {
        let Some(mut look) = self.hosting.tools.closes.looks.remove(&token) else {
            return;
        };
        match look.pending.take() {
            Some(pending) => self.close_for_call(pending, &look, &found),
            None => self.waiting_close_looked(token, &look, &found),
        }
    }

    /// The open space `look` is for, if the caller is still the session it was on `pending`'s
    /// connection.
    fn still_closing(&self, pending: &Pending, look: &Look) -> Result<usize, String> {
        let at = (self.watch.spaces().find(&look.space))
            .filter(|&at| self.watch.spaces().get(at).is_some_and(|s| s.is_open()))
            .ok_or("that space was closed meanwhile")?;
        let table = self.hosting.table();
        let caller = table
            .get(look.caller)
            .filter(|s| s.id == look.caller_id)
            .filter(|_| {
                table.by_connection(pending.connection).map(|s| s.key) == Some(look.caller)
            });
        caller
            .map(|_| at)
            .ok_or_else(|| "your session is gone".into())
    }

    /// Whether the registry says each of `sessions` is idle, by `found`, in order; else why one
    /// keeps space `at` open.
    fn registry_lets_close(
        &self,
        at: usize,
        sessions: &[(SessionKey, u32)],
        found: &[Found],
    ) -> Result<(), String> {
        let space = self.space_label(at);
        for (&(key, pid), found) in sessions.iter().zip(found) {
            let entry = found.as_ref().map(|(entry, live)| (entry, *live));
            if let Err(not) = registry_idle(pid, entry) {
                let name = (self.hosting.table().get(key)).map_or("", |s| s.name.as_str());
                return Err(registry_keeps_open(name, &space, not));
            }
        }
        Ok(())
    }

    /// A call's look ended: the rules are looked at again, then the space closes, or, the
    /// caller's own, waits for the caller's turn to end.
    fn close_for_call(&mut self, pending: Pending, look: &Look, found: &[Found]) {
        let at = match self.still_closing(&pending, look) {
            Ok(at) => at,
            Err(why) => return pending.answer(Err(why)),
        };
        let own = self.in_space(look.caller, at);
        let checked = self
            .closing_sessions(at, own.then_some(look.caller))
            .and_then(|now| {
                if same_sessions(&now, &look.sessions) {
                    Ok(())
                } else {
                    Err("the space's sessions changed meanwhile; try again".into())
                }
            })
            .and_then(|()| self.registry_lets_close(at, &look.sessions, found));
        if let Err(why) = checked {
            self.agent_log("space_close: kept open");
            return pending.answer(Err(why));
        }
        let caller_name =
            (self.hosting.table().get(look.caller)).map_or_else(String::new, |s| s.name.clone());
        let label = self.space_label(at);
        let shown = crate::sessions::spaces::orchestrator::plain(&label);
        let slug = (self.watch.spaces().stored(at)).map_or_else(String::new, |s| s.name.clone());
        if own {
            let closes = &self.hosting.tools.closes;
            if let Some(waiting) = closes.deferred.iter().find(|d| d.space == look.space) {
                return pending.answer(Err(format!(
                    "a close of that space waits for session {}'s turn to end",
                    quoted(&waiting.caller_name)
                )));
            }
            self.hosting.tools.closes.deferred.push(Deferred {
                space: look.space.clone(),
                caller: look.caller,
                caller_id: look.caller_id.clone(),
                caller_name: caller_name.clone(),
                called: look.started,
                seen_busy: !self.settled_on_screen(look.caller),
                settled_since: None,
                looking: None,
                next_look: None,
            });
            self.editor
                .message(format!("Agent: {}", close_waits_said(&caller_name, &label)));
            self.agent_log("space_close: waits for the caller's turn");
            return pending.answer(Ok(json!({
                "space": slug,
                "display_name": shown,
                "closed": false,
                "closes": "after this turn",
                "note": rules::WAITS_NOTE,
            })));
        }
        if let Some(why) = self.agent_waits() {
            return pending.answer(Err(why.into()));
        }
        // Marked permanent while the registry was read.
        if let Some(why) = self.permanent_refusal(at) {
            return pending.answer(Err(why));
        }
        let keys: Vec<SessionKey> = look.sessions.iter().map(|&(key, _)| key).collect();
        let stopped: Vec<String> = (keys.iter())
            .filter_map(|&key| self.hosting.table().get(key).map(|s| s.name.clone()))
            .collect();
        let Some(pages) = self.archive_space(at, keys, true) else {
            return pending.answer(Err("the person is busy; try again".into()));
        };
        self.editor.message(format!(
            "Agent: {}",
            closed_said(&caller_name, &label, false, pages)
        ));
        self.agent_log("space_close: closed");
        pending.answer(Ok(json!({
            "space": slug,
            "display_name": shown,
            "closed": true,
            "stopped": stopped,
        })));
    }

    /// Answers the calls whose look took longer than [`LOOK_WITHIN`], closing nothing; a
    /// waiting close looks again later. What their thread finds later is dropped.
    fn end_slow_close_looks(&mut self) {
        let closes = &mut self.hosting.tools.closes;
        let slow: Vec<u64> = (closes.looks.iter())
            .filter(|(_, look)| look.started.elapsed() >= LOOK_WITHIN)
            .map(|(&token, _)| token)
            .collect();
        for token in slow {
            let Some(look) = self.hosting.tools.closes.looks.remove(&token) else {
                continue;
            };
            match look.pending {
                Some(pending) => pending.answer(Err(
                    "Claude Code's registry did not answer in time; the space stays open".into(),
                )),
                None => {
                    let closes = &mut self.hosting.tools.closes;
                    if let Some(deferred) = closes
                        .deferred
                        .iter_mut()
                        .find(|d| d.looking == Some(token))
                    {
                        deferred.looking = None;
                        deferred.next_look = Some(Instant::now() + LOOK_AGAIN);
                    }
                    self.wake_after(LOOK_AGAIN);
                    // A registry that never answers ends the wait as one that never says idle.
                    self.drop_closes_past_the_registry();
                }
            }
        }
    }

    /// Drops the looks of calls from connections that went, as `ours` says: their space stays
    /// open. A close that waits for its caller's turn stays: it waits for the session, not
    /// for a connection.
    pub(super) fn drop_close_looks(
        &mut self,
        ours: impl Fn(crate::channel::Connection) -> bool,
        every: bool,
    ) {
        // The channel turned off: the person took every agent's reach back, a waiting close's
        // too.
        if every {
            for gone in std::mem::take(&mut self.hosting.tools.closes.deferred) {
                self.say_close_dropped(&gone, "the agent channel stopped; the space stays open");
            }
        }
        (self.hosting.tools.closes.looks).retain(|_, look| {
            look.pending
                .as_ref()
                .is_none_or(|pending| !ours(pending.connection))
        });
    }
}

/// Whether `now` and `then` hold the same sessions with the same processes, in any order.
fn same_sessions(now: &[(SessionKey, u32)], then: &[(SessionKey, u32)]) -> bool {
    now.len() == then.len() && now.iter().all(|session| then.contains(session))
}
