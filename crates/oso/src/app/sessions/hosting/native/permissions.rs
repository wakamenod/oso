//! A native session's permission questions in the app (ADR 0165, step 2; ADR 0195): each request
//! that comes on the session's own stream, put to the person once its call is found there, and
//! answered on the session's standard input; and the sessions' socket, listened on while a native
//! session runs or starts, on which only a running native session's bridge is let in, for its
//! early claim alone. The queue itself is `sessions::native::asks`.
//!
//! Must not depend on: the sockets' threads, which stay behind the channel's requests, or how a
//! frame is drawn. The socket is started on a thread of its own, as it binds in the file system.
//!
//! - What comes on the stream, and how an answer is written, is `stdio`'s.
//!
//! - What the person is asked about is the call as the stream has it, by its id and tool, and
//!   only if the request's input says the same of it: nothing a request says is drawn unless
//!   the stream says it too, but what only the request carries: an `ExitPlanMode`'s plan, and
//!   the fields the stream's reading of a call leaves out (a description, an edit's strings, a
//!   question's text). A call, questions and a plan are asked in their session's conversation, by a
//!   block and the line (ADR 0182, ADR 0353, `request`); all are withheld from agents, and answered
//!   only from the window, once a frame showed it (ADR 0315, "A going takes no wait").
//! - A call's block, a question's and a plan's are made on the stream's reader thread, as a change
//!   is compared for a call and questions over their bounds are denied unasked.
//! - Each session shows one request at a time; while one waits,
//!   its session is `needs input` with reason `permission`, `question` or `plan`.
//! - The session ending denies: nothing runs unless the person said `y`, or answered the
//!   questions, or the space's orchestrator the person let answer that tool allowed it, once,
//!   with `session_answer` (ADR 0186), or someone answered it on claude.ai, which oso sees as
//!   the CLI's cancel.
//! - The request shown is listed to its space's orchestrator, by `sessions::native::stand_in`'s
//!   rules (ADR 0186), and to no other agent. A second process that claims a session's slot,
//!   as a command the session runs can, is told no, and the person is told.

use std::sync::mpsc::Sender;
use std::time::Instant;

mod answer;
pub(in crate::app::sessions::hosting::native) mod names;
mod orchestrator;
mod plugin;
pub(in crate::app::sessions::hosting::native) mod request;
mod sight;
mod stdio;
mod worded;

pub(in crate::app) use answer::RequestWaits;
pub(super) use answer::Writing;
use oso_core::buffer::BufferId;
use oso_platform::control::Peer;
pub(super) use request::to_end;
use serde_json::Value;
use stdio::Gone;
pub(super) use stdio::{Asking, split};

use crate::app::{App, UserEvent};
use crate::channel::{self, Connection, Event, Reply};
use crate::sessions::bridge::Starts;
use crate::sessions::hosted::Claim;
use crate::sessions::identity::SessionId;
use crate::sessions::native::asks::{Ask, Asks, Denied, Look, Made, Outcome, RequestId};
use crate::sessions::native::request::Subagent;

use crate::sessions::driver::Driver;
use crate::sessions::driver::event::ask::{self, Row};
use crate::sessions::driver::event::call::{Kind, ToolInput};
use crate::sessions::native::rows::Tool;
use crate::sessions::start::opencode::Listening;
use crate::sessions::state::{Reason, Target};
use crate::sessions::worker::SessionKey;

/// What a call's row says, after `denied: `, and the echo area, once the CLI stopped
/// waiting for the person's answer: it cancelled the call, ended its bridge or gave the call its
/// result (ADR 0165, part 2).
const STOPPED: &str = "Claude Code stopped waiting before you answered";
/// The same of a session on opencode, which withdraws a message's other requests after a denial.
const STOPPED_ON_OPENCODE: &str = "opencode stopped waiting before you answered";

/// How oso says that it declined a question of opencode's unasked, which ends the turn; why follows.
pub(super) const QUESTION_DECLINED: &str = "oso declined opencode's question, and its turn ended";

/// What the CLI is told when the person says no.
const DENIED: &str = "The person denied this call in oso.";

/// The sessions' socket and the questions asked on it.
#[derive(Debug, Default)]
pub(in crate::app) struct Permissions {
    socket: Option<channel::Channel>,
    starting: bool,
    /// The starts that wait for the socket (ADR 0341).
    awaited: Vec<Sender<Result<std::path::PathBuf, String>>>,
    /// Counted up each time the socket starts, so that nothing of a stopped run passes for a
    /// connection of the next.
    run: u64,
    /// The last run given to a listener, this oso's own or of a name it has.
    runs: u64,
    /// The sockets under the names of osos that have gone.
    names: names::Names,
    asks: Asks,
    /// When the loop is woken next to deny a request whose call has not shown.
    wake_at: Option<Instant>,
    /// What each session's request that waits shows, as drawn.
    requests: request::Requests,
    /// Whether the person can see oso's window.
    sight: sight::Sight,
    /// Where an answer to a request may come from now, and since when.
    current: Option<answer::Current>,
    /// The tiled buffer selected as that was last looked at, and when: point moved if it is another.
    selected: Option<(BufferId, Instant)>,
    /// Whether a prompt an agent opened is open, and when the last one closed.
    agents_prompt: bool,
    agents_prompt_closed: Option<Instant>,
    /// What the person writes in the minibuffer for a request, once `N` asked, and the
    /// request it is for.
    writing: Option<(Writing, RequestId)>,
    /// The plans being edited before they are approved (part 3d).
    plans: answer::Plans,
    /// oso's plugins in the sessions' processes (ADR 0341, section 10).
    pub(super) plugins: plugin::Plugins,
}

impl Permissions {
    /// Tells each start that waits for the socket where it is, or why it did not start.
    fn tell_awaited(&mut self, said: &Result<std::path::PathBuf, String>) {
        for start in self.awaited.drain(..) {
            // A start given up meanwhile hears nothing.
            let _ = start.send(said.clone());
        }
    }

    /// Whether a request of session `key`'s waits.
    pub(super) fn waits(&self, key: SessionKey) -> bool {
        self.asks.shown(key).is_some()
    }
}

impl App {
    /// Whether native session `key` asks the person now: a request shown, a plan's edit among
    /// them (part 3d).
    pub(in crate::app) fn native_asks_person(&self, key: SessionKey) -> bool {
        self.hosting.natives.permissions.asks.shown(key).is_some()
    }

    /// The CLI's ids of native session `key`'s requests that wait for an answer, shown or not,
    /// the oldest first.
    pub(in crate::app) fn native_open_requests(&self, key: SessionKey) -> Vec<String> {
        let asks = self.hosting.natives.permissions.asks.of(key);
        asks.map(|ask| ask.request_id.clone()).collect()
    }

    /// Starts the sessions' socket on a thread of its own, unless it runs or starts: a native
    /// session's bridge asks there, with the agent channel off or on.
    pub(super) fn start_sessions_socket(&mut self) {
        let permissions = &mut self.hosting.natives.permissions;
        if permissions.socket.is_some() || permissions.starting {
            return;
        }
        permissions.runs += 1;
        permissions.run = permissions.runs;
        // Ids count on from oso's start, a thousand to the millisecond, so that an id an
        // orchestrator kept from an instance before never names one of this (ADR 0186).
        let start = super::super::super::hosting::now_ms().saturating_mul(1000);
        permissions.asks.ids_after(start);
        let run = permissions.run;
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-session-socket-start".into())
            .spawn(move || {
                let send = waker.clone();
                let started = channel::start_sessions(run, move |request| {
                    send.send(UserEvent::SessionSocket(request))
                });
                waker.send(UserEvent::SessionSocketStarted(started));
            });
        match spawned {
            Ok(_) => permissions.starting = true,
            Err(e) => {
                log::warn!("native sessions: cannot start the sessions' socket: {e}");
                permissions.tell_awaited(&Err(e.to_string()));
            }
        }
    }

    /// The sessions' socket for a start that needs it, which this starts if it does not run.
    pub(super) fn sessions_socket(&mut self) -> Listening {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.hosting.natives.permissions.awaited.push(sender);
        self.start_sessions_socket();
        let permissions = &mut self.hosting.natives.permissions;
        if let Some(path) = (permissions.socket.as_ref()).map(|socket| socket.path().to_owned()) {
            permissions.tell_awaited(&Ok(path));
        }
        Listening(receiver)
    }

    /// The sessions' socket started, or could not: its sessions' calls that would ask are
    /// then denied, and the person told once. One no session needs any more stops at once.
    pub(in crate::app) fn sessions_socket_started(
        &mut self,
        started: std::io::Result<channel::Channel>,
    ) {
        self.hosting.natives.permissions.starting = false;
        match started {
            Ok(socket) => {
                let permissions = &mut self.hosting.natives.permissions;
                permissions.tell_awaited(&Ok(socket.path().to_owned()));
                permissions.socket = Some(socket);
            }
            Err(e) => {
                (self.hosting.natives.permissions).tell_awaited(&Err(e.to_string()));
                log::warn!("native sessions: the sessions' socket did not start: {e}");
                self.editor.error(format!(
                    "Native sessions cannot ask you about their calls, which are denied: {e}"
                ));
            }
        }
        self.sync_sessions_socket();
    }

    /// After each event: the sessions' socket stops once no native session runs or starts.
    pub(super) fn sync_sessions_socket(&mut self) {
        self.sync_names();
        let natives = &self.hosting.natives;
        if natives.permissions.socket.is_none() {
            return;
        }
        let needed = (natives.map.iter()).any(|(key, native)| {
            native.stream.is_some()
                || self.hosting.starting.contains_key(key)
                || natives.resuming.adopting.takes(*key)
        });
        if needed {
            return;
        }
        // Dropping it closes every connection and removes the socket, on a thread.
        let permissions = &mut self.hosting.natives.permissions;
        permissions.socket = None;
        permissions.plugins.all_gone(Instant::now());
        self.hosting.table.permission_bridges_gone();
    }

    /// A connection of the sessions' socket brought something: a bridge's claim, or its end.
    pub(in crate::app) fn handle_session_socket(&mut self, request: channel::Request) {
        let channel::Request {
            connection,
            event,
            reply,
        } = request;
        let permissions = &self.hosting.natives.permissions;
        let own = permissions.socket.is_some() && connection.run == permissions.run;
        if !own && !permissions.names.hears(connection.run) {
            if let Some(reply) = reply {
                let _ = reply.send(Err("the sessions' socket stopped".into()));
            }
            return;
        }
        match (event, reply) {
            (
                Event::Claims {
                    peer,
                    session,
                    parent_started,
                    started,
                    above,
                },
                Some(reply),
            ) => {
                let starts = Starts {
                    process: started,
                    parent: parent_started,
                };
                let (peer, starts) = self.bridge_seen(&session, (peer, starts), above);
                self.permission_claim(connection, &peer, (&session, starts), reply);
            }
            (
                Event::Plugin {
                    peer,
                    first,
                    say,
                    parent_started,
                    started,
                    above,
                },
                Some(reply),
            ) => {
                let starts = Starts {
                    process: started,
                    parent: parent_started,
                };
                let above = above.map(|(process, _)| process.pid());
                self.plugin_came(connection, (&peer, starts, above), (&first, say), &reply);
            }
            (Event::PluginLine(line), _) => self.plugin_said(connection, &line),
            (Event::PluginFlood, _) => self.plugin_flooded(connection),
            (Event::Gone, _) => {
                let plugins = &mut self.hosting.natives.permissions.plugins;
                plugins.gone(connection, Instant::now());
                self.hosting.table.permission_bridge_gone(connection);
            }
            (_, Some(reply)) => {
                let _ = reply.send(Err(
                    "the sessions' socket takes only a bridge's claim: a native session's requests come on its own stream".into(),
                ));
            }
            (_, None) => {}
        }
    }

    /// Lets `connection` in if it is a running native session's bridge, as a terminal
    /// session's bridge is let into the channel (ADR 0121). A second claimant of a session
    /// that holds one already is told no, and the person is told.
    fn permission_claim(
        &mut self,
        connection: Connection,
        peer: &Peer,
        (claim, starts): (&str, Starts),
        reply: Sender<Reply>,
    ) {
        let answer = |admitted: bool| reply.send(Ok(Value::Bool(admitted))).is_ok();
        let Some(id) = SessionId::parse(claim) else {
            answer(false);
            return;
        };
        self.refresh_running_children();
        let claimed = (self.hosting.table).answer_permission_claim(
            connection,
            peer,
            Some(&id),
            starts,
            answer,
        );
        let name = |key| (self.hosting.table.get(key)).map(|session| session.name.clone());
        match claimed {
            Claim::Holds(key) => {
                if let Some(name) = name(key) {
                    self.agent_log(&format!("session {name}'s bridge may ask permission"));
                }
            }
            Claim::Held(key) => {
                let Some(name) = name(key) else { return };
                let said = format!(
                    "A second process claimed session {name}'s permission bridge and was refused"
                );
                self.agent_log(&said);
                self.editor.message(said);
            }
            Claim::AnotherBuild(key) => {
                let Some(name) = name(key) else { return };
                let said = format!(
                    "A process not of this oso build claimed session {name}'s permission bridge \
                     and was refused: if its oso tools fail, end the session and resume it"
                );
                self.agent_log(&said);
                self.editor.message(said);
            }
            Claim::No => {}
        }
    }

    /// Native session `key` ended, or its buffer went: what it asked is dropped.
    pub(super) fn drop_permissions_of(&mut self, key: SessionKey) {
        let gone = (self.hosting.natives.permissions.asks).remove_where(|ask| ask.key == key);
        for ask in gone {
            self.drop_ask(ask, Gone::Unasked);
        }
    }

    /// After each event, before the agent channel's questions, and after each batch of a
    /// native session's stream: finds the waiting requests' calls, denies those that cannot be
    /// asked, and shows each found one.
    pub(in crate::app) fn sync_permissions(&mut self) {
        self.note_agents_prompt();
        if self.hosting.natives.permissions.asks.is_empty() {
            return;
        }
        self.look_for_calls();
        self.show_asked();
        self.wake_for_permissions();
    }

    /// Finds each request's call in its session's rows, and denies those that cannot be asked.
    fn look_for_calls(&mut self) {
        // Taken out while the rows are looked at, and put back.
        let mut asks = std::mem::take(&mut self.hosting.natives.permissions.asks);
        let (natives, table) = (&self.hosting.natives, &self.hosting.table);
        let outcomes = asks.look(Instant::now(), |ask| {
            let Some(native) = natives.map.get(&ask.key) else {
                return Look::Gone;
            };
            let Some(tool) = native.rows.waiting_call(&ask.call.tool_use_id) else {
                return Look::NotWaiting;
            };
            if tool.name != ask.call.tool_name {
                return Look::NotWaiting;
            }
            if ask.asked.is_some() {
                return Look::Waits;
            }
            let same = match ask.row {
                Row::ByActs => says_the_same(tool, ask.acts.as_deref().map(|acts| &acts.input)),
                Row::Compared { same } => same,
            };
            if !same {
                return Look::Differs;
            }
            if table.get(ask.key).is_none() {
                return Look::Gone;
            }
            if !matches!(ask.made, Made::Nothing) {
                let subagent = native.rows.subagent_of(tool);
                return Look::Made(subagent.map(|subagent| Subagent {
                    task: subagent.task.or_else(|| ask.task.clone()),
                }));
            }
            Look::Unreadable
        });
        self.hosting.natives.permissions.asks = asks;
        if outcomes.iter().any(|o| matches!(o, Outcome::Found(_))) {
            self.say_calls_wait();
        }
        for outcome in outcomes {
            match outcome {
                // A session showing one already waits for it: a later call waits behind it.
                Outcome::Found(key)
                    if self.hosting.natives.permissions.asks.shown(key).is_some() => {}
                Outcome::Found(key) => {
                    let kind = (self.hosting.natives.permissions.asks.unshown())
                        .find(|ask| ask.key == key)
                        .map_or(Kind::Other, |ask| ask.kind);
                    self.tell_tracker(key, waits_for(kind));
                }
                // Shown, its call got its result: the CLI stopped waiting for the answer.
                Outcome::Denied(ask, why, _) if ask.shown.is_some() => {
                    let gone = match why {
                        Denied::NoLonger => Gone::Stopped,
                        _ => Gone::Unasked,
                    };
                    self.drop_ask(*ask, gone);
                }
                Outcome::Denied(ask, why, found) => {
                    if found {
                        self.call_waits(ask.key, &ask.call.tool_use_id, false);
                        self.tell_tracker(ask.key, Target::Working);
                    }
                    self.say_unreadable(&ask, why);
                    // One whose call got its result is no longer waited for.
                    if why != Denied::NoLonger {
                        let said = denial(why);
                        self.write_answer(
                            ask.key,
                            ask.from,
                            &ask.request_id,
                            ask::Reply::Deny(said.into_owned()),
                        );
                    }
                }
            }
        }
    }

    /// Says that `ask` was denied unasked, as oso could not read what it asks: on its call's row and
    /// in the echo area, in oso's words.
    fn say_unreadable(&mut self, ask: &Ask, why: Denied) {
        let row = match why {
            Denied::Unasked(why) => why.words(),
            Denied::Unreadable => {
                let what = match ask.kind {
                    Kind::Plan => "its plan",
                    Kind::Question => "its questions",
                    _ => "what it asks",
                };
                format!("oso could not read {what}")
            }
            // No row of the call can say it: there is none, or it shows another call.
            Denied::NotFound => {
                return self.refused_unasked(ask.key, "its call did not show in the conversation");
            }
            Denied::Differs => {
                return self.refused_unasked(ask.key, "its call shows another input");
            }
            Denied::Gone => {
                return log::warn!("native sessions: a request with no buffer to show it");
            }
            Denied::NoLonger => return,
        };
        log::warn!("native sessions: a request refused unasked: {row}");
        let name = (self.hosting.table.get(ask.key)).map_or_else(String::new, |s| s.name.clone());
        let on_opencode = self.hosting.natives.driver(ask.key) == Some(Driver::Opencode);
        let said = if on_opencode && ask.kind == Kind::Question {
            self.declined_unasked(ask.key, &row);
            format!("Session {name}: {QUESTION_DECLINED}: {row}")
        } else {
            format!("A request of session {name} was denied: {row}")
        };
        self.editor.message(said);
        if let Some(native) = self.hosting.natives.map.get_mut(&ask.key) {
            let change = native.rows.denied(&ask.call.tool_use_id, &row);
            super::draw(&mut self.editor, native, change);
        }
        self.request_redraw();
    }

    /// Each call found to wait for the person says so on its row.
    fn say_calls_wait(&mut self) {
        let asks = &self.hosting.natives.permissions.asks;
        let asked: Vec<(SessionKey, String)> = (asks.asked())
            .map(|(key, id)| (key, id.to_owned()))
            .collect();
        let plans: Vec<_> = asks.plans().collect();
        for (key, id, lines) in plans {
            if let Some(native) = self.hosting.natives.map.get_mut(&key)
                && let Some(change) = native.rows.plan_of(&id, lines)
            {
                super::draw(&mut self.editor, native, Some(change));
            }
        }
        for (key, id) in asked {
            self.call_waits(key, &id, true);
        }
    }

    /// The row of session `key`'s call `id` says that it waits for the person, or no more.
    fn call_waits(&mut self, key: SessionKey, id: &str, waiting: bool) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let changes = native.rows.waits(id, waiting);
        if !changes.is_empty() {
            super::draw(&mut self.editor, native, changes);
            self.request_redraw();
        }
    }

    /// Wakes the loop when the first request whose call has not shown is to be denied, once:
    /// a request does not start a timer of its own.
    fn wake_for_permissions(&mut self) {
        let now = Instant::now();
        let permissions = &mut self.hosting.natives.permissions;
        if permissions.wake_at.is_some_and(|at| at <= now) {
            permissions.wake_at = None;
        }
        let Some(deadline) = permissions.asks.deadline() else {
            return;
        };
        if permissions.wake_at.is_some_and(|at| at <= deadline) {
            return;
        }
        permissions.wake_at = Some(deadline);
        self.wake_after(deadline.saturating_duration_since(now));
    }
}

/// The state a session waits in while its call, which does what `kind` says, is asked about.
fn waits_for(kind: Kind) -> Target {
    Target::NeedsInput(match kind {
        Kind::Question => Reason::Question,
        Kind::Plan => Reason::Plan,
        _ => Reason::Permission,
    })
}

/// Whether the request's `sent` says of the call what the stream's `tool` does: the same
/// target, as its driver reads both the same way. A request with no input, as its input was too large
/// to send, says the same only of a call whose input the stream found too large too. A plan's stream
/// carries no plan (measured of `ExitPlanMode`): its id and tool are the match.
pub(super) fn says_the_same(tool: &Tool, sent: Option<&ToolInput>) -> bool {
    if tool.kind == Kind::Plan {
        return sent.is_some();
    }
    let Some(sent) = sent else {
        return tool.input.cut;
    };
    let kept = &tool.input;
    (sent.path == kept.path && sent.text == kept.text)
        && (sent.agent == kept.agent && sent.to == kept.to && sent.items == kept.items)
}

/// What the CLI is told of a request denied unasked.
fn denial(why: Denied) -> std::borrow::Cow<'static, str> {
    let said = match why {
        Denied::NotFound => "Denied: oso found no such call waiting in the session's stream.",
        Denied::NoLonger => "Denied: the call was no longer waiting when oso could ask.",
        Denied::Differs => {
            "Denied: the call oso was asked about is not the one the session's stream shows."
        }
        Denied::Unreadable => "Denied: oso could not read what the call asks the person.",
        Denied::Unasked(why) => {
            return format!("Denied: oso did not ask the person, as {}.", why.words()).into();
        }
        Denied::Gone => "Denied: oso could not ask the person.",
    };
    said.into()
}

#[cfg(test)]
mod tests;
