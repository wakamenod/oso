//! The agent channel on the UI thread (ADR 0085): starting and stopping it at the person's
//! command, asking the person about each connection, and answering the requests of the
//! connections let in, while the person is not in the middle of something.
//!
//! Must not depend on: sockets or threads, which stay behind the channel's requests, or
//! winit.
//!
//! - Nothing runs while a buffer that may hold secrets is shown, while a prompt the person
//!   opened, keys in progress or a composition is open, within [`PERSON_TYPING`] of the
//!   person's last key, or while a question the channel caused is open.
//! - A question the channel caused, the connection's own included, says `Agent:` first, is
//!   answered only from the window, and takes no answer until [`QUIET`] has passed with no
//!   key.
//! - What the channel's commands kill stays in oso's kill ring.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::json;

use oso_core::buffer::BufferId;
use oso_core::command::Reach;
use oso_core::editor::AgentChannel;
use oso_core::minibuffer::PromptId;
use oso_platform::control::Peer;

mod admit;
mod away;
#[cfg(target_os = "macos")]
pub(super) mod borrowers;
mod browser;
mod code;
mod open;
mod picture;
mod rows;
pub(super) mod sites;
pub(super) use open::{
    TOO_LARGE_FOR_THE_AGENT, withhold_agent_sites, withhold_found, withhold_saved,
};
mod questions;
pub(super) use questions::Typed;
mod reads;
mod requests;
mod saving;
mod undoing;
mod waits;

use super::App;
use super::shell::Loop;
use crate::channel::protocol::{Arg, Op};
use crate::channel::{self, Connection, Event, Reply};
use crate::dispatch::Given;
use crate::sessions::bridge::Starts;

/// How long what came in front of the person by itself, or changed there, takes no answer.
pub const QUIET: Duration = Duration::from_millis(500);

/// How often a row that can come many times a second is logged, at most.
const OFTEN: Duration = Duration::from_secs(5);

/// The most bytes of text one connection gives its commands in a minute.
pub const MAX_TEXT_A_MINUTE: usize = 4 << 20;

/// How long after the person's last key the channel runs nothing.
pub const PERSON_TYPING: Duration = Duration::from_secs(1);

/// The verbs of the connection's question, after `y` and `n`, and of a session tool's.
pub(in crate::app) const AGENT_VERBS: [&str; 2] = ["allow", "refuse"];

/// The agent channel's part of the app.
#[derive(Debug, Default)]
pub(super) struct Agent {
    channel: Option<channel::Channel>,
    /// The channel is starting on a thread of its own.
    starting: bool,
    /// The person turned it off while it was starting.
    stop_when_started: bool,
    /// The configuration file, by this name, started it at launch (ADR 0108).
    started_by: Option<String>,
    /// `claude` started it, for its session's bridge (ADR 0121, Q20).
    started_for_a_session: bool,
    /// It is on because `claude` turned it on, so a start that is refused turns it off again
    /// while no session needs it.
    on_for_sessions: bool,
    started: Option<Instant>,
    /// The connections the person let in.
    connected: Vec<Connection>,
    /// What the system said of each connection the person let in, while it is open: an
    /// outside session that asks to move is known by its parent (ADR 0151).
    outside: HashMap<Connection, admit::Outsider>,
    /// The connection that waits for the person, and its question once it is asked.
    asking: Option<Asking>,
    /// The questions the channel's commands caused, with the connection that caused each.
    caused: Vec<(PromptId, Connection)>,
    /// The connection whose question the person answered last, which a question that answer
    /// opens is put down to.
    last_answered: Option<Connection>,
    /// Questions the agent caused whose connection went, or whose channel stopped, which
    /// close as soon as they are innermost: no `y` answers them any more.
    orphaned: Vec<PromptId>,
    /// What was last logged of a kind that can come many times a second, and how many have
    /// come since: reads and waits.
    often: HashMap<&'static str, (Option<Instant>, usize)>,
    /// The channel's run: one more each time it starts, so that nothing of a stopped run
    /// passes for the current one.
    run: u64,
    /// When the agent's question in front came there, if by itself: none of one the person went to.
    came_at: Option<Instant>,
    /// The agent's question the last frame presented showed.
    drawn: Option<PromptId>,
    /// The agent's questions that waited as the last event ended: only the person opens one.
    waited: Vec<PromptId>,
    /// The agent's question innermost as the last event ended, and the newest that waited, told.
    innermost: Option<PromptId>,
    told: Option<PromptId>,
    /// When the person typed in the window.
    typed: questions::Typed,
    /// The files the channel is opening.
    opening: Vec<open::Opening>,
    /// What the echo area says again once the channel is on.
    said: Option<String>,
    /// How many files each connection has opened.
    opened: HashMap<Connection, usize>,
    /// The text each connection has given this minute: since when, and how many bytes.
    inserted: HashMap<Connection, (Instant, usize)>,
    /// Requests whose reply waits for the save their command started (ADR 0108).
    saving: Vec<saving::Saving>,
    /// The request whose reply waits for the undo or the redo its command began (ADR 0119).
    undoing: Option<undoing::Waiting>,
    /// The pictures of the window taken: one at a time, at most two a second (ADR 0259).
    pictures: channel::picture::Pace,
    /// The thread that outlines files (ADR 0350).
    readers: code::Readers,
}

#[derive(Debug)]
struct Asking {
    connection: Connection,
    peer: Peer,
    parent_started: Option<std::time::SystemTime>,
    reply: std::sync::mpsc::Sender<Reply>,
    question: Option<PromptId>,
}

impl App {
    /// Turns the agent channel on for a hosted session's bridge, if it is off, and says so
    /// (ADR 0121, Q20): the person asked for a session whose `oso mcp` needs it.
    pub(super) fn turn_agent_channel_on_for_a_session(&mut self) {
        if self.agent.channel.is_some()
            || self.agent.starting
            || self.restart_holds_the_channel(super::restart::Wanted::Session)
        {
            return;
        }
        self.start_agent_channel();
        self.agent.started_for_a_session = self.agent.starting;
    }

    /// Says `said`, and again once the agent channel has said that it is on, if it comes on now: that would take its
    /// place in the echo area at once.
    #[cfg(unix)]
    pub(super) fn say_over_channel(&mut self, said: String) {
        self.editor.message(said.clone());
        self.agent.said = self.agent.starting.then_some(said);
    }

    /// Turns the agent channel off again after a session's start was refused, if a session's
    /// start turned it on and nothing holds it now: no session runs or starts, and no
    /// connection is let in.
    pub(super) fn turn_agent_channel_off_unless_a_session_needs_it(&mut self, needed: bool) {
        let for_sessions =
            self.agent.on_for_sessions || (self.agent.starting && self.agent.started_for_a_session);
        if for_sessions && !needed && self.agent.connected.is_empty() {
            self.stop_agent_channel();
        }
    }

    /// A connection of the agent channel brought something. What git sees change until the
    /// event ends is the agent's.
    pub(super) fn handle_agent(&mut self, event_loop: &Loop<'_>, request: channel::Request) {
        self.gits.by_agent = true;
        let channel::Request {
            connection,
            event,
            reply,
        } = request;
        if self.is_leaving(event_loop) {
            if let Some(reply) = reply {
                let _ = reply.send(Err("the editor is shutting down".into()));
            }
            return;
        }
        if self.agent.channel.is_none() || connection.run != self.agent.run {
            if let Some(reply) = reply {
                let _ = reply.send(Err(admit::stopped_refusal(self.restart_going()).into()));
            }
            return;
        }
        match event {
            Event::Asks {
                peer,
                parent_started,
            } => {
                let Some(reply) = reply else { return };
                if self.agent.asking.is_some() {
                    let _ = reply.send(Err("another agent waits for the person's answer".into()));
                    return;
                }
                self.agent.asking = Some(Asking {
                    connection,
                    peer,
                    parent_started,
                    reply,
                    question: None,
                });
            }
            // A hosted session's bridge is let in without the question, as that session's
            // (ADR 0121, Q19), and logged as any connection.
            Event::Claims {
                peer,
                session,
                parent_started,
                started,
                above,
            } => {
                let Some(reply) = reply else { return };
                let starts = Starts {
                    process: started,
                    parent: parent_started,
                };
                self.agent_claims(connection, (peer, starts), (&session, above), reply);
            }
            Event::Gone => self.agent_gone(connection),
            Event::Silent => self.agent_log_often("closed connections that sent nothing"),
            Event::Plugin { .. } | Event::PluginLine(_) | Event::PluginFlood => {} // not here
            Event::Op(op) => {
                let Some(reply) = reply else { return };
                if !self.agent.connected.contains(&connection) {
                    let _ = reply.send(Err("the person has not let this connection in".into()));
                    return;
                }
                match op {
                    // These reply later: once the text is copied, or the file shown.
                    Op::Text(of) => self.agent_text(connection, of, reply),
                    Op::Open { path, line } => {
                        self.agent_open(connection, path, line, false, reply)
                    }
                    Op::Diagnostics(of) => self.agent_diagnostics(connection, of, reply),
                    Op::Outline { path } => self.agent_outline(path, reply),
                    Op::Picture { window } => self.agent_picture(connection, window, reply),
                    #[cfg(target_os = "macos")]
                    op if op.is_of_device() => self.agent_on_device(connection, op, reply),
                    // Each replies when it can: at once, after a job, or after the person's
                    // answer and what it started (ADR 0121, step 6).
                    Op::Session(call) => self.session_tool(connection, call, reply),
                    Op::MoveWait => self.move_wait(connection, reply),
                    // This replies once the save its command started has ended, if it started
                    // one, or the undo it began (ADR 0119).
                    Op::Run { name, arg, reach } => {
                        let run = (&*name, arg, reach);
                        self.agent_run_and_reply(event_loop, connection, run, reply);
                    }
                    op => self.agent_reply(connection, op, reply),
                }
            }
        }
    }

    /// Runs a command for the channel and replies: at once, or once the save its command
    /// started has ended, or the undo it began (ADR 0108, ADR 0119).
    fn agent_run_and_reply(
        &mut self,
        event_loop: &Loop<'_>,
        connection: Connection,
        (name, arg, reach): (&str, Option<Arg>, Reach),
        reply: std::sync::mpsc::Sender<Reply>,
    ) {
        let undoing = self.editor.crossing().is_some();
        // The steps an undo asks to cross, as the command bounds them.
        let steps = match &arg {
            Some(Arg::Count(n)) => n.unsigned_abs().clamp(1, crate::commands::MAX_CROSSINGS),
            _ => 1,
        };
        let (ran, saves) = self.agent_run(event_loop, connection, name, arg, reach);
        // An undo that goes on replies once it has ended. One under way before was not this
        // command's: the channel waited for it.
        let Some((reply, ran)) = (if undoing {
            Some((reply, ran))
        } else {
            self.wait_for_undo(connection, reply, (ran, steps))
        }) else {
            return;
        };
        match (ran, saves.as_slice()) {
            (Ok(done), [buffer, ..]) => self.wait_for_save(connection, *buffer, reply, done),
            (ran, _) => {
                let _ = reply.send(ran);
            }
        }
    }

    /// Wakes the loop once `after` has passed, as nothing else may.
    pub(super) fn wake_after(&self, after: Duration) {
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-agent-deadline".into())
            .spawn(move || {
                std::thread::sleep(after);
                waker.send(super::UserEvent::AgentDeadline);
            });
        if let Err(e) = spawned {
            log::warn!("agent channel: cannot start the deadline thread: {e}");
        }
    }

    /// A connection closed, or the channel stopped under it.
    fn agent_gone(&mut self, connection: Connection) {
        self.agent.connected.retain(|&open| open != connection);
        self.agent.outside.remove(&connection);
        self.session_tools_gone(Some(connection));
        self.session_bridge_gone(Some(connection));
        saving::forget_saves_of(&mut self.agent.saving, connection);
        self.forget_undo_of(Some(connection));
        self.orphan_questions(Some(connection));
        self.drop_agent_opens(Some(connection));
        self.agent_browser_gone(Some(connection));
        #[cfg(target_os = "macos")]
        self.device_borrower_gone(Some(connection));
        if self
            .agent
            .asking
            .as_ref()
            .is_some_and(|asking| asking.connection == connection)
        {
            // Open or waiting, it closes: `C-g` would only put it off (ADR 0315).
            let asking = self.agent.asking.take();
            if let Some(question) = asking.and_then(|asking| asking.question) {
                self.editor.withdraw_agent_question(question);
            }
            self.agent_log("an agent left before the person answered");
        } else {
            self.agent_log("an agent left");
        }
        self.request_redraw();
    }

    /// Answers a request of a connection the person let in: a browser method once its page
    /// answered or loaded (ADR 0206, B6a), any other at once.
    fn agent_reply(
        &mut self,
        connection: Connection,
        op: Op,
        reply: std::sync::mpsc::Sender<Reply>,
    ) {
        match op {
            Op::Browser(call) => self.agent_browser(connection, call, reply),
            op => {
                let _ = reply.send(self.agent_op(connection, op));
            }
        }
    }

    /// Answers a request of a connection the person let in.
    fn agent_op(&mut self, connection: Connection, op: Op) -> Reply {
        match op {
            Op::State { buffer_offset } => self.agent_state_for(connection, buffer_offset),
            Op::Screen => self.agent_screen_for(connection),
            Op::Commands => {
                self.agent_log_often("commands");
                Ok(channel::state::commands(
                    self.dispatcher.commands(&self.editor),
                ))
            }
            Op::Cancel => self.cancel_agents_question(connection),
            #[cfg(not(target_os = "macos"))]
            Op::DeviceLook(_) | Op::DeviceAct(_) | Op::DeviceAsk(_) => {
                Err("this oso shows no devices: it is not on a Mac".into())
            }
            #[cfg(target_os = "macos")]
            Op::DeviceLook(_) | Op::DeviceAct(_) | Op::DeviceAsk(_) => Err("not here".into()),
            // Answered where they come in, as they reply later.
            Op::Text(_)
            | Op::Diagnostics(_)
            | Op::Outline { .. }
            | Op::Picture { .. }
            | Op::Browser(_)
            | Op::Open { .. }
            | Op::Run { .. }
            | Op::Session(_)
            | Op::MoveWait => Err("not here".into()),
            // The server refuses it on the channel: only the sessions' socket asks it.
            Op::Permission(_) => Err("not on the agent channel".into()),
        }
    }

    /// Runs a command for the channel, unless the person is in the middle of something.
    /// Returns the reply, and the buffers whose saves it started, which the reply waits for.
    fn agent_run(
        &mut self,
        event_loop: &Loop<'_>,
        connection: Connection,
        name: &str,
        arg: Option<Arg>,
        reach: Reach,
    ) -> (Reply, Vec<BufferId>) {
        // What the channel may never run is said at once, before anything waits.
        if let Err(refused) = self.dispatcher.by_reach(&self.editor, name, reach) {
            self.agent_log(&format!("run: refused: {}", refused.0));
            return (Err(refused.0), Vec::new());
        }
        let away = match self.runs_away(connection, name) {
            Ok(away) => away,
            Err(why) => return (Err(why), Vec::new()),
        };
        if let Some(why) = self.run_waits(name) {
            self.agent_log_often(why);
            return (Err(why.into()), Vec::new());
        }
        self.agent_run_in(event_loop, connection, away, (name, arg.as_ref(), reach))
    }

    /// [`Self::agent_run`], once nothing makes the channel wait.
    pub(super) fn agent_run_now(
        &mut self,
        event_loop: &Loop<'_>,
        connection: Connection,
        name: &str,
        arg: Option<&Arg>,
        reach: Reach,
    ) -> (Reply, Vec<BufferId>) {
        let given = match arg {
            None => Given::Nothing,
            Some(Arg::Count(n)) => Given::Count(*n),
            Some(Arg::Text(text)) => Given::Text(text),
        };
        // What one connection puts in a minute is bounded, as well as what one request does.
        if let Given::Text(text) = given {
            let now = Instant::now();
            let (since, bytes) = self.agent.inserted.entry(connection).or_insert((now, 0));
            if now.duration_since(*since) >= Duration::from_secs(60) {
                (*since, *bytes) = (now, 0);
            }
            if bytes.saturating_add(text.len()) > MAX_TEXT_A_MINUTE {
                let full = "this agent has put in as much text as it may this minute";
                return (Err(full.into()), Vec::new());
            }
            *bytes += text.len();
        }
        let newest = self.editor.prompts().last().map(|prompt| prompt.id());
        let ran = self
            .dispatcher
            .run_for_agent(&mut self.editor, name, given, reach);
        // An ask it made of a language server is the agent's: its answer opens for it.
        self.sync_servers_for(Some(connection));
        let (effects, result) = match ran {
            Ok(ran) => ran,
            Err(refused) => {
                self.agent_log(&format!("run: refused: {}", refused.0));
                return (Err(refused.0), Vec::new());
            }
        };
        // The saves it queued are the agent's, and its reply waits for them (ADR 0108).
        let (saves, not_started) = self.start_agent_saves();
        // What the agent killed stays in oso's ring: never the OS clipboard (ADR 0085).
        drop(self.editor.take_clipboard_write());
        self.note_logging();
        let asked = self.note_caused(newest, connection);
        self.apply(event_loop, effects);
        // A text argument is never logged, only its length.
        let shown_arg = match arg {
            None => String::new(),
            Some(Arg::Count(n)) => format!(" {n}"),
            Some(Arg::Text(text)) => format!(" ({} bytes of text)", text.len()),
        };
        let outcome = match (&result, &asked) {
            (Err(message), _) => format!("failed: {message}"),
            (Ok(()), Some(_)) => "waiting for the person".to_owned(),
            (Ok(()), None) => "ok".to_owned(),
        };
        self.agent_log(&format!("run {name}{shown_arg}: {outcome}"));
        let reply = match (result, asked) {
            (Err(message), _) => Err(message),
            (Ok(()), Some(label)) => Ok(json!({
                "command": name,
                "waiting": format!("waiting for the person: {label}"),
            })),
            (Ok(()), None) => Ok(json!({ "command": name })),
        };
        not_started.map_or((reply, saves), |why| (Err(why.into()), Vec::new()))
    }

    /// Why the channel may run nothing now, if it may not.
    /// Whether `connection` is still let in, with the channel on: what was asked for it may
    /// still happen.
    pub(in crate::app) fn agent_connected(&self, connection: Connection) -> bool {
        self.agent.channel.is_some() && self.agent.connected.contains(&connection)
    }

    /// After each event: starts or stops the channel as the person asked, asks about a
    /// waiting connection once the person is free, takes the answer, and says in the
    /// modeline whether the channel is on.
    pub(super) fn sync_agent(&mut self) {
        match self.editor.take_agent_channel_request() {
            Some(true) => self.start_agent_channel(),
            Some(false) => self.stop_agent_channel(),
            None => {}
        }
        // A session tool's answer is taken first: asking about a connection forgets the last
        // `y`, which may be the person's to the tool's question.
        self.sync_session_tools();
        self.release_calls_after_typing();
        self.ask_about_a_connection();
        self.close_orphaned_questions();
        self.note_agent_questions();
        self.progress_agent_opens();
        self.reply_to_long_saves();
        self.track_follow_up_questions();
        let status = match (&self.agent.channel, self.agent.connected.is_empty()) {
            (None, _) => AgentChannel::Off,
            (Some(_), true) => AgentChannel::On,
            (Some(_), false) => AgentChannel::Connected,
        };
        if self.editor.agent_channel() != status {
            self.editor.set_agent_channel(status);
            self.request_redraw();
        }
    }
}
