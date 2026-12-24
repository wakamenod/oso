//! What oso knows from its plugin in one opencode process (ADR 0341, section 10): whether the
//! plugin's hook stands, and whose turns run.
//!
//! Must not depend on: a clock, sockets, threads or the UI. The caller says when.
//!
//! - opencode loads the plugin again when its configuration changes. The old connection's close and
//!   the new one's first line come within a millisecond and are read on two threads, so either may
//!   be seen first. The word stands while the connection of the **newest** first line is open.
//! - Every connection reports every turn of the process, and a first line names all that run. So
//!   only the newest connection is listened to, and its first line is the truth: what an older one
//!   still says is late.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::lines::{Hello, How, Line};

/// How long the plugin may be away before its word is gone.
pub const AWAY: Duration = Duration::from_secs(10);
/// The most sessions held as running, or as ended with nothing said of how.
const MAX_SESSIONS: usize = 1024;

/// Whether the plugin's hook stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The plugin has not come yet.
    Waiting,
    Stands,
    /// Its connection closed less than [`AWAY`] ago: opencode may be loading it again.
    Away,
    /// It is away for longer.
    Gone,
}

/// What a line changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Started(String),
    Ended(String, How),
    /// How a turn ended that was told as over with [`How::Unsaid`].
    Said(String, How),
}

/// The plugin's connection has no hook, which this session needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoHook;

/// What the plugin of one process said. `C` tells its connections apart.
#[derive(Debug)]
pub struct Word<C> {
    /// Whether the session needs the hook: not when its permissions are opencode's own.
    needs_hook: bool,
    /// The connection of the newest first line.
    newest: Option<C>,
    /// When the newest one closed, if it did.
    closed: Option<Instant>,
    running: HashSet<String>,
    /// The sessions whose turn ended with nothing said of how, until it is.
    unsaid: HashSet<String>,
}

impl<C: Copy + PartialEq> Word<C> {
    pub fn new(needs_hook: bool) -> Self {
        Self {
            needs_hook,
            newest: None,
            closed: None,
            running: HashSet::new(),
            unsaid: HashSet::new(),
        }
    }

    /// The first line of `connection` came. What ran and is not named in it is over.
    ///
    /// # Errors
    ///
    /// If it says that its hook does not stand and the session needs it. Nothing changes then, and
    /// the caller closes the connection.
    pub fn hello(&mut self, connection: C, hello: Hello) -> Result<Vec<Change>, NoHook> {
        if self.needs_hook && !hello.hook {
            return Err(NoHook);
        }
        self.newest = Some(connection);
        self.closed = None;
        let named: HashSet<String> = hello.running.into_iter().take(MAX_SESSIONS).collect();
        let mut over: Vec<String> = self.running.difference(&named).cloned().collect();
        let mut began: Vec<String> = named.difference(&self.running).cloned().collect();
        over.sort();
        began.sort();
        let over = (over.into_iter()).filter_map(|session| self.ended(session, How::Unsaid));
        let mut changes: Vec<Change> = over.collect();
        changes.extend(
            began
                .into_iter()
                .filter_map(|session| self.started(session)),
        );
        Ok(changes)
    }

    /// A later line of `connection` came.
    pub fn line(&mut self, connection: C, line: Line) -> Option<Change> {
        let newest = self.connection() == Some(connection);
        match line {
            Line::Started(session) if newest => self.started(session),
            Line::Ended(session, how) if newest => self.ended(session, how),
            // Late, but it may say how a turn ended that the newest first line did not name.
            Line::Ended(session, how) => self.said(session, how),
            Line::Started(_) | Line::Other => None,
        }
    }

    /// `connection` closed.
    pub fn closed(&mut self, connection: C, now: Instant) {
        if self.newest == Some(connection) {
            self.closed.get_or_insert(now);
        }
    }

    pub fn standing(&self, now: Instant) -> Standing {
        match (self.newest, self.closed) {
            (None, _) => Standing::Waiting,
            (Some(_), None) => Standing::Stands,
            (Some(_), Some(at)) if now.saturating_duration_since(at) < AWAY => Standing::Away,
            _ => Standing::Gone,
        }
    }

    /// The connection an interrupt goes to; `None` while the plugin is away.
    pub fn connection(&self) -> Option<C> {
        self.newest.filter(|_| self.closed.is_none())
    }

    /// Whether a turn runs in `session`, as far as oso knows.
    pub fn runs(&self, session: &str) -> bool {
        self.running.contains(session)
    }

    fn started(&mut self, session: String) -> Option<Change> {
        if self.running.len() >= MAX_SESSIONS || !self.running.insert(session.clone()) {
            return None;
        }
        self.unsaid.remove(&session);
        Some(Change::Started(session))
    }

    fn ended(&mut self, session: String, how: How) -> Option<Change> {
        if !self.running.remove(&session) {
            return self.said(session, how);
        }
        if how == How::Unsaid {
            if self.unsaid.len() >= MAX_SESSIONS {
                self.unsaid.clear();
            }
            self.unsaid.insert(session.clone());
        }
        Some(Change::Ended(session, how))
    }

    /// How a turn ended that was told as over: once, and nothing for any other.
    fn said(&mut self, session: String, how: How) -> Option<Change> {
        (how != How::Unsaid && self.unsaid.remove(&session)).then_some(Change::Said(session, how))
    }
}
