//! A native session's requests on its own stream in the app (ADR 0195): a call's request taken
//! into the queue, what oso answers unasked, the CLI's cancels, and each answer written through
//! the session's writer, once, to the process that asked; and how a request that was not answered
//! here goes.
//!
//! Must not depend on: the stream's threads, or how a frame is drawn; the stream's reader made
//! each call's block, and its writer makes each answer's line.
//!
//! - An answer names the id the CLI gave, once, through the session's writer, and only while the
//!   process that asked runs: never for an id it did not give, a second time, or after it
//!   cancelled it. None carries `toolUseID` (`wire::permission`).
//! - The CLI's cancel of a request closes it at once, unanswered: its call's row says
//!   [`ELSEWHERE`] while the session is marked connected (ADR 0181), and that the CLI stopped
//!   waiting otherwise; an interrupt oso sent closes it with the interrupt's words.
//! - A request oso cannot read but by its id is denied at once, saying why; one of another kind
//!   than a call's is refused at once; one with no id is a row that says so.
//! - A request the CLI marks as needing the person, for a tool other than a question or a plan,
//!   is denied unasked, unless the auto mode's classifier handed it over (Q5 (a)).

use std::time::Instant;

use serde_json::Value;

use super::STOPPED;
use crate::app::App;
use crate::channel::protocol::permission;
use crate::sessions::driver::claude::wire::Event as Line;
use crate::sessions::driver::claude::wire::permission::Request;
use crate::sessions::driver::event::ask::About;
use crate::sessions::driver::event::call::Kind;
use crate::sessions::native::asks::{Ask, Given, Process, Refused, RequestId};
use crate::sessions::state::Target;
use crate::sessions::stream::{Requested, Stream};
use crate::sessions::worker::SessionKey;

/// What a call's row says, after `denied: `, once someone answered it on claude.ai: the CLI
/// cancelled it while the session was marked connected (ADR 0195, Q3 (a)).
pub(super) const ELSEWHERE: &str = "answered on claude.ai";

/// How a request that was not answered here goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gone {
    /// oso could not ask: its session or its process went. The CLI, if it still waits, is
    /// denied.
    Unasked,
    /// The CLI stopped waiting: its call got its result. Nothing is written.
    Stopped,
    /// The CLI cancelled it. Nothing is written.
    Cancelled,
    /// The CLI gave its id again: it is denied, once.
    Twice,
}

impl App {
    /// Native session `key`'s process asked about a call, as `requested` reads it: kept until it
    /// is found, asked and answered; or denied at once (ADR 0195).
    pub(in crate::app) fn native_asked(&mut self, key: SessionKey, requested: Requested) {
        // Its process, as the reader read it: the session's stream may not be here yet.
        let Requested { asked, made, pid } = requested;
        if !self.hosting.natives.map.contains_key(&key) {
            return;
        }
        let from = Process(pid);
        let asks = &mut self.hosting.natives.permissions.asks;
        if asked.unaskable() {
            if asks.given(from, &asked.request_id) {
                let why = "oso cannot show this tool's question";
                self.say_denied(key, &asked.call.tool_use_id, why);
                let said = format!("Denied: oso did not ask the person, as {why}.");
                self.write_answer(key, from, &asked.request_id, permission::deny(&said));
            }
            return;
        }
        let ask = Ask {
            id: RequestId::default(),
            request_id: asked.request_id,
            from,
            key,
            call: asked.call,
            kind: asked.about.kind(),
            plan: match asked.about {
                About::Plan(plan) => plan,
                About::Call { .. } | About::Questions(_) => None,
            },
            input: asked.input,
            person_only: asked.person_only,
            came: Instant::now(),
            made,
            asked: None,
            shown: None,
        };
        match asks.take(ask) {
            Given::Taken => self.sync_permissions(),
            Given::Refused(refused, ask) => {
                let why = match refused {
                    Refused::Many => {
                        "Denied: too many of this session's calls wait for the person."
                    }
                    Refused::Again => "Denied: oso was asked about this call already.",
                };
                self.write_answer(key, from, &ask.request_id, permission::deny(why));
            }
            Given::Twice(gone) => self.drop_ask(*gone, Gone::Twice),
            Given::Seen => {
                log::warn!(
                    "native sessions: a request's id came again, once answered: not answered twice"
                );
            }
        }
    }

    /// What native session `key`'s process asked that oso does not ask the person about, and
    /// its cancels, in the stream's order (ADR 0195).
    pub(in crate::app::sessions::hosting::native) fn native_requests(
        &mut self,
        key: SessionKey,
        requests: Vec<Asking>,
    ) {
        for request in requests {
            match request {
                Asking::Request(request) => self.native_unasked(key, request),
                Asking::Unread => {
                    log::warn!("native sessions: a request with no id oso can answer by");
                    self.native_note_row(
                        key,
                        "Claude Code asked something oso could not read: if the session waits, interrupt it",
                    );
                }
                Asking::Cancel(Some(id)) => self.native_cancelled(key, &id),
                Asking::Cancel(None) => {
                    log::warn!("native sessions: a cancel that names no request readably");
                }
            }
        }
    }

    /// Answers at once native session `key`'s `request`, which is no call to ask about.
    fn native_unasked(&mut self, key: SessionKey, request: Request) {
        let Some(from) = self.asking_process(key) else {
            return;
        };
        match request {
            // Its block was made on the reader's thread, and went on as `Out::Asked`.
            Request::Asked(_) => {}
            Request::Unreadable { request_id, why } => {
                if !self
                    .hosting
                    .natives
                    .permissions
                    .asks
                    .given(from, &request_id)
                {
                    return;
                }
                let name = self.session_name(key);
                self.editor.error(format!(
                    "A request of session {name} was denied: oso could not read it: {why}"
                ));
                let said = format!("Denied: oso could not read this request: {why}.");
                self.write_answer(key, from, &request_id, permission::deny(&said));
            }
            Request::Unsupported {
                request_id,
                subtype,
            } => {
                if !self
                    .hosting
                    .natives
                    .permissions
                    .asks
                    .given(from, &request_id)
                {
                    return;
                }
                let why = format!("oso does not answer {subtype}");
                self.agent_log(&format!("a native session's request refused: {why}"));
                if let Some(stream) = self.native_stream(key, from) {
                    let _ = stream.refuse(&request_id, &why);
                }
            }
        }
    }

    /// Native session `key`'s process withdrew its request `request_id`: it closes at once,
    /// unanswered (ADR 0195, Q3 (a)). One for no request oso holds is nothing.
    fn native_cancelled(&mut self, key: SessionKey, request_id: &str) {
        let Some(from) = self.asking_process(key) else {
            return;
        };
        match (self.hosting.natives.permissions.asks).cancelled(from, request_id) {
            Some(ask) => self.drop_ask(ask, Gone::Cancelled),
            None => log::info!("native sessions: a cancel for no request oso holds"),
        }
    }

    /// The process of native session `key` that asks, while its stream holds it unreaped.
    fn asking_process(&self, key: SessionKey) -> Option<Process> {
        let native = self.hosting.natives.map.get(&key)?;
        native.stream.as_ref()?.pid().map(Process)
    }

    /// Native session `key`'s stream, if `from` is still its process.
    fn native_stream(&self, key: SessionKey, from: Process) -> Option<&Stream> {
        let stream = self.hosting.natives.map.get(&key)?.stream.as_ref()?;
        (stream.pid() == Some(from.0)).then_some(stream)
    }

    /// Writes `result` as the answer to the request `request_id` of native session `key`'s
    /// process `from`, if it still runs. Whether it went to the writer.
    pub(super) fn write_answer(
        &mut self,
        key: SessionKey,
        from: Process,
        request_id: &str,
        result: Value,
    ) -> bool {
        let Some(stream) = self.native_stream(key, from) else {
            return false;
        };
        let written = stream.answer(request_id, result).is_ok();
        if !written {
            log::warn!(
                "native sessions: an answer could not be written, as the session does not read"
            );
        }
        written
    }

    /// Answers `ask` with `reply`, the person's or a stand-in's as the bridge's protocol says it:
    /// its call's own input back on an allow, as the CLI's result (ADR 0195). Whether it went.
    pub(super) fn answer_ask(&mut self, ask: &mut Ask, reply: &Value) -> bool {
        let input = std::mem::take(&mut ask.input);
        let result = permission::result(input, &ask.call.tool_name, reply)
            .unwrap_or_else(|()| permission::deny("Denied: oso's answer was unreadable."));
        self.write_answer(ask.key, ask.from, &ask.request_id, result)
    }

    /// The name of session `key`, or nothing.
    fn session_name(&self, key: SessionKey) -> String {
        (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone())
    }

    /// The row of session `key`'s call `id` says it was denied, saying `why`, and the echo area
    /// says so.
    fn say_denied(&mut self, key: SessionKey, id: &str, why: &str) {
        let name = self.session_name(key);
        self.editor
            .message(format!("A request of session {name} was denied: {why}"));
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let change = native.rows.denied(id, why);
            super::super::draw(&mut self.editor, native, change);
        }
        self.request_redraw();
    }

    /// `ask` goes unanswered here, as `gone` says: what shows it closes, and its session no
    /// longer waits on it. Its call's row says why, as the echo area does of a card; the CLI is
    /// denied only where it still waits and did not withdraw it.
    pub(super) fn drop_ask(&mut self, ask: Ask, gone: Gone) {
        let interrupting = (self.hosting.natives.map.get(&ask.key))
            .is_some_and(|native| native.interrupt.interrupting());
        let connected =
            (self.hosting.natives.map.get(&ask.key)).is_some_and(|native| native.remote.marked());
        let words = row_words(gone, interrupting, connected);
        match (ask.shown, ask.request()) {
            (Some(_), Some(request)) => {
                // oso's words, or the tool's name as the block's title says it.
                let what = match ask.asking() {
                    Some(_) => "Claude's question",
                    None => request.block.tool(),
                };
                self.request_gone(ask.key, what);
            }
            (Some(_), None) => {
                self.close_card(ask.key);
                if let Some(words) = words {
                    self.say_card_stopped(&ask, words);
                }
            }
            (None, _) => {}
        }
        if let (Some(words), Some(_)) = (words, &ask.asked) {
            self.say_stopped(&ask, words);
        }
        if ask.asked.is_some() {
            self.call_waits(ask.key, &ask.call.tool_use_id, false);
            self.tell_tracker(ask.key, Target::Working);
        }
        if ask.shown.is_some() {
            self.show_asked();
        }
        let why = match gone {
            Gone::Unasked => "Denied: oso could not ask the person.",
            Gone::Twice => "Denied: Claude Code gave this request's id twice.",
            Gone::Stopped | Gone::Cancelled => return,
        };
        self.write_answer(ask.key, ask.from, &ask.request_id, permission::deny(why));
    }

    /// The row of `ask`'s call says that the CLI stopped waiting for the person's answer, in
    /// `words`: a denial, but where it was answered on claude.ai, which may have allowed it, and
    /// whose row then says how the call went.
    fn say_stopped(&mut self, ask: &Ask, words: &str) {
        if let Some(native) = self.hosting.natives.map.get_mut(&ask.key) {
            let id = &ask.call.tool_use_id;
            let change = match words {
                ELSEWHERE => native.rows.allowed(id, words),
                _ => native.rows.denied(id, words),
            };
            super::super::draw(&mut self.editor, native, change);
            self.request_redraw();
        }
    }

    /// The echo area says that `ask`'s card closed, as `words` say.
    fn say_card_stopped(&mut self, ask: &Ask, words: &str) {
        let name = self.session_name(ask.key);
        let what = if ask.kind == Kind::Plan {
            "plan"
        } else {
            "question"
        };
        self.editor
            .message(format!("Session {name}'s {what} closed: {words}"));
    }
}

/// What of a native session's stream is a request oso answers without asking, or a cancel, as
/// the stream's batch gives them (ADR 0195).
#[derive(Debug)]
pub(in crate::app::sessions::hosting::native) enum Asking {
    Request(Request),
    Unread,
    Cancel(Option<String>),
}

/// `events` but the requests and cancels among them, and those, each in the stream's order.
pub(in crate::app::sessions::hosting::native) fn split(
    events: Vec<Line>,
) -> (Vec<Line>, Vec<Asking>) {
    let mut requests = Vec::new();
    let kept = (events.into_iter())
        .filter_map(|event| {
            let asking = match event {
                Line::Request(request) => Asking::Request(*request),
                Line::RequestUnread => Asking::Unread,
                Line::Cancel(id) => Asking::Cancel(id),
                event => return Some(event),
            };
            requests.push(asking);
            None
        })
        .collect();
    (kept, requests)
}

/// What the row of a request's call says, after `denied: ` but [`ELSEWHERE`], once it went
/// unanswered here as `gone` says, while oso was `interrupting` the session or not, and the
/// session was marked `connected` (ADR 0181) or not; `None` for nothing. An interrupt's words are
/// the stream's own.
pub(super) fn row_words(gone: Gone, interrupting: bool, connected: bool) -> Option<&'static str> {
    match gone {
        Gone::Unasked => None,
        Gone::Cancelled if interrupting => None,
        Gone::Cancelled if connected => Some(ELSEWHERE),
        Gone::Stopped | Gone::Cancelled => Some(STOPPED),
        Gone::Twice => Some("Claude Code gave its request's id twice"),
    }
}
