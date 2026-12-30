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
//! - opencode's own request about a script's call is held for a moment, while oso's plugin stands, which mostly
//!   answers it (ADR 0341): so nothing of it is seen, unless it is still there then.
//! - A request the CLI marks as needing the person, for a tool other than a question or a plan,
//!   is denied unasked, unless the auto mode's classifier handed it over (Q5 (a)).

use std::time::Instant;

use super::{STOPPED, STOPPED_ON_OPENCODE};
use crate::app::App;
use crate::git::printable;
use crate::sessions::driver::Driver;
use crate::sessions::driver::event::Event as Line;
use crate::sessions::driver::event::ask::{Reply, Request};
use crate::sessions::driver::opencode::plugin::state::Standing;
use crate::sessions::native::asks::{
    Ask, Form, Given, HOLD_FOR, Made, Process, Refused, RequestId,
};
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
        let Requested {
            asked,
            mut made,
            pid,
        } = requested;
        let Some(driver) = self.hosting.natives.driver(key) else {
            return;
        };
        if let (Made::Questions(asking), Driver::Opencode) = (&mut made, driver) {
            asking.request_mut().block.asked_by("opencode");
        }
        let from = Process(pid);
        let asks = &mut self.hosting.natives.permissions.asks;
        if asked.unaskable() {
            if asks.given(from, &asked.request_id) {
                let why = "oso cannot show this tool's question";
                self.say_denied(key, &asked.call.tool_use_id, why);
                let said = format!("Denied: oso did not ask the person, as {why}.");
                self.write_answer(key, from, &asked.request_id, Reply::Deny(said));
            }
            return;
        }
        let came = Instant::now();
        // With no plugin to answer it, it is asked at once.
        let plugins = &mut self.hosting.natives.permissions.plugins;
        let answers = asked.passing && plugins.standing(key, came) == Some(Standing::Stands);
        let ask = Ask {
            id: RequestId::default(),
            request_id: asked.request_id,
            from,
            key,
            call: asked.call,
            acts: asked.acts,
            row: asked.row,
            task: asked.task,
            kind: asked.about.kind(),
            input: asked.input,
            person_only: asked.person_only,
            once: driver == Driver::Claude,
            came,
            held: answers.then_some(came + HOLD_FOR),
            made,
            asked: None,
            shown: None,
        };
        let again = (!ask.once).then(|| ask.call.tool_use_id.clone());
        match asks.take(ask) {
            Given::Taken => {
                // A script may go on after a call of its that the person refused, and ask about the next.
                if let Some(id) = again {
                    self.call_runs_again(key, &id);
                }
                self.sync_permissions();
            }
            Given::Refused(refused, ask) => {
                let why = match refused {
                    Refused::Many => "too many of this session's calls wait for the person",
                    Refused::Again => "oso was asked about this call already",
                };
                self.refused_unasked(key, why);
                let said = format!("Denied: {why}.");
                self.write_answer(key, from, &ask.request_id, Reply::Deny(said));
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
                Asking::Request(request) => self.native_unasked(key, *request),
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
                self.refused_unasked(key, &format!("oso could not read it: {why}"));
                let said = format!("Denied: oso could not read this request: {why}.");
                self.write_answer(key, from, &request_id, Reply::Deny(said));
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
                let why = format!("oso does not answer {}", printable(&subtype, 40));
                self.agent_log(&format!("a native session's request refused: {why}"));
                self.refused_unasked(key, &why);
                if let Some(stream) = self.native_stream(key, from) {
                    let _ = stream.answer(&request_id, Reply::Refuse(why));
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

    /// Writes `reply` as the answer to the request `request_id` of native session `key`'s
    /// process `from`, if it still runs. Whether it went to the writer.
    pub(super) fn write_answer(
        &mut self,
        key: SessionKey,
        from: Process,
        request_id: &str,
        reply: Reply,
    ) -> bool {
        let Some(stream) = self.native_stream(key, from) else {
            return false;
        };
        let written = stream.answer(request_id, reply).is_ok();
        if !written {
            log::warn!(
                "native sessions: an answer could not be written, as the session does not read"
            );
        }
        written
    }

    /// The name of session `key`, or nothing.
    fn session_name(&self, key: SessionKey) -> String {
        (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone())
    }

    /// The row of session `key`'s call `id` says it was denied, saying `why`, and the echo area
    /// says so.
    fn say_denied(&mut self, key: SessionKey, id: &str, why: &str) {
        log::warn!("native sessions: a request refused unasked: {why}");
        let name = self.session_name(key);
        self.editor
            .message(format!("A request of session {name} was denied: {why}"));
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let change = native.rows.denied(id, why);
            super::super::draw(&mut self.editor, native, change);
        }
        self.request_redraw();
    }

    /// oso refused a request of session `key`'s with no question, for `why`, in oso's words: a row of
    /// the conversation says so, and the log. The call's own row stays as it is, as another request
    /// for it may have been allowed.
    pub(in crate::app::sessions::hosting::native) fn refused_unasked(
        &mut self,
        key: SessionKey,
        why: &str,
    ) {
        log::warn!("native sessions: a request refused unasked: {why}");
        self.denied_plainly(key, false);
        self.native_note_row(
            key,
            &format!("oso refused a request without asking you: {why}"),
        );
    }

    /// Session `key`'s call `id` is asked about again, or still, once another request for it was
    /// answered or went: its row says so, whatever it said of that one (ADR 0341).
    pub(super) fn call_waits_again(&mut self, key: SessionKey, id: &str) {
        if !self.hosting.natives.permissions.asks.asks_about(key, id) {
            return;
        }
        self.call_runs_again(key, id);
        self.call_waits(key, id, true);
    }

    /// Session `key`'s call `id`, one request for which was refused, runs on.
    fn call_runs_again(&mut self, key: SessionKey, id: &str) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key)
            && let Some(change) = native.rows.goes_on(id)
        {
            super::super::draw(&mut self.editor, native, Some(change));
            self.request_redraw();
        }
    }

    /// `ask` goes unanswered here, as `gone` says: what shows it closes, and its session no
    /// longer waits on it. Its call's row says why, as the echo area does; the CLI is
    /// denied only where it still waits and did not withdraw it.
    pub(super) fn drop_ask(&mut self, ask: Ask, gone: Gone) {
        let interrupting = (self.hosting.natives.map.get(&ask.key))
            .is_some_and(|native| native.interrupt.interrupting());
        let connected =
            (self.hosting.natives.map.get(&ask.key)).is_some_and(|native| native.remote.marked());
        let on_opencode = self.hosting.natives.driver(ask.key) == Some(Driver::Opencode);
        let words = row_words(gone, interrupting, connected).map(|words| match words {
            STOPPED if on_opencode => STOPPED_ON_OPENCODE,
            _ => words,
        });
        if let (Some(_), Some(form)) = (ask.shown, &ask.asked) {
            // oso's words, or the tool's name as the block's title says it.
            let what = match form {
                Form::Questions(_) if on_opencode => "opencode's question",
                Form::Questions(_) => "Claude's question",
                Form::Plan(_) => "Claude's plan",
                Form::Request(request) => request.block.tool(),
            };
            // Not after the person's interrupt, nor where oso could not ask.
            let by_itself = !interrupting && matches!(gone, Gone::Stopped | Gone::Cancelled);
            self.request_gone(ask.key, what, by_itself);
        }
        if let (Some(words), Some(_)) = (words, &ask.asked) {
            self.say_stopped(&ask, words);
        }
        if ask.asked.is_some() {
            self.call_waits(ask.key, &ask.call.tool_use_id, false);
            self.tell_tracker(ask.key, Target::Working);
        }
        self.call_waits_again(ask.key, &ask.call.tool_use_id);
        if ask.shown.is_some() {
            self.show_asked();
        }
        match gone {
            Gone::Twice if ask.asked.is_none() => {
                self.refused_unasked(ask.key, "its id was given twice");
            }
            // Its session ended, or the buffer that would show it went.
            Gone::Unasked => log::warn!("native sessions: a request dropped with its session"),
            _ => {}
        }
        let why = match gone {
            Gone::Unasked => "Denied: oso could not ask the person.".to_owned(),
            Gone::Twice => {
                let native = self.hosting.natives.map.get(&ask.key);
                let name = native.map_or("Claude Code", |native| native.driver.name());
                format!("Denied: {name} gave this request's id twice.")
            }
            Gone::Stopped | Gone::Cancelled => return,
        };
        self.write_answer(ask.key, ask.from, &ask.request_id, Reply::Deny(why));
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
}

/// What of a native session's stream is a request oso answers without asking, or a cancel, as
/// the stream's batch gives them (ADR 0195).
#[derive(Debug)]
pub(in crate::app::sessions::hosting::native) enum Asking {
    Request(Box<Request>),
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
                Line::Request(request) => Asking::Request(request),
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
