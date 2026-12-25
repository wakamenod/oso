//! What oso knows from its plugin in one opencode process (ADR 0341, section 10): whether the
//! plugin's hook stands in every directory, and whose turns run.
//!
//! Must not depend on: a clock, sockets, threads or the UI. The caller says when.
//!
//! - opencode loads the plugin once for each directory it works in, and again in all of them when a
//!   plugin's file or the list of plugins changes. An old connection's close and the new one's first
//!   line come within some milliseconds and are read on two threads, so either may be seen first.
//! - The word stands while **every** directory that came has an open connection of its own. Once it
//!   is gone it stays gone.
//! - Every connection reports every turn of the process, and a first line names all that run. So
//!   only the newest open connection is heard on turns, and its first line is the truth: what an
//!   older one still says is late.
//! - A project's own plugin can say all of this too: none of it is a permission.

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::lines::{Hello, How, Line};

/// How long the plugin may be away from a directory before its word is gone.
pub const AWAY: Duration = Duration::from_secs(10);
/// How long two connections may be open for one directory, as one replaces the other. Longer, and
/// one of them is not oso's plugin.
pub const OVERLAP: Duration = Duration::from_secs(1);
/// The most directories of one process.
pub const MAX_DIRECTORIES: usize = 32;
/// The most sessions held as running, as moved, as waiting, or as ended with nothing said of how.
const MAX_SESSIONS: usize = 1024;

/// Whether the plugin's hook stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The plugin has not come yet.
    Waiting,
    Stands,
    /// A directory has had no connection for less than [`AWAY`]: opencode may be loading it again.
    Away,
    /// One had none for longer, or two for longer than [`OVERLAP`], or there were too many
    /// directories. Nothing brings it back.
    Gone,
}

/// What a line changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Started(String),
    Ended(String, How),
    /// How a turn ended that was told as over with [`How::Unsaid`].
    Said(String, How),
    /// The session works in this directory now.
    Moved(String, String),
    /// A request of the session waits for an answer. Told once a turn.
    Asked(String),
}

/// Why a first line is not taken. Its caller closes the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotHeld {
    /// It has no hook, which this session needs. Nothing changed.
    NoHook,
    /// It is of one directory too many, and the word is gone.
    TooMany,
    /// The word was gone already.
    Gone,
}

/// One directory the plugin was loaded for.
#[derive(Debug)]
struct Place<C> {
    directory: String,
    open: Vec<C>,
    /// When its newest first line came.
    came: Instant,
    /// Since when it has no connection.
    empty: Option<Instant>,
}

/// What the plugin of one process said. `C` tells its connections apart.
#[derive(Debug)]
pub struct Word<C> {
    /// Whether the session needs the hook: not when its permissions are opencode's own.
    needs_hook: bool,
    places: Vec<Place<C>>,
    gone: bool,
    /// The open connections, the newest first line last.
    open: Vec<C>,
    running: HashSet<String>,
    /// The sessions whose turn ended with nothing said of how, until it is.
    unsaid: HashSet<String>,
    /// Where the sessions are that moved.
    moved: HashMap<String, String>,
    /// The sessions told as waiting, until their turn ends.
    asked: HashSet<String>,
}

impl<C: Copy + PartialEq> Word<C> {
    pub fn new(needs_hook: bool) -> Self {
        Self {
            needs_hook,
            places: Vec::new(),
            gone: false,
            open: Vec::new(),
            running: HashSet::new(),
            unsaid: HashSet::new(),
            moved: HashMap::new(),
            asked: HashSet::new(),
        }
    }

    /// The first line of `connection` came. What ran and is not named in it is over.
    ///
    /// # Errors
    ///
    /// If the connection is not to be kept; see [`NotHeld`].
    pub fn hello(
        &mut self,
        connection: C,
        hello: Hello,
        now: Instant,
    ) -> Result<Vec<Change>, NotHeld> {
        if self.standing(now) == Standing::Gone {
            return Err(NotHeld::Gone);
        }
        if self.needs_hook && !hello.hook {
            return Err(NotHeld::NoHook);
        }
        let full = self.places.len() >= MAX_DIRECTORIES;
        let place = (self.places.iter_mut()).find(|place| place.directory == hello.directory);
        match place {
            Some(place) => {
                place.open.push(connection);
                place.came = now;
                place.empty = None;
            }
            None if full => {
                self.gone = true;
                return Err(NotHeld::TooMany);
            }
            None => self.places.push(Place {
                directory: hello.directory,
                open: vec![connection],
                came: now,
                empty: None,
            }),
        }
        self.open.push(connection);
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
        if !self.open.contains(&connection) {
            return match line {
                Line::Ended(session, how) => self.said(session, how),
                _ => None,
            };
        }
        let newest = self.connection() == Some(connection);
        match line {
            Line::Started(session) if newest => self.started(session),
            Line::Ended(session, how) if newest => self.ended(session, how),
            // Late, but it may say how a turn ended that the newest first line did not name.
            Line::Ended(session, how) => self.said(session, how),
            // These may come before the new directory's plugin listens, so each one is heard.
            Line::Moved(session, directory) => self.moves(session, directory),
            Line::Asked(session) => self.asks(session),
            Line::Started(_) | Line::Other => None,
        }
    }

    /// `connection` closed.
    pub fn closed(&mut self, connection: C, now: Instant) {
        self.open.retain(|&open| open != connection);
        for place in &mut self.places {
            place.open.retain(|&open| open != connection);
            if place.open.is_empty() {
                place.empty.get_or_insert(now);
            }
        }
    }

    /// A first line of the plugin's was not taken, so a directory is not heard: the word is gone.
    pub fn end(&mut self) {
        self.gone = true;
    }

    /// Whether the word stands. The caller asks again while it is away, or two are open.
    pub fn standing(&mut self, now: Instant) -> Standing {
        let past = |at: Instant, limit| now.saturating_duration_since(at) >= limit;
        self.gone |= (self.places.iter()).any(|place| {
            place.empty.is_some_and(|at| past(at, AWAY))
                || place.open.len() > 1 && past(place.came, OVERLAP)
        });
        if self.gone {
            Standing::Gone
        } else if self.places.is_empty() {
            Standing::Waiting
        } else if self.places.iter().any(|place| place.empty.is_some()) {
            Standing::Away
        } else {
            Standing::Stands
        }
    }

    /// When [`Word::standing`] may say something else with nothing heard, after `now`.
    pub fn changes_at(&self, now: Instant) -> Option<Instant> {
        let away = self
            .places
            .iter()
            .filter_map(|place| place.empty.map(|at| at + AWAY));
        let twice = (self.places.iter())
            .filter(|place| place.open.len() > 1)
            .map(|place| place.came + OVERLAP);
        away.chain(twice).filter(|at| !self.gone && *at > now).min()
    }

    /// The connection an interrupt goes to: the newest that is open.
    pub fn connection(&self) -> Option<C> {
        self.open.last().copied()
    }

    /// Whether a turn runs in `session`, as far as oso knows.
    pub fn runs(&self, session: &str) -> bool {
        self.running.contains(session)
    }

    /// The sessions a turn runs in, as far as oso knows, in order.
    pub fn running(&self) -> Vec<&str> {
        let mut running: Vec<&str> = self.running.iter().map(String::as_str).collect();
        running.sort_unstable();
        running
    }

    /// Whether a turn runs in any other session than `session`.
    pub fn others_run(&self, session: &str) -> bool {
        self.running.iter().any(|running| running != session)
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
        self.asked.remove(&session);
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

    fn moves(&mut self, session: String, directory: String) -> Option<Change> {
        if self.moved.get(&session) == Some(&directory)
            || self.moved.len() >= MAX_SESSIONS && !self.moved.contains_key(&session)
        {
            return None;
        }
        self.moved.insert(session.clone(), directory.clone());
        Some(Change::Moved(session, directory))
    }

    /// Only of a turn that runs: a late line after its end tells nothing.
    fn asks(&mut self, session: String) -> Option<Change> {
        (self.runs(&session) && self.asked.insert(session.clone()))
            .then_some(Change::Asked(session))
    }
}
