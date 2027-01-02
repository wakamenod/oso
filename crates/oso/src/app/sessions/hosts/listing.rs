//! `*Session Hosts*` on Unix, where hosts run: the look on `oso-session-hosts`, the rows, `k`,
//! and the hosts `found::find` left at start.
//!
//! Must not depend on: key presses or how a frame is drawn; nothing here looks at a host.

use std::collections::HashMap;
use std::fmt::Write as _;

use oso_core::buffer::{Buffer, Mode};
use oso_core::syntax::Highlights;
use oso_session_host::wire::StateDir;

use super::state::{Left, Stop, not_proven, stop_question};
use crate::app::{App, UserEvent};
use crate::sessions::hosted::Run;
use crate::sessions::hosts::{Known, Seen, Unseen, look_all, row, state_dir};
use crate::sessions::stream::host::{beside, found, versions};
use crate::sessions::worker::SessionKey;

/// The list's buffer's name.
const LIST: &str = "*Session Hosts*";

/// The list's first line, above the rows.
const HEADER: &str = "Session hosts: a attaches the one at point, k stops it, g looks again\n";

/// What the look found: every host, or why none was looked at; and this oso's state directory.
#[derive(Debug)]
pub(crate) struct Listed {
    seen: Result<Vec<Seen>, String>,
    state_dir: Option<StateDir>,
}

impl App {
    /// `session-hosts`: `*Session Hosts*`, filled once every host is looked at.
    pub(super) fn list_hosts(&mut self) {
        let Some(program) = beside() else {
            return (self.editor).error("oso's own executable could not be found");
        };
        let hosts = &mut self.hosting.hosts;
        let kept =
            (hosts.buffer).filter(|id| self.editor.buffer(*id).is_some_and(Buffer::is_internal));
        let buffer =
            kept.unwrap_or_else(|| self.editor.add_internal_buffer(LIST, Mode::SessionHosts));
        hosts.buffer = Some(buffer);
        hosts.token += 1;
        hosts.rows.clear();
        let token = hosts.token;
        self.editor
            .set_internal_text(buffer, "Looking at the session hosts…\n");
        self.editor.show(buffer);
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-session-hosts".into())
            .spawn(move || {
                let listed = Listed {
                    seen: look_all(versions(), &program).or_else(|e| match e.kind() {
                        // No private directory: no host has run.
                        std::io::ErrorKind::NotFound => Ok(Vec::new()),
                        _ => Err(e.to_string()),
                    }),
                    state_dir: state_dir().ok(),
                };
                waker.send(UserEvent::HostsListed(token, Box::new(listed)));
            });
        if let Err(e) = started {
            (self.editor).error(format!("The session hosts could not be looked at: {e}"));
        }
    }

    /// The look `token` ended: its rows fill `*Session Hosts*`, if it is still the last.
    pub(in crate::app) fn hosts_listed(&mut self, token: u64, listed: Listed) {
        let hosts = &self.hosting.hosts;
        let alive =
            (hosts.buffer).filter(|id| self.editor.buffer(*id).is_some_and(Buffer::is_internal));
        let Some(buffer) = alive.filter(|_| hosts.token == token) else {
            return;
        };
        self.hosting.hosts.state_dir = listed.state_dir;
        let (text, rows) = match listed.seen {
            Ok(seen) if seen.is_empty() => ("No session hosts.\n".to_owned(), seen),
            Ok(seen) => (text_of(&seen, &self.known()), seen),
            Err(e) => (
                format!("The session hosts could not be looked at: {e}\n"),
                Vec::new(),
            ),
        };
        self.hosting.hosts.rows = rows;
        self.editor.set_internal_text(buffer, &text);
        self.request_redraw();
    }

    /// A host was attached here: its row in `*Session Hosts*` says so, with no new look. The cursor stays.
    pub(in crate::app::sessions) fn redraw_hosts(&mut self) {
        let hosts = &self.hosting.hosts;
        if let Some(buffer) = hosts.buffer.filter(|_| !hosts.rows.is_empty()) {
            let text = text_of(&hosts.rows, &self.known());
            let highlights = Highlights::new(text.len());
            (self.editor).rewrite_internal_text(buffer, &text, highlights);
        }
    }

    /// What a row, or a stop's question, needs besides its host ([`Hosts::known`]).
    ///
    /// [`Hosts::known`]: super::state::Hosts::known
    fn known(&self) -> Known {
        let here = self.hosting.natives.hosts_here().into_keys().collect();
        let names = (self.hosting.table.iter())
            .map(|session| (session.id.as_str().to_owned(), session.name.clone()))
            .collect();
        (self.hosting.hosts).known(here, names, &self.stopped_natives())
    }

    /// The native sessions stopped here, by id.
    fn stopped_natives(&self) -> HashMap<&str, SessionKey> {
        (self.hosting.table.iter())
            .filter(|session| session.native && session.run == Run::Stopped)
            .map(|session| (session.id.as_str(), session.key))
            .collect()
    }

    /// `session-host-stop`: the stop a question asked, once its `y` runs this again; else the
    /// host at point in `*Session Hosts*`, after a question.
    pub(super) fn stop_host(&mut self) {
        if let Some(stop) = self.take_asked_stop() {
            return self.stop_asked(stop);
        }
        let Some(seen) = self.host_at_point() else {
            return;
        };
        let (pid, here) = (seen.pid, self.hosting.natives.hosts_here());
        if let Some(&key) = here.get(&pid) {
            let name = (self.hosting.table.get(key)).map_or("", |session| session.name.as_str());
            let question = format!("Stop session {name}? Its host {pid} ends with it.");
            return self.ask_host_stop(question, Stop::Session(key));
        }
        let Some(started) = seen.stoppable() else {
            return (self.editor).message(not_proven(pid));
        };
        let question = stop_question(&seen, &self.known());
        self.ask_host_stop(question, Stop::Host { pid, started });
    }

    /// The host on the line at point in `*Session Hosts*`; `None`, said, when point is
    /// elsewhere.
    pub(super) fn host_at_point(&mut self) -> Option<Seen> {
        let current = self.editor.window().buffer();
        if self.hosting.hosts.buffer != Some(current) {
            self.editor.message("Not in *Session Hosts*");
            return None;
        }
        let cursor = self.editor.window().selections.primary().cursor;
        let line = (self.editor.current().1.text()).offset_to_point(cursor).row;
        let seen = line
            .checked_sub(1)
            .and_then(|at| self.hosting.hosts.rows.get(at))
            .cloned();
        if seen.is_none() {
            self.editor.message("No session host on this line");
        }
        seen
    }

    /// The hosts `found::find` left, after a restart if `restarted`: each of a session stopped
    /// here is kept for its row, and the echo says how many. After a restart it counts only those
    /// whose sessions did not come back for it: the hosts the instance before ended go meanwhile.
    pub(in crate::app) fn hosts_left(&mut self, left: Vec<found::Left>, restarted: bool) {
        let kept = kept(&left, &self.stopped_natives());
        self.hosting.hosts.left = kept;
        let said = (left.iter())
            .filter(|host| !restarted || lost(host.why))
            .count();
        if let Some(echo) = echo(said) {
            self.editor.message(echo);
        }
    }
}

/// The list of the hosts `seen`, a row each.
fn text_of(seen: &[Seen], known: &Known) -> String {
    let mut text = HEADER.to_owned();
    for seen in seen {
        let _ = writeln!(text, "{}", row(seen, known));
    }
    text
}

/// Whether a host left for `why` may hold a session a restart meant to carry: not one whose
/// session is no stopped one, nor one that no longer listens, as a host ending does not.
pub(super) fn lost(why: found::Why) -> bool {
    !matches!(
        why,
        found::Why::NotStopped | found::Why::Unseen(Unseen::Unreachable)
    )
}

/// The hosts of `left` whose sessions `stopped` names, by key: those a session's row names.
pub(super) fn kept(
    left: &[found::Left],
    stopped: &HashMap<&str, SessionKey>,
) -> HashMap<SessionKey, Left> {
    let mut kept = HashMap::new();
    for host in left {
        let key = (host.session.as_deref()).and_then(|id| stopped.get(id));
        if let (Some(&key), Some(says)) = (key, host.why.says()) {
            let unverified = (host.began)
                .filter(|_| matches!(host.why, found::Why::Unseen(why) if why.unverified()));
            let (pid, started) = (host.pid, host.started);
            let host = Left {
                pid,
                started,
                says,
                unverified,
                foreign: host.why == found::Why::Driver,
            };
            kept.insert(key, host);
        }
    }
    kept
}

/// What the echo says of `left` hosts not attached, if any.
pub(super) fn echo(left: usize) -> Option<String> {
    match left {
        0 => None,
        1 => Some("1 session host not attached: M-x session-hosts".to_owned()),
        n => Some(format!("{n} session hosts not attached: M-x session-hosts")),
    }
}
