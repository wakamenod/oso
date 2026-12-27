//! oso's plugins in the processes of native sessions (ADR 0341, section 10): whose each connection
//! on the sessions' socket is, and what it says of its hook and of the turns.
//!
//! Must not depend on: the socket's threads, which stay behind the channel's requests.
//!
//! - Only a session that waits for a plugin takes one, [`Plugins::wait_for`]: one of opencode's.
//! - A plugin may come before the UI knows its session's process, or has its stream. It is held for [`HELD`] at most,
//!   not taken and not heard meanwhile, and judged as any other once a process is known.
//! - The first process proved is the session's plugin's as long as its process runs. It may connect
//!   again, as opencode loads the plugin again; another process is refused, and the person is told.
//! - When oso closes a connection for what came on it, the word ends: the plugin connects again when
//!   it loses one, and must not begin anew so.
//! - What a plugin says gives no permission: a project's own plugin runs in the same process.

use std::time::{Duration, Instant};

use oso_platform::control::Peer;
use serde_json::Value;
use std::sync::mpsc::Sender;

use crate::app::App;
use crate::app::sessions::hosting::native::adopt::Adopting;
use crate::channel::{Connection, Reply, Say};
use crate::sessions::bridge::{Bound, PluginOf, Runs, Starts, plugin_of};
use crate::sessions::driver::opencode::plugin::lines::{self, Refused};
use crate::sessions::driver::opencode::plugin::state::{
    Change, MAX_DIRECTORIES, NotHeld, Standing, Word,
};
use crate::sessions::hosted::{Run, Table};
use crate::sessions::worker::SessionKey;

/// The most connections of one plugin at once: one for each directory, and in a reload two for a
/// moment.
const MAX_OPEN: usize = 2 * MAX_DIRECTORIES;

/// The plugins of the sessions that have one.
#[derive(Debug, Default)]
pub(in crate::app::sessions::hosting::native) struct Plugins(Vec<Plugin>, Vec<Early>, Strangers);

/// When a plugin of no session was last said to be refused.
#[derive(Debug, Default)]
struct Strangers(Option<Instant>);

/// How often that is said: such a plugin tries again every few seconds as long as its opencode runs.
const STRANGER_SAID: Duration = Duration::from_secs(600);

impl Strangers {
    /// Whether one refused at `now` is said.
    fn says(&mut self, now: Instant) -> bool {
        let says = (self.0).is_none_or(|last| now.saturating_duration_since(last) >= STRANGER_SAID);
        if says {
            self.0 = Some(now);
        }
        says
    }
}

/// How long a connection is held that may be the plugin of a session whose process is not known yet.
const HELD: Duration = Duration::from_secs(2);

/// The most connections held.
const MAX_HELD: usize = 16;

/// A connection held until its session's process is known.
#[derive(Debug)]
struct Early {
    connection: Connection,
    peer: Peer,
    starts: Starts,
    above: Option<u32>,
    first: String,
    say: Say,
    reply: Sender<Reply>,
    until: Instant,
}

/// One session's plugin.
#[derive(Debug)]
struct Plugin {
    key: SessionKey,
    word: Word<Connection>,
    /// The process it first came from.
    bound: Option<Bound>,
    /// Its open connections.
    open: Vec<(Connection, Say)>,
}

impl Plugin {
    /// Takes `connection`, which is this plugin's, by its first line.
    fn takes(
        &mut self,
        connection: Connection,
        (first, say): (&str, Say),
        now: Instant,
    ) -> Result<Vec<Change>, NotTaken> {
        let key = self.key;
        if self.open.len() >= MAX_OPEN {
            return Err(NotTaken::TooMany(key));
        }
        let hello = lines::hello(first).map_err(|refused| match refused {
            Refused::Version => NotTaken::Version(key),
            Refused::Unread => NotTaken::Unread(key),
        })?;
        let changes = (self.word.hello(connection, hello, now)).map_err(|why| match why {
            NotHeld::NoHook => NotTaken::NoHook(key),
            NotHeld::TooMany => NotTaken::Directories(key),
            NotHeld::Gone => NotTaken::Gone(key),
        })?;
        self.open.push((connection, say));
        Ok(changes)
    }
}

/// Why a connection was not taken, for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotTaken {
    /// No session's process started it.
    NoSessions,
    /// Another process has said it is this session's plugin.
    Another(SessionKey),
    /// It is one process too deep: the session's program may be a launcher.
    Launched(SessionKey),
    /// Its lines are of another version.
    Version(SessionKey),
    /// Its first line cannot be read.
    Unread(SessionKey),
    /// Its hook does not stand.
    NoHook(SessionKey),
    TooMany(SessionKey),
    /// opencode works in more directories than oso keeps.
    Directories(SessionKey),
    /// The session's plugin was away for too long before.
    Gone(SessionKey),
}

impl Plugins {
    /// Has session `key`'s new process wait for its plugin, which must hold its hook if
    /// `needs_hook`. What a former process's said is forgotten, and its connections close.
    pub(in crate::app::sessions::hosting::native) fn wait_for(
        &mut self,
        key: SessionKey,
        needs_hook: bool,
    ) {
        self.0.retain(|plugin| plugin.key != key);
        self.0.push(Plugin {
            key,
            word: Word::new(needs_hook),
            bound: None,
            open: Vec::new(),
        });
    }

    /// Takes the connection of `peer`, by its `starts`, if it is the plugin of one of
    /// the sessions here, whose processes `child` gives. `above` is its parent's parent. A session's
    /// plugin that is refused ends its word.
    fn came(
        &mut self,
        connection: Connection,
        (peer, starts, above): (&Peer, Starts, Option<u32>),
        (first, say): (&str, Say),
        child: impl Fn(SessionKey) -> Option<Runs>,
        now: Instant,
    ) -> Result<(SessionKey, Vec<Change>), NotTaken> {
        let sessions = (self.0.iter()).map(|plugin| (child(plugin.key), plugin.bound));
        let index = match plugin_of(peer, starts, above, sessions) {
            PluginOf::Its(index) => index,
            PluginOf::Another(index) => return Err(NotTaken::Another(self.0[index].key)),
            PluginOf::Launched(index) => return Err(NotTaken::Launched(self.0[index].key)),
            PluginOf::No => return Err(NotTaken::NoSessions),
        };
        let plugin = &mut self.0[index];
        let taken = plugin.takes(connection, (first, say), now);
        if taken.is_err() {
            // opencode runs the plugin in a directory that oso does not hear.
            plugin.word.end();
        }
        // One bound already is this same process, or a former process of the session's.
        plugin.bound = Bound::of(peer, starts.process);
        taken.map(|changes| (plugin.key, changes))
    }

    /// What `line` of `connection` changed. One that is no line of the plugin's closes it, and the
    /// word ends with it: oso's plugin would connect again.
    fn said(&mut self, connection: Connection, line: &str) -> Option<(SessionKey, Change)> {
        let plugin = self.of(connection)?;
        match lines::line(line) {
            Some(line) => (plugin.word.line(connection, line)).map(|change| (plugin.key, change)),
            None => {
                plugin.open.retain(|&(open, _)| open != connection);
                plugin.word.end();
                None
            }
        }
    }

    /// `connection` sent too many lines, and closes: its session's word ends with it. The session.
    fn flooded(&mut self, connection: Connection) -> Option<SessionKey> {
        let plugin = self.of(connection)?;
        plugin.word.end();
        Some(plugin.key)
    }

    /// The sessions that wait for a plugin or have one.
    pub(in crate::app::sessions::hosting::native) fn keys(&self) -> Vec<SessionKey> {
        self.0.iter().map(|plugin| plugin.key).collect()
    }

    /// Whether session `key`'s hook stands; `None` for a session that has no plugin.
    pub(in crate::app::sessions::hosting::native) fn standing(
        &mut self,
        key: SessionKey,
        now: Instant,
    ) -> Option<Standing> {
        let plugin = self.0.iter_mut().find(|plugin| plugin.key == key)?;
        Some(plugin.word.standing(now))
    }

    /// When [`Plugins::standing`] may say something else of session `key` with nothing heard.
    pub(in crate::app::sessions::hosting::native) fn changes_at(
        &self,
        key: SessionKey,
        now: Instant,
    ) -> Option<Instant> {
        let plugin = self.0.iter().find(|plugin| plugin.key == key)?;
        plugin.word.changes_at(now)
    }

    /// Whether a turn runs in session `key`'s conversation `session`, and whether one does in another
    /// session of its process, as its plugin says.
    pub(in crate::app::sessions::hosting::native) fn runs(
        &self,
        key: SessionKey,
        session: &str,
    ) -> (bool, bool) {
        let plugin = self.0.iter().find(|plugin| plugin.key == key);
        plugin.map_or((false, false), |plugin| {
            (plugin.word.runs(session), plugin.word.others_run(session))
        })
    }

    /// Has session `key`'s plugin stop the turn of its conversation `session`. Whether that went.
    pub(in crate::app::sessions::hosting::native) fn interrupt(
        &self,
        key: SessionKey,
        session: &str,
    ) -> bool {
        let Some(plugin) = self.0.iter().find(|plugin| plugin.key == key) else {
            return false;
        };
        let newest = plugin.word.connection();
        let say = (plugin.open.iter()).find(|(open, _)| Some(*open) == newest);
        (say.zip(lines::interrupt(session))).is_some_and(|((_, say), line)| say.say(line))
    }

    /// Has session `key`'s plugin stop every turn that runs in its process, a subagent's too, but the one of
    /// `spared`. Whether any was told.
    pub(in crate::app::sessions::hosting::native) fn interrupt_all(
        &self,
        key: SessionKey,
        spared: Option<&str>,
    ) -> bool {
        let running = (self.0.iter().find(|plugin| plugin.key == key))
            .map_or_else(Vec::new, |plugin| plugin.word.running());
        let mut told = false;
        for session in running {
            if Some(session) != spared {
                told |= self.interrupt(key, session);
            }
        }
        told
    }

    /// Session `key`'s process ended: its plugin's word with it.
    pub(in crate::app::sessions::hosting::native) fn forget(&mut self, key: SessionKey) {
        self.0.retain(|plugin| plugin.key != key);
    }

    /// Whether the process of a session here started `peer`.
    fn are_of(
        &self,
        (peer, starts, above): (&Peer, Starts, Option<u32>),
        child: impl Fn(SessionKey) -> Option<Runs>,
    ) -> bool {
        let sessions = (self.0.iter()).map(|plugin| (child(plugin.key), plugin.bound));
        !matches!(plugin_of(peer, starts, above, sessions), PluginOf::No)
    }

    /// Whether a session waits whose process `child` does not know yet.
    fn waits(&self, child: impl Fn(SessionKey) -> Option<Runs>) -> bool {
        self.0.iter().any(|plugin| child(plugin.key).is_none())
    }

    /// Whether a connection that no session's process here is known to have started is held: a
    /// session waits for its own, and there is room.
    fn holds(
        &self,
        from: (&Peer, Starts, Option<u32>),
        child: impl Fn(SessionKey) -> Option<Runs> + Copy,
    ) -> bool {
        self.has_room() && !self.are_of(from, child) && self.waits(child)
    }

    /// Whether one more connection may be held.
    fn has_room(&self) -> bool {
        self.1.len() < MAX_HELD
    }

    /// The first of the held to be judged again: once no session waits for its process, or its
    /// time is over.
    fn next_early(&mut self, waits: bool, now: Instant) -> Option<Early> {
        let due = |early: &Early| !waits || early.until <= now;
        let at = self.1.iter().position(due)?;
        Some(self.1.remove(at))
    }

    /// When the first held is judged at the latest.
    pub(in crate::app::sessions::hosting::native) fn held_until(&self) -> Option<Instant> {
        self.1.iter().map(|early| early.until).min()
    }

    /// `connection` went.
    pub(super) fn gone(&mut self, connection: Connection, now: Instant) {
        self.1.retain(|early| early.connection != connection);
        for plugin in &mut self.0 {
            plugin.open.retain(|&(open, _)| open != connection);
            plugin.word.closed(connection, now);
        }
    }

    /// The socket stopped, and with it every connection: their ends are not heard any more.
    pub(super) fn all_gone(&mut self, now: Instant) {
        self.1.clear();
        for plugin in &mut self.0 {
            for (connection, _) in std::mem::take(&mut plugin.open) {
                plugin.word.closed(connection, now);
            }
        }
    }

    fn of(&mut self, connection: Connection) -> Option<&mut Plugin> {
        (self.0.iter_mut()).find(|plugin| plugin.open.iter().any(|&(open, _)| open == connection))
    }
}

/// The process of session `key` that runs in `table`, if it is known and what the session's plugin
/// says can be heard: while `adopting` takes the session over, its stream is not here yet.
fn child_of(table: &Table, adopting: &Adopting, key: SessionKey) -> Option<Runs> {
    let session = table.get(key)?;
    match session.run {
        Run::Running { child } if !adopting.takes(key) => child.map(|pid| Runs {
            pid,
            carried: session.carried,
            started: session.started,
        }),
        _ => None,
    }
}

impl App {
    /// A connection says it is a session's plugin: answers whether it is taken, and tells the
    /// person why it is not where a session of theirs is concerned.
    pub(super) fn plugin_came(
        &mut self,
        connection: Connection,
        from: (&Peer, Starts, Option<u32>),
        said: (&str, Say),
        reply: &Sender<Reply>,
    ) {
        self.judge_plugin(connection, from, said, reply, true);
    }

    /// Judges the held connections whose time came: each session's process is known, or the
    /// connection waited long enough.
    pub(in crate::app::sessions::hosting::native) fn judge_early_plugins(&mut self) {
        let table = &self.hosting.table;
        let adopting = &self.hosting.natives.resuming.adopting;
        let plugins = &mut self.hosting.natives.permissions.plugins;
        let waits = plugins.waits(|key| child_of(table, adopting, key));
        while let Some(early) =
            (self.hosting.natives.permissions.plugins).next_early(waits, Instant::now())
        {
            let from = (&early.peer, early.starts, early.above);
            let said = (early.first.as_str(), early.say);
            self.judge_plugin(early.connection, from, said, &early.reply, false);
        }
    }

    /// [`App::plugin_came`], which may `hold` the connection.
    fn judge_plugin(
        &mut self,
        connection: Connection,
        from: (&Peer, Starts, Option<u32>),
        said: (&str, Say),
        reply: &Sender<Reply>,
        hold: bool,
    ) {
        self.refresh_running_children();
        let now = Instant::now();
        let table = &self.hosting.table;
        let adopting = &self.hosting.natives.resuming.adopting;
        let child = |key| child_of(table, adopting, key);
        let plugins = &mut self.hosting.natives.permissions.plugins;
        // Its session's process may be one the start thread has not said yet, or be taken over.
        if hold && plugins.holds(from, child) {
            plugins.1.push(Early {
                connection,
                peer: from.0.clone(),
                starts: from.1,
                above: from.2,
                first: said.0.to_owned(),
                say: said.1,
                reply: reply.clone(),
                until: now + HELD,
            });
            return;
        }
        let taken = plugins.came(connection, from, said, child, now);
        let _ = reply.send(Ok(Value::Bool(taken.is_ok())));
        let name = |key| (self.hosting.table.get(key)).map(|session| session.name.clone());
        let (key, why) = match taken {
            Ok((key, changes)) => {
                if let Some(name) = name(key) {
                    self.agent_log(&format!("session {name}'s plugin connected"));
                }
                self.opencode_turned(key, changes);
                return;
            }
            Err(NotTaken::NoSessions) => {
                if self.hosting.natives.permissions.plugins.2.says(now) {
                    self.agent_log("refused a plugin that no session's process started");
                }
                return;
            }
            Err(NotTaken::Another(key)) => (key, "came from a second process"),
            Err(NotTaken::Launched(key)) => (
                key,
                "came from one process too deep; if [sessions] opencode names a launcher, name the \
                 program itself",
            ),
            Err(NotTaken::Version(key)) => (key, "is of another version"),
            Err(NotTaken::Unread(key)) => (key, "sent a first line oso cannot read"),
            Err(NotTaken::NoHook(key)) => (key, "does not hold back what must be asked"),
            Err(NotTaken::TooMany(key)) => (key, "has too many connections"),
            Err(NotTaken::Directories(key)) => (key, "works in too many directories"),
            Err(NotTaken::Gone(key)) => (key, "came back too late"),
        };
        if let Some(name) = name(key) {
            let said = format!("Session {name}'s plugin was refused: it {why}");
            self.agent_log(&said);
            self.editor.error(said);
        }
    }

    /// A line of a plugin that was taken: what stands is looked at after the event.
    pub(super) fn plugin_said(&mut self, connection: Connection, line: &str) {
        let plugins = &mut self.hosting.natives.permissions.plugins;
        if let Some((key, change)) = plugins.said(connection, line) {
            log::debug!("session {key:?}'s plugin: {change:?}");
            self.opencode_turned(key, vec![change]);
        }
    }

    /// A plugin sent too many lines, and its connection closes: the person is told.
    pub(super) fn plugin_flooded(&mut self, connection: Connection) {
        let plugins = &mut self.hosting.natives.permissions.plugins;
        let Some(key) = plugins.flooded(connection) else {
            return;
        };
        if let Some(session) = self.hosting.table.get(key) {
            let name = session.name.clone();
            self.editor.error(format!(
                "Session {name}'s plugin sent too many lines, so oso closed its connection"
            ));
        }
    }
}

#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod tests;
