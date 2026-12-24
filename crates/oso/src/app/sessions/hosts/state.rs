//! What the app keeps of the hosts on Unix, where they run (ADR 0312, step 6b): the list's
//! buffer and rows, the stop asked, and the hosts left at start; and the stop itself.
//!
//! Must not depend on: key presses or how a frame is drawn; nothing here looks at a host.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use oso_core::buffer::BufferId;
use oso_core::editor::SessionRequest;
use oso_core::minibuffer::PromptId;
use oso_platform::process::Carried;

use crate::app::App;
use crate::sessions::hosted::Run;
use crate::sessions::hosts::{ENDS_BY_ITSELF, Known, Seen, about};
use crate::sessions::worker::SessionKey;

/// The hosts' list, the stop asked, and the hosts left at start.
#[derive(Debug, Default)]
pub(in crate::app) struct Hosts {
    /// `*Session Hosts*`, once shown. Kept by its id, never found by its name.
    pub(super) buffer: Option<BufferId>,
    /// The look that fills it now: an earlier one's answer is dropped.
    pub(super) token: u64,
    /// Its rows, a host a line after the first.
    pub(super) rows: Vec<crate::sessions::hosts::Seen>,
    /// This oso's state directory, as the look that filled the rows read it.
    pub(super) state_dir: Option<oso_session_host::wire::StateDir>,
    /// The stop a question asks, until it closes.
    stop: Option<(PromptId, Stop)>,
    /// The hosts found at start and not attached, by the stopped session each runs.
    pub(super) left: HashMap<SessionKey, Left>,
    /// The record's sessions of drivers this oso does not know, by id, each with its driver's
    /// name if that may be said (ADR 0341): what their hosts' rows say.
    pub(in crate::app) foreign: HashMap<String, Option<String>>,
}

impl Hosts {
    /// Whether the host left at start of stopped session `key` said a driver this oso does not
    /// know.
    pub(in crate::app::sessions) fn left_foreign(&self, key: SessionKey) -> bool {
        self.left.get(&key).is_some_and(|left| left.foreign)
    }

    /// What a row, or a stop's question, needs besides its host: `here`, the hosts attached here,
    /// `names`, those of the record's sessions, and, of what is kept here, this oso's state
    /// directory and the sessions of drivers it does not know: the record's, and those of `stopped`
    /// whose host said so as oso looked for it.
    pub(super) fn known(
        &self,
        here: HashSet<u32>,
        names: HashMap<String, String>,
        stopped: &HashMap<&str, SessionKey>,
    ) -> Known {
        let mut foreign = self.foreign.clone();
        for (id, key) in stopped {
            if self.left_foreign(*key) {
                foreign.entry((*id).to_owned()).or_default();
            }
        }
        Known {
            state_dir: self.state_dir,
            here,
            names,
            foreign,
        }
    }
}

/// What a stop's `y` stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    /// A host this oso has not attached, by its ID and when it started.
    Host { pid: u32, started: SystemTime },
    /// The session of a host attached here, stopped as `session-stop` stops it.
    Session(SessionKey),
}

/// A host found at start and not attached, of a session stopped here.
#[derive(Debug, Clone, Copy)]
pub(super) struct Left {
    pub(super) pid: u32,
    /// When it started, if it may be stopped.
    pub(super) started: Option<SystemTime>,
    /// What the session's row says of it.
    pub(super) says: &'static str,
    /// When it started, if it could not be verified: it is never stopped, only named.
    pub(super) unverified: Option<SystemTime>,
    /// Whether its driver is one this oso does not know (ADR 0341).
    pub(super) foreign: bool,
}

/// What `k` in the hosts' list asks of host `seen`.
pub(super) fn stop_question(seen: &Seen, known: &Known) -> String {
    let (pid, about, agent) = (seen.pid, about(seen, known), known.agent(seen));
    format!("Stop session host {pid} ({about})? It ends its {agent}.")
}

/// What `session-stop` asks of `left`, the host of stopped session `name`.
pub(super) fn stop_left_question(name: &str, left: &Left) -> String {
    let agent = if left.foreign { "agent" } else { "claude" };
    let (pid, says) = (left.pid, left.says);
    format!("Stop session host {pid} of {name}, {says}? It ends its {agent}.")
}

/// What `session-stop` says of session `name`, whose host `pid` could not be verified. The name
/// comes last: the echo area is one row and cuts what does not fit, and what ends the host and
/// what to do then must show.
pub(super) fn runs_on(name: &str, pid: u32) -> String {
    format!(
        "Not stopped: host {pid} is unverified. It ends at most 30 min after its oso; then \
         resume it ({name})"
    )
}

/// What `k` says of host `pid`, which it does not stop as its look did not prove it: short
/// enough for the echo area's one row.
pub(super) fn not_proven(pid: u32) -> String {
    format!("Host {pid} not stopped: it is unverified; {ENDS_BY_ITSELF}")
}

impl App {
    /// `session-hosts`, `session-host-stop` and `session-host-attach`.
    pub(in crate::app) fn hosts_request(&mut self, request: SessionRequest) {
        match request {
            SessionRequest::Hosts => self.list_hosts(),
            SessionRequest::HostStop => self.stop_host(),
            SessionRequest::HostAttach => self.attach_host(),
            _ => {}
        }
    }

    /// Why stopped session `key`'s host was not attached at start, for its row of `*Spaces*`.
    pub(in crate::app) fn host_left_why(&self, key: SessionKey) -> Option<&'static str> {
        self.left_host(key).map(|left| left.says)
    }

    /// The host found at start and not attached of session `key`, while it is stopped.
    fn left_host(&self, key: SessionKey) -> Option<Left> {
        let stopped =
            (self.hosting.table.get(key)).is_some_and(|session| session.run == Run::Stopped);
        self.hosting
            .hosts
            .left
            .get(&key)
            .copied()
            .filter(|_| stopped)
    }

    /// The host of stopped session `key` that could not be verified at start, while it runs.
    pub(in crate::app) fn unverified_host(&self, key: SessionKey) -> Option<u32> {
        let left = self.left_host(key)?;
        let runs = Carried::new(left.pid, left.unverified?).runs();
        runs.unwrap_or(false).then_some(left.pid)
    }

    /// Drops a stop whose question closed without a yes, so that a later `k` asks again.
    pub(in crate::app) fn drop_unasked_host_stop(&mut self) {
        if let Some((prompt, _)) = self.hosting.hosts.stop
            && !self.editor.prompts().iter().any(|p| p.id() == prompt)
        {
            self.hosting.hosts.stop = None;
        }
    }

    /// `session-stop` on stopped session `key` whose host another oso has: asks to stop that
    /// host, if it may be stopped; of one that could not be verified, says that the session runs
    /// on and what ends it. Whether it asked or said so.
    pub(in crate::app) fn ask_stop_left_host(&mut self, key: SessionKey) -> bool {
        let Some(left) = self.left_host(key) else {
            return false;
        };
        let name = (self.hosting.table.get(key)).map_or("", |session| session.name.as_str());
        let Some(started) = left.started else {
            let Some(pid) = self.unverified_host(key) else {
                return false;
            };
            let said = runs_on(name, pid);
            self.editor.message(said);
            return true;
        };
        let question = stop_left_question(name, &left);
        self.ask_host_stop(
            question,
            Stop::Host {
                pid: left.pid,
                started,
            },
        );
        true
    }

    pub(super) fn ask_host_stop(&mut self, question: String, stop: Stop) {
        match self.editor.ask(question, "session-host-stop") {
            Ok(prompt) => self.hosting.hosts.stop = Some((prompt, stop)),
            Err(e) => self.editor.error(e.to_string()),
        }
    }

    /// The stop a question asked, once its prompt has closed: its `y` runs the command again.
    pub(super) fn take_asked_stop(&mut self) -> Option<Stop> {
        let (prompt, stop) = self.hosting.hosts.stop?;
        if self.editor.prompts().iter().any(|p| p.id() == prompt) {
            return None;
        }
        self.hosting.hosts.stop = None;
        Some(stop)
    }

    /// Stops what the person said `y` to.
    pub(super) fn stop_asked(&mut self, stop: Stop) {
        match stop {
            Stop::Session(key) => self.hang_up_session(key),
            Stop::Host { pid, started } => match crate::sessions::hosts::stop(pid, started) {
                Ok(()) => {
                    self.hosting.hosts.left.retain(|_, left| left.pid != pid);
                    self.request_redraw();
                    (self.editor).message(format!(
                        "Stopping session host {pid}: it ends its claude, then itself"
                    ));
                }
                Err(e) => {
                    (self.editor).error(format!("Session host {pid} was not stopped: {e}"));
                }
            },
        }
    }
}
