//! oso's plugins in the processes of native sessions (ADR 0341, section 10): whose each connection
//! on the sessions' socket is, and what it says of its hook and of the turns.
//!
//! Must not depend on: the socket's threads, which stay behind the channel's requests.
//!
//! - Only a session that waits for a plugin takes one, [`Plugins::wait_for`]. None does before
//!   ADR 0341's step 6.6.
//! - The first process proved is the session's plugin's as long as its process runs. It may connect
//!   again, as opencode loads the plugin again; another process is refused, and the person is told.
//! - What a plugin says gives no permission: a project's own plugin runs in the same process.

use std::time::{Instant, SystemTime};

use oso_platform::control::Peer;
use serde_json::Value;
use std::sync::mpsc::Sender;

use crate::app::App;
use crate::channel::{Connection, Reply, Say};
use crate::sessions::bridge::{Bound, PluginOf, plugin_of};
use crate::sessions::driver::opencode::plugin::lines::{self, Refused};
use crate::sessions::driver::opencode::plugin::state::{Change, MAX_DIRECTORIES, NotHeld, Word};
use crate::sessions::hosted::Run;
use crate::sessions::worker::SessionKey;

/// The most connections of one plugin at once: one for each directory, and in a reload two for a
/// moment.
const MAX_OPEN: usize = 2 * MAX_DIRECTORIES;

/// The plugins of the sessions that have one.
#[derive(Debug, Default)]
pub(super) struct Plugins(Vec<Plugin>);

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
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6.6")
    )]
    fn wait_for(&mut self, key: SessionKey, needs_hook: bool) {
        self.0.retain(|plugin| plugin.key != key);
        self.0.push(Plugin {
            key,
            word: Word::new(needs_hook),
            bound: None,
            open: Vec::new(),
        });
    }

    /// Takes the connection of `peer`, which started at `started`, if it is the plugin of one of
    /// the sessions here, whose processes `child` gives. `above` is its parent's parent. A session's
    /// plugin that is refused ends its word.
    fn came(
        &mut self,
        connection: Connection,
        (peer, started, above): (&Peer, Option<SystemTime>, Option<u32>),
        (first, say): (&str, Say),
        child: impl Fn(SessionKey) -> Option<u32>,
        now: Instant,
    ) -> Result<(SessionKey, Vec<Change>), NotTaken> {
        let sessions = (self.0.iter()).map(|plugin| (child(plugin.key), plugin.bound));
        let index = match plugin_of(peer, started, above, sessions) {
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
        plugin.bound = Bound::of(peer, started);
        taken.map(|changes| (plugin.key, changes))
    }

    /// What `line` of `connection` changed. One that is no line of the plugin's closes it.
    fn said(&mut self, connection: Connection, line: &str) -> Option<(SessionKey, Change)> {
        let plugin = self.of(connection)?;
        match lines::line(line) {
            Some(line) => (plugin.word.line(connection, line)).map(|change| (plugin.key, change)),
            None => {
                plugin.open.retain(|&(open, _)| open != connection);
                None
            }
        }
    }

    /// `connection` went.
    pub(super) fn gone(&mut self, connection: Connection, now: Instant) {
        for plugin in &mut self.0 {
            plugin.open.retain(|&(open, _)| open != connection);
            plugin.word.closed(connection, now);
        }
    }

    /// The socket stopped, and with it every connection: their ends are not heard any more.
    pub(super) fn all_gone(&mut self, now: Instant) {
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

impl App {
    /// A connection says it is a session's plugin: answers whether it is taken, and tells the
    /// person why it is not where a session of theirs is concerned.
    pub(super) fn plugin_came(
        &mut self,
        connection: Connection,
        from: (&Peer, Option<SystemTime>, Option<u32>),
        said: (&str, Say),
        reply: &Sender<Reply>,
    ) {
        self.refresh_running_children();
        let table = &self.hosting.table;
        let child = |key| match table.get(key)?.run {
            Run::Running { child } => child,
            _ => None,
        };
        let plugins = &mut self.hosting.natives.permissions.plugins;
        let taken = plugins.came(connection, from, said, child, Instant::now());
        let _ = reply.send(Ok(Value::Bool(taken.is_ok())));
        let name = |key| (self.hosting.table.get(key)).map(|session| session.name.clone());
        let (key, why) = match taken {
            Ok((key, _)) => {
                if let Some(name) = name(key) {
                    self.agent_log(&format!("session {name}'s plugin connected"));
                }
                return;
            }
            Err(NotTaken::NoSessions) => {
                self.agent_log("refused a plugin that no session's process started");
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

    /// A line of a plugin that was taken. Its change is the session's from ADR 0341's step 6.6 on.
    pub(super) fn plugin_said(&mut self, connection: Connection, line: &str) {
        let plugins = &mut self.hosting.natives.permissions.plugins;
        if let Some((key, change)) = plugins.said(connection, line) {
            log::debug!("session {key:?}'s plugin: {change:?}");
        }
    }

    /// A plugin sent too many lines, and its connection closes: the person is told.
    pub(super) fn plugin_flooded(&mut self, connection: Connection) {
        let plugins = &mut self.hosting.natives.permissions.plugins;
        let Some(key) = plugins.of(connection).map(|plugin| plugin.key) else {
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
mod tests;
