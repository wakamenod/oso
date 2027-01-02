//! Starting and stopping the agent channel at the person's command, or at launch as the
//! configuration file says, and asking the person about each connection once they are free
//! (ADR 0085, ADR 0108).
//!
//! Must not depend on: sockets or threads, which stay behind the channel's requests.

use std::time::Instant;

use serde_json::Value;

use oso_core::editor::Editor;
use oso_platform::control::{Peer, PeerProcess};

use super::super::{App, UserEvent};
use super::AGENT_VERBS;
use crate::channel;
use crate::channel::{Connection, Reply};
use crate::sessions::bridge::Starts;
use crate::sessions::hosted::Claim;

/// Whether the question about a connection waits: for a prompt to close, for keys `typing`
/// or a composition, for a jump (ADR 0116), whose keys it would take, for a keyboard
/// macro, as a replay never answers it and a recording would keep the answer, and while `!` or
/// an undo holds the keys, which it would abandon (ADR 0119).
fn question_waits(editor: &Editor, typing: bool) -> bool {
    editor.prompt().is_some()
        || typing
        || editor.jump().is_some()
        || editor.macro_recording()
        || editor.macro_replaying()
        || crate::dispatch::holds_input(editor)
        // A device has the keys: a question would take the next letters (ADR 0357, step 4).
        || editor.device_typed_at().is_some()
}

/// A connection the person let in, as the system named it when it came.
#[derive(Debug, Clone)]
pub(in crate::app) struct Outsider {
    pub(in crate::app) peer: Peer,
    /// When the peer's parent started, read as it connected.
    pub(in crate::app) parent_started: Option<std::time::SystemTime>,
}

impl App {
    /// The connection of `peer` claims to be the bridge of the hosted session `session`: it is
    /// let in unasked if it is, and the server is told. One that would be, but for another
    /// that holds or held the session, asks as any connection, and the person is told.
    pub(super) fn agent_claims(
        &mut self,
        connection: Connection,
        (peer, starts): (Peer, Starts),
        (session, above): (&str, Option<(PeerProcess, Option<std::time::SystemTime>)>),
        reply: std::sync::mpsc::Sender<Reply>,
    ) {
        let (peer, starts) = self.bridge_seen(session, (peer, starts), above);
        // An answer that comes after the server stopped waiting is undone: the server treats
        // the connection as any agent's, which asks the person, and it holds no session.
        let answer = |bridges: bool| reply.send(Ok(serde_json::Value::Bool(bridges))).is_ok();
        let claimed = self.session_bridge(connection, &peer, session, starts, answer);
        let name = |key| (self.hosting.table.get(key)).map(|session| session.name.clone());
        let pid = peer.process.as_ref().map_or(0, PeerProcess::pid);
        match claimed {
            Claim::Holds(key) => {
                self.agent.connected.push(connection);
                if let Some(name) = name(key) {
                    self.agent_log(&format!("pid {pid}: let in as session {name}'s bridge"));
                }
                self.request_redraw();
            }
            Claim::Held(key) => {
                let Some(name) = name(key) else { return };
                let said = format!(
                    "A second process claimed session {name}'s bridge and was not let in unasked"
                );
                self.agent_log(&format!("pid {pid}: {said}"));
                self.editor.message(said);
            }
            // Its question follows: the person is told to say no (ADR 0121, as amended).
            Claim::AnotherBuild(key) => {
                let Some(name) = name(key) else { return };
                let said = format!(
                    "A process not of this oso build claimed session {name}'s bridge: say n, \
                     and if its oso tools fail, end the session and resume it"
                );
                self.agent_log(&format!("pid {pid}: {said}"));
                self.editor.message(said);
            }
            Claim::No => {}
        }
    }

    /// What the system said of `connection`, one the person let in, as it came.
    pub(in crate::app) fn outsider(&self, connection: Connection) -> Option<&Outsider> {
        self.agent.outside.get(&connection)
    }

    /// Starts the channel at launch, as the configuration file called `file` says
    /// (ADR 0108). Each connection still asks the person.
    pub(in crate::app) fn start_agent_channel_as_configured(&mut self, file: &str) {
        self.start_agent_channel();
        if self.agent.starting {
            self.agent.started_by = Some(file.to_owned());
        }
    }

    /// Starts the channel on a thread of its own, as it checks and binds in the file system.
    pub(in crate::app) fn start_agent_channel(&mut self) {
        // Nothing an agent sees or does may reach a restart under way (ADR 0133, T-agent).
        if self.restart_holds_the_channel(crate::app::restart::Wanted::Person) {
            self.editor
                .message("The agent channel starts once the restart is over");
            return;
        }
        self.agent.stop_when_started = false;
        if self.agent.channel.is_some() || self.agent.starting {
            // Asked for by the person or the configuration: no refused session start turns
            // it off any more.
            self.agent.on_for_sessions = false;
            self.agent.started_for_a_session = false;
            self.editor.message("The agent channel is on already");
            return;
        }
        self.agent.started_by = None;
        self.agent.started_for_a_session = false;
        self.agent.on_for_sessions = false;
        self.agent.run += 1;
        let run = self.agent.run;
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-agent-start".into())
            .spawn(move || {
                let send = waker.clone();
                let started =
                    channel::start(run, move |request| send.send(UserEvent::Agent(request)));
                waker.send(UserEvent::AgentStarted(started));
            });
        match spawned {
            Ok(_) => self.agent.starting = true,
            Err(e) => self
                .editor
                .error(format!("The agent channel did not start: {e}")),
        }
    }

    /// The channel's thread started it, or could not.
    pub(in crate::app) fn agent_started(&mut self, started: std::io::Result<channel::Channel>) {
        self.agent.starting = false;
        let started_by = self.agent.started_by.take();
        let for_a_session = std::mem::take(&mut self.agent.started_for_a_session);
        let stayed = self.take_restart_stayed();
        let said = self.agent.said.take();
        if std::mem::take(&mut self.agent.stop_when_started) {
            return;
        }
        match started {
            Ok(channel) => {
                self.agent.channel = Some(channel);
                self.agent.started = Some(Instant::now());
                self.agent_log("the agent channel is on");
                if for_a_session {
                    self.agent.on_for_sessions = true;
                    self.editor.message(
                        "Agent channel on for the session's oso tools: any other agent asks you first",
                    );
                } else {
                    let on = match started_by {
                        Some(file) => format!("Agent channel on, as {file} says"),
                        None => "Agent channel on".to_owned(),
                    };
                    self.editor
                        .message(format!("{on}: each agent asks you first"));
                }
                if let Some(said) = said {
                    self.editor.echo(said);
                }
                // A restart that waits says so again, and one that stayed why: the echo area
                // shows that, not the channel.
                self.say_restart_again(stayed);
            }
            Err(e) => {
                log::warn!("the agent channel did not start: {e}");
                self.editor
                    .error(format!("The agent channel did not start: {e}"));
            }
        }
    }

    /// Whether the channel is starting: its thread has not said how that went.
    pub(in crate::app) fn agent_channel_starting(&self) -> bool {
        self.agent.starting
    }

    /// Whether the channel is on, or starting.
    pub(in crate::app) fn agent_channel_on(&self) -> bool {
        self.agent.channel.is_some() || self.agent.starting
    }

    /// Whether the channel is on, or starting, only for hosted sessions' oso tools, as a
    /// session's start turned it on (ADR 0121, Q20), not at the person's word.
    pub(in crate::app) fn agent_channel_for_sessions(&self) -> bool {
        self.agent.on_for_sessions || (self.agent.starting && self.agent.started_for_a_session)
    }

    /// Stops the channel for `oso-restart`: a request it had not handed on is answered that it
    /// did not run, so that `oso mcp` holds it for the instance that takes over (ADR 0281).
    pub(in crate::app) fn stop_agent_channel_for_restart(&mut self) {
        if let Some(channel) = &self.agent.channel {
            channel.restarting();
        }
        self.stop_agent_channel();
    }

    pub(in crate::app) fn stop_agent_channel(&mut self) {
        self.agent.on_for_sessions = false;
        if self.agent.starting {
            self.agent.stop_when_started = true;
            self.editor.message("Agent channel off");
            return;
        }
        let Some(channel) = self.agent.channel.take() else {
            self.editor.message("The agent channel is off already");
            return;
        };
        drop(channel);
        if let Some(asking) = self.agent.asking.take() {
            let _ = asking
                .reply
                .send(Err("the person turned the agent channel off".into()));
            if let Some(question) = asking.question {
                self.editor.withdraw_agent_question(question);
            }
        }
        self.agent.connected.clear();
        self.agent.outside.clear();
        self.session_tools_gone(None);
        self.session_bridge_gone(None);
        self.forget_undo_of(None);
        self.orphan_questions(None);
        self.drop_agent_opens(None);
        self.agent_browser_gone(None);
        #[cfg(target_os = "macos")]
        self.device_borrower_gone(None);
        self.agent.opened.clear();
        self.agent_log("the agent channel is off");
        self.editor.message("Agent channel off");
    }

    /// Whether a connection waits for the person's answer, or to be asked.
    pub(in crate::app) fn agent_asks(&self) -> bool {
        self.agent.asking.is_some()
    }

    /// Whether a question the agent causes may open now: no connection waits to be asked
    /// about, and the person is free as the connection's question needs them to be.
    pub(in crate::app) fn agent_question_may_open(&self) -> bool {
        // One of the agent's questions waits for the person at a time (ADR 0315).
        !self.agent_asks() && !self.person_busy() && self.editor.waiting_prompts().is_empty()
    }

    /// Whether a question an agent causes must wait: a prompt is open, keys or a jump are under
    /// way, a keyboard macro is recorded or replayed, a menu is open (ADR 0117) or the input
    /// method composes.
    pub(in crate::app) fn person_busy(&self) -> bool {
        question_waits(
            &self.editor,
            // A question the channel causes waits for an open menu to close too (ADR 0117).
            self.dispatcher.keys_in_progress()
                || self.terminals.button_held()
                || self.dispatcher.menu_open()
                || self.composing(),
        )
    }

    /// The question `id` the agent caused lost its connection: it closes once innermost, and
    /// no `y` answers it any more.
    pub(in crate::app) fn orphan_agent_question(&mut self, id: oso_core::minibuffer::PromptId) {
        self.agent.orphaned.push(id);
    }

    /// Asks about the waiting connection once the person is not busy, and takes their answer
    /// once its question has closed.
    pub(super) fn ask_about_a_connection(&mut self) {
        let Some(asking) = &self.agent.asking else {
            return;
        };
        match asking.question {
            None => {
                if self.person_busy() {
                    return;
                }
                let label = channel::question::connection(&asking.peer);
                let Ok(id) = self
                    .editor
                    .ask_for_agent(label, "agent-channel-allow", AGENT_VERBS)
                else {
                    return;
                };
                if let Some(asking) = &mut self.agent.asking {
                    asking.question = Some(id);
                }
                self.request_redraw();
            }
            Some(id) => {
                if self.editor_asks(id) {
                    return;
                }
                let Some(asking) = self.agent.asking.take() else {
                    return;
                };
                let pid = asking.peer.process.as_ref().map(PeerProcess::pid);
                let who = pid.map_or_else(|| "an agent".to_owned(), |pid| format!("pid {pid}"));
                if self.editor.take_agent_allowed() {
                    let _ = asking.reply.send(Ok(Value::Null));
                    self.agent.connected.push(asking.connection);
                    let outsider = Outsider {
                        peer: asking.peer,
                        parent_started: asking.parent_started,
                    };
                    self.agent.outside.insert(asking.connection, outsider);
                    self.agent_log(&format!("{who}: let in"));
                } else {
                    let _ = asking
                        .reply
                        .send(Err(channel::REFUSED_BY_THE_PERSON.into()));
                    self.agent_log(&format!("{who}: refused"));
                }
            }
        }
    }
}

/// What a request that reached the UI once the channel had stopped is answered: as one
/// `oso-restart` stopped short, if a restart is going, so that `oso mcp` holds it for the
/// instance that takes over (ADR 0281, section 5); else that the channel stopped. It did not
/// run either way.
pub(super) fn stopped_refusal(restart_going: bool) -> &'static str {
    if restart_going {
        crate::channel::wire::RESTARTING
    } else {
        "the agent channel stopped"
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, MacroEvent};
    use oso_core::jump::Kind;

    use super::{question_waits, stopped_refusal};

    #[test]
    fn a_request_caught_by_a_restarts_stop_is_answered_as_the_bridge_holds_it() {
        assert_eq!(
            stopped_refusal(true),
            crate::channel::wire::RESTARTING,
            "held for the new instance"
        );
        assert_eq!(stopped_refusal(false), "the agent channel stopped");
    }

    #[test]
    fn the_question_about_a_connection_waits_for_a_keyboard_macro() {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", ""));
        assert!(!question_waits(&editor, false));
        assert!(question_waits(&editor, true));
        editor.macro_start().unwrap();
        assert!(question_waits(&editor, false), "while recording");
        editor.macro_record([MacroEvent::Text {
            text: "y".into(),
            commit: false,
        }]);
        editor.macro_end().unwrap();
        assert!(!question_waits(&editor, false));
        editor.macro_call(None).unwrap();
        assert!(question_waits(&editor, false), "while replaying");
        editor.macro_stop(None);
        assert!(!question_waits(&editor, false));
    }

    #[test]
    fn a_question_waits_while_a_device_has_the_keys() {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", ""));
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
        editor.show(id);
        assert!(!question_waits(&editor, false));
        editor.give_device_keys();
        assert!(question_waits(&editor, false));
        editor.take_device_keys_back();
        assert!(!question_waits(&editor, false));
    }

    #[test]
    fn the_question_about_a_connection_waits_for_an_undo_under_way() {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", ""));
        crate::channel::state::begin_a_large_undo(&mut editor);
        assert!(question_waits(&editor, false));
        editor.cancel_crossing();
        assert!(!question_waits(&editor, false));
    }

    #[test]
    fn the_question_about_a_connection_waits_for_a_jump() {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "ab ab"));
        assert!(editor.jump_begin(Kind::Char, false));
        assert!(question_waits(&editor, false));
        editor.quit();
        assert!(editor.jump().is_none());
        assert!(!question_waits(&editor, false));
    }
}
