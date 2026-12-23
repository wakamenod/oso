//! The sessions an agent's reads and acts have in a page's frames of other processes (ADR 0206,
//! as amended; ADR 0313, "Find in frames of other sites"), and the way an act gets to the frame
//! its node is in: a session if it needs one, the frame's isolated world, and a look that the
//! frame still shows the document the node was read in, at a host let in.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - Every session made is ended once no reading and no act uses it, whatever ended them; one
//!   whose answer comes after that is ended as it comes.
//! - An act's world is made before its frame is looked up, so that a frame that moves between
//!   the two takes the world with it.

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_core::buffer::BufferId;
use serde_json::Value;

use super::super::super::App;
use super::super::find::session_of;
use super::super::world::MOST_UNAWAITED;
use super::acting::Step;
use super::framed::same_document;
use super::frames::{Frame, Hosts};
use super::lending::lent_site;

/// A session in a frame of the page.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Session {
    /// Asked for, by the id of its answer.
    Asked(PageId, u32),
    Open(PageId, String),
}

/// Why an act in a frame that moved, or is no longer lent, is refused.
const FRAME_GONE: &str = "the frame that node is in shows something else now, or is not lent to you: read the page again";

impl App {
    /// The hosts whose frames the holder of the page of `buffer` may read and act in: any on an
    /// agent's own page; on a lent one, those its question named; on one only read unlent, or
    /// `held` by another agent, the page's own.
    pub(super) fn agent_frame_hosts(&self, buffer: BufferId, held: bool) -> Hosts {
        let engine = self.browser.engine.borrow();
        let Some(page) = (engine.pages.iter()).find(|page| page.buffer == buffer) else {
            return Hosts::None;
        };
        if page.agent.is_some() {
            return Hosts::Any;
        }
        let mut hosts: Vec<String> = lent_site(page.address()).into_iter().collect();
        if let Some(loan) = page.loan.as_ref().filter(|_| held) {
            hosts.extend(loan.frames.iter().cloned());
        }
        Hosts::Only(hosts)
    }

    /// A session was asked for, whose answer is `asked`, if it could be sent.
    pub(super) fn agent_session_asked(&mut self, asked: Option<(PageId, u32)>) {
        if let Some((page, id)) = asked {
            (self.browser.agent.sessions).push(Session::Asked(page, id));
        }
    }

    /// The answer `id` of `page` came: if it is a session's, the session is kept.
    pub(super) fn agent_session_came(
        &mut self,
        page: PageId,
        id: u32,
        answer: &Result<Vec<u8>, String>,
    ) {
        let sessions = &mut self.browser.agent.sessions;
        let Some(at) = sessions
            .iter()
            .position(|session| *session == Session::Asked(page, id))
        else {
            return;
        };
        sessions.remove(at);
        let session = (answer.as_ref().ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
            .as_ref()
            .and_then(session_of);
        sessions.extend(session.map(|session| Session::Open(page, session)));
    }

    /// After each event: ends the sessions no reading and no act uses.
    pub(super) fn agent_sessions_due(&mut self) {
        let work = &mut self.browser.agent;
        if work.sessions.is_empty() {
            return;
        }
        let used = |session: &Session| match session {
            Session::Asked(page, id) => {
                (work.reading.iter()).any(|reading| reading.calls.awaits(*page, *id))
                    || (work.acting.iter()).any(|acting| acting.calls.awaits(*page, *id))
            }
            Session::Open(_, session) => {
                (work.reading.iter()).any(|reading| reading.frames.holds(session))
                    || (work.acting.iter()).any(|acting| acting.session.as_ref() == Some(session))
            }
        };
        let (kept, over): (Vec<Session>, Vec<Session>) = std::mem::take(&mut work.sessions)
            .into_iter()
            .partition(used);
        work.sessions = kept;
        let mut late = Vec::new();
        {
            let engine = self.browser.engine.borrow();
            for session in over {
                match session {
                    Session::Asked(page, id) => late.push((page, id)),
                    Session::Open(page, session) => {
                        if let Some(cef) = &engine.cef {
                            let request = Request::Detach { session: &session };
                            cef.devtools(page, request, MOST_UNAWAITED);
                        }
                    }
                }
            }
        }
        self.attaches_late(late);
    }

    /// The act at `at` begins in `frame`: a session in it if it is of another process, then its
    /// world.
    pub(super) fn act_enter(&mut self, at: usize, frame: &Frame) {
        let Some(target) = &frame.target else {
            return self.act_frame_world(at, frame);
        };
        let engine = self.browser.engine.borrow();
        let acting = &mut self.browser.agent.acting[at];
        let request = Request::Attach { target };
        let sent = (acting.calls).call(engine.cef.as_ref(), request, Step::Attach);
        let asked = (acting.calls.awaited()).map(|(id, _)| (acting.calls.page(), id));
        drop(engine);
        self.agent_session_asked(asked.filter(|_| sent));
        self.act_sent(at, sent);
    }

    /// Makes the world of `frame` for the act at `at`.
    fn act_frame_world(&mut self, at: usize, frame: &Frame) {
        let engine = self.browser.engine.borrow();
        let acting = &mut self.browser.agent.acting[at];
        let session = acting.session.clone();
        let sent = (acting.calls).make_world_in(engine.cef.as_ref(), &frame.id, session.as_deref());
        drop(engine);
        self.act_sent(at, sent);
    }

    /// `answer` is the session of the act at `at`, or the frames its frame is among: its next
    /// step, or its end.
    pub(super) fn act_entered(&mut self, at: usize, step: Step, answer: &Value) {
        let Some(frame) = self.browser.agent.acting[at].frame.clone() else {
            return self.act_failed(at, FRAME_GONE);
        };
        if step == Step::Attach {
            self.browser.agent.acting[at].session = session_of(answer);
            if self.browser.agent.acting[at].session.is_none() {
                return self.act_failed(at, FRAME_GONE);
            }
            return self.act_frame_world(at, &frame);
        }
        let hosts = self.agent_frame_hosts(self.browser.agent.acting[at].buffer, true);
        let from = (frame.host.as_str(), 0);
        if same_document(answer, from, frame.target.as_deref(), &hosts, &frame) {
            self.act_send(at, Step::Resolve);
        } else {
            self.act_failed(at, FRAME_GONE);
        }
    }
}
