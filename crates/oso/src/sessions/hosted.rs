//! The sessions oso hosts and remembers (ADR 0121): each one's identity, its terminal buffer,
//! its `claude`'s process while it runs, its baseline (ADR 0122), the bridge connection that
//! holds it, and a native session's bridge's connection to the sessions' socket, which asks the
//! person's permission (ADR 0165, step 2). The app keeps one table; nothing here reads a file or starts a process.
//!
//! Must not depend on: `app`, `dispatch` or threads; the app changes the table as its
//! sessions start, end and are remembered, and the channel's connections are only named.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::BufferId;

mod claims;
use super::bridge::Bound;
use super::driver::Driver;
use super::identity::Origin;
use super::identity::{SessionId, unique_name};
use super::record::Remembered;
use super::spaces::belongs::Belongs;
use super::state::Exit;
use super::worker::SessionKey;
use crate::channel::Connection;
pub use claims::Claim;

/// Where a hosted session's `claude` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    /// Being started on its thread.
    Starting,
    /// Running as this process, while it is not reaped.
    Running { child: Option<u32> },
    /// Not running: remembered from an earlier oso, ended with status 0, or archived.
    Stopped,
    /// Ended otherwise.
    Failed,
}

impl Run {
    /// How lists show it: `*Worktrees*` and the agents' session tools alike.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running { .. } => "running",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

/// One hosted session.
#[derive(Debug, Clone)]
pub struct Hosted {
    pub key: SessionKey,
    pub id: SessionId,
    pub name: String,
    pub directory: PathBuf,
    /// The project root it runs in, if any, for its space (ADR 0121 step 3).
    pub root: Option<PathBuf>,
    /// The session that started it, if any.
    pub parent: Option<SessionId>,
    /// How it started (ADR 0135).
    pub origin: Origin,
    /// The brief of a session an agent started without asking, for `session-explain`; kept
    /// in memory only, never in the record (ADR 0135, as built).
    pub unasked_brief: Option<Arc<str>>,
    /// Its terminal buffer, once it has one.
    pub buffer: Option<BufferId>,
    pub run: Run,
    /// Its baseline's tree id (ADR 0122), once taken.
    pub baseline: Option<String>,
    /// The issue space it belongs to, once it joined one (ADR 0136), or none (ADR 0194).
    pub space: Belongs,
    /// The directories it also reads, as they were checked (ADR 0136, step 4b).
    pub reads: Vec<crate::sessions::spaces::Member>,
    /// The model a tool started it with, its own `--model` on each of its lines (ADR 0121, "A
    /// start's model, as amended"), kept in the record.
    pub model: Option<String>,
    /// Its own wake rule, and its wakes turned off as an orchestrator (ADR 0302), kept in the
    /// record.
    pub wake: crate::sessions::wake::Own,
    pub pinned: bool,
    /// Archived with `C-x k`: not brought back at start, until step 3's list restores it.
    pub archived: bool,
    /// A native session (ADR 0165): `claude -p` shown in oso's rows, not a terminal.
    pub native: bool,
    /// What it runs on (ADR 0341).
    pub driver: Driver,
    /// Its conversation as opencode names it, once there is one.
    pub conversation: Option<String>,
    /// When it last changed, in ms since the epoch.
    pub changed: u64,
    /// The bridge connection that holds it, at most one.
    pub bridge: Option<Connection>,
    /// A native session's bridge's connection to the sessions' socket, which asks the person's
    /// permission for its calls (ADR 0165, step 2), at most one. A connection of that socket,
    /// never of the agent channel's, whose numbers it may share.
    pub permission_bridge: Option<Connection>,
    /// The process that first held its bridge slot on the channel while its `claude` runs
    /// (`sessions::bridge::Bound`); cleared when that `claude` ends or another starts. Never
    /// in the record; a restart carries it with a terminal session (ADR 0133).
    pub bridge_bound: Option<Bound>,
    /// As `bridge_bound`, for its slot on the sessions' socket. Not carried itself: a native
    /// session carried running (ADR 0281) has it from its carried `bridge_bound`, as its
    /// channel slot is tied to the same process.
    pub permission_bound: Option<Bound>,
    /// Whether its running `claude` came over a restart, `oso dev`'s or `oso-restart`'s: it is
    /// no longer oso's child, so its id could be another's once it ends (ADR 0120, step 11).
    /// Until [`Hosted::started_here`]: a `claude` started in this instance is oso's own.
    pub carried: bool,
    /// The name its running `claude` was given with `--name`, once a rename changed the
    /// record's since it started (ADR 0155): what Claude Code knows it by until its next start
    /// or resume, where the registry does not say. `None`: the record's name.
    pub launched_as: Option<String>,
    /// While `carried`, when that `claude` started, as the instance before read it: a bridge's
    /// parent must have started then too, and with no start known, no bridge is believed
    /// unasked.
    pub started: Option<std::time::SystemTime>,
    /// Its TUI's `claude` (ADR 0165, part 4d-2), from its start until its end is seen reaped,
    /// or a native resume saw it gone: a native resume of the session waits for it first.
    /// Kept in memory only.
    pub tui_process: Option<TuiProcess>,
}

/// A TUI session's `claude` process, as its start thread found it (ADR 0165, part 4d-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiProcess {
    pub pid: u32,
    /// When it started, as the system said just after the spawn; `None` if it did not say,
    /// and then any process with the id counts as it.
    pub started: Option<std::time::SystemTime>,
}

impl Hosted {
    /// What the record keeps of it: no screen and no transcript text.
    pub fn remembered(&self) -> Remembered {
        Remembered {
            id: self.id.clone(),
            name: self.name.clone(),
            directory: self.directory.clone(),
            root: self.root.clone(),
            parent: self.parent.clone(),
            origin: self.origin,
            pinned: self.pinned,
            archived: self.archived,
            native: self.native,
            driver: self.driver,
            conversation: self.conversation.clone(),
            changed: self.changed,
            baseline: self.baseline.clone(),
            space: self.space.clone(),
            reads: self.reads.clone(),
            model: self.model.clone(),
            wake: self.wake,
        }
    }

    /// Whether its `claude` runs, or is being started.
    pub fn runs(&self) -> bool {
        matches!(self.run, Run::Starting | Run::Running { .. })
    }

    /// Its start thread started its `claude` in this instance, as `child`: oso's own child,
    /// so whatever came over a restart (`carried`, `started`) no longer says anything of it,
    /// and its bridges are judged as any started here are.
    pub fn started_here(&mut self, child: Option<u32>) {
        self.run = Run::Running { child };
        self.carried = false;
        self.started = None;
        self.bridge_bound = None;
        self.permission_bound = None;
    }
}

/// The table.
#[derive(Debug, Default)]
pub struct Table {
    sessions: Vec<Hosted>,
    next_key: SessionKey,
    /// Every id this instance has held, so that writing the record keeps only another
    /// instance's sessions besides these.
    known: HashSet<SessionId>,
    /// Names held for sessions whose start thread runs, with their directory, by key.
    pending: Vec<(SessionKey, PathBuf, String)>,
}

/// What a new session is made of, besides the name and directory it held.
#[derive(Debug, Clone)]
pub struct New {
    pub id: SessionId,
    pub root: Option<PathBuf>,
    pub parent: Option<SessionId>,
    pub origin: Origin,
    /// The brief, kept only for a session started without asking.
    pub unasked_brief: Option<Arc<str>>,
    pub changed: u64,
    /// A native session (ADR 0165).
    pub native: bool,
    /// What it runs on.
    pub driver: Driver,
    /// The model a tool started it with.
    pub model: Option<String>,
}

impl Table {
    /// Holds a name for a session about to be got ready in `directory`, from `base`, and
    /// gives the key it will have and the name.
    pub fn reserve(&mut self, directory: &Path, base: &str) -> (SessionKey, String) {
        let name = self.name_in(directory, base);
        self.next_key += 1;
        let key = self.next_key;
        self.pending.push((key, directory.to_owned(), name.clone()));
        (key, name)
    }

    /// The directory session `key` runs in, or will once it is ready.
    pub fn directory(&self, key: SessionKey) -> Option<&Path> {
        self.get(key)
            .map(|session| session.directory.as_path())
            .or_else(|| {
                self.pending
                    .iter()
                    .find(|(k, ..)| *k == key)
                    .map(|(_, directory, _)| directory.as_path())
            })
    }

    /// The name `key` holds, and lets it go: its start was refused.
    pub fn release(&mut self, key: SessionKey) -> Option<(PathBuf, String)> {
        let index = self.pending.iter().position(|(k, ..)| *k == key)?;
        let (_, directory, name) = self.pending.remove(index);
        Some((directory, name))
    }

    /// Adds the session `key` held its name for, with its id, now that it is ready.
    pub fn add(&mut self, key: SessionKey, new: New) -> Option<&mut Hosted> {
        let (directory, name) = self.release(key)?;
        self.known.insert(new.id.clone());
        self.sessions.push(Hosted {
            key,
            id: new.id,
            name,
            directory,
            root: new.root,
            parent: new.parent,
            origin: new.origin,
            unasked_brief: new.unasked_brief,
            buffer: None,
            run: Run::Starting,
            baseline: None,
            space: Belongs::NotPlaced,
            reads: Vec::new(),
            model: new.model,
            wake: crate::sessions::wake::Own::default(),
            pinned: false,
            archived: false,
            native: new.native,
            driver: new.driver,
            conversation: None,
            changed: new.changed,
            bridge: None,
            permission_bridge: None,
            bridge_bound: None,
            permission_bound: None,
            carried: false,
            launched_as: None,
            started: None,
            tui_process: None,
        });
        self.sessions.last_mut()
    }

    /// Takes the sessions an earlier oso remembered, stopped, and gives the keys of those to
    /// bring back: not archived, and not held already. Archived ones are kept, unseen, so that
    /// the record still has them.
    pub fn recall(&mut self, remembered: Vec<Remembered>) -> Vec<SessionKey> {
        let mut back = Vec::new();
        for session in remembered {
            if self.known.contains(&session.id) {
                // One carried over a restart before the record was read: its space is the
                // record's.
                let held = self.sessions.iter_mut().find(|held| held.id == session.id);
                if let Some(held) = held {
                    if !held.space.is_placed() {
                        held.space = session.space;
                    }
                    if held.reads.is_empty() {
                        held.reads = session.reads;
                    }
                    if held.model.is_none() {
                        held.model = session.model;
                    }
                    // A restart does not carry it: the record's (ADR 0302, step 2b).
                    if held.wake == crate::sessions::wake::Own::default() {
                        held.wake = session.wake;
                    }
                }
                continue;
            }
            self.next_key += 1;
            let key = self.next_key;
            self.known.insert(session.id.clone());
            if !session.archived {
                back.push(key);
            }
            self.sessions.push(Hosted {
                key,
                id: session.id,
                name: session.name,
                directory: session.directory,
                root: session.root,
                parent: session.parent,
                origin: session.origin,
                unasked_brief: None,
                buffer: None,
                run: Run::Stopped,
                baseline: session.baseline,
                space: session.space,
                reads: session.reads,
                model: session.model,
                wake: session.wake,
                pinned: session.pinned,
                native: session.native,
                driver: session.driver,
                conversation: session.conversation,
                archived: session.archived,
                changed: session.changed,
                bridge: None,
                permission_bridge: None,
                bridge_bound: None,
                permission_bound: None,
                carried: false,
                launched_as: None,
                started: None,
                tui_process: None,
            });
        }
        back
    }

    /// Drops session `key`, which started and was written in the record, but leaves nothing to
    /// keep: a native session given no message (ADR 0165, step 2). Its id stays known, so the
    /// next record written drops its line, as [`Table::prune`]'s.
    pub fn drop_started(&mut self, key: SessionKey) {
        if let Some(index) = self.sessions.iter().position(|session| session.key == key) {
            self.sessions.remove(index);
        }
    }

    /// Drops session `key`, which never started: nothing remembers it.
    pub fn forget(&mut self, key: SessionKey) {
        if let Some(index) = self.sessions.iter().position(|session| session.key == key) {
            let session = self.sessions.remove(index);
            self.known.remove(&session.id);
        }
    }

    /// Whether session `key` runs on opencode. One whose start is under way is not here yet, as a fork is: its order
    /// says what it runs on.
    pub fn on_opencode(&self, key: SessionKey) -> bool {
        self.get(key)
            .is_some_and(|session| session.driver == Driver::Opencode)
    }

    pub fn get(&self, key: SessionKey) -> Option<&Hosted> {
        self.sessions.iter().find(|session| session.key == key)
    }

    pub fn get_mut(&mut self, key: SessionKey) -> Option<&mut Hosted> {
        self.sessions.iter_mut().find(|session| session.key == key)
    }

    /// Whether a session oso hosts runs, or is being started, in `directory`.
    pub fn runs_in(&self, directory: &Path) -> bool {
        self.sessions.iter().any(|session| {
            session.runs() && oso_core::project::same_place(&session.directory, directory)
        }) || self
            .pending
            .iter()
            .any(|(_, pending, _)| oso_core::project::same_place(pending, directory))
    }

    /// Archives the sessions not archived yet whose directory is `path` or under it, as a
    /// removal of the worktree at `path` does once git removed it (ADR 0121, "Removal archives
    /// its sessions"): those that do not run, and those that run still only as oso hung them
    /// up, as `hung_up` says of each key. Gives their ids.
    pub fn archive_under(
        &mut self,
        path: &Path,
        hung_up: impl Fn(SessionKey) -> bool,
    ) -> Vec<SessionId> {
        self.sessions
            .iter_mut()
            .filter(|session| !session.archived && session.directory.starts_with(path))
            .filter(|session| !session.runs() || hung_up(session.key))
            .map(|session| {
                session.archived = true;
                session.id.clone()
            })
            .collect()
    }

    /// The sessions, in the order they came.
    pub fn all(&self) -> &[Hosted] {
        &self.sessions
    }

    /// Keeps at most [`MAX_SESSIONS`](super::record::MAX_SESSIONS) sessions, so that the table
    /// and each record written stay bounded in a long-running oso: past that, the ones that do
    /// not run go, archived ones first, then unpinned ones, each the one that changed longest
    /// ago. Their ids stay known, so the record drops them too. Returns the keys and ids of those
    /// that went, each with its buffer if it had one, which holds no session any more.
    pub fn prune(&mut self) -> Vec<(SessionKey, SessionId, Option<BufferId>)> {
        let mut gone = Vec::new();
        while self.sessions.len() > super::record::MAX_SESSIONS {
            let oldest = self
                .sessions
                .iter()
                .enumerate()
                .filter(|(_, session)| !session.runs())
                .min_by_key(|(_, session)| (!session.archived, session.pinned, session.changed))
                .map(|(at, _)| at);
            let Some(at) = oldest else { break };
            let session = self.sessions.remove(at);
            gone.push((session.key, session.id, session.buffer));
        }
        gone
    }

    /// The names held for sessions whose start thread runs, which a rename may not take
    /// (ADR 0155).
    pub fn held_names(&self) -> impl Iterator<Item = &str> {
        self.pending.iter().map(|(.., name)| name.as_str())
    }

    /// Every hosted session.
    pub fn iter(&self) -> impl Iterator<Item = &Hosted> {
        self.sessions.iter()
    }

    /// Whose words a start by `origin` sends first, as the session's rows say it (ADR 0165, "The
    /// rows' colours"): the session `parent`'s, by its name now; `None` for the person's.
    pub fn brief_from(&self, origin: Origin, parent: Option<&SessionId>) -> Option<String> {
        if origin == Origin::Person {
            return None;
        }
        let parent = parent.and_then(|id| self.iter().find(|session| &session.id == id));
        Some(match parent {
            Some(parent) => format!("session {}", parent.name),
            None => "another session".to_owned(),
        })
    }

    /// The same of the start of session `id`, `None` too if it is not here.
    pub fn started_by(&self, id: &SessionId) -> Option<String> {
        let session = self.iter().find(|session| &session.id == id)?;
        self.brief_from(session.origin, session.parent.as_ref())
    }

    /// The session whose terminal is `buffer`.
    pub fn by_buffer(&self, buffer: BufferId) -> Option<&Hosted> {
        self.sessions
            .iter()
            .find(|session| session.buffer == Some(buffer))
    }

    /// The session the bridge connection `connection` holds.
    pub fn by_connection(&self, connection: Connection) -> Option<&Hosted> {
        self.sessions
            .iter()
            .find(|session| session.bridge == Some(connection))
    }

    /// A name for a new session in `directory`, from `base`, unlike that of every session not
    /// archived, wherever it runs, and every session's in `directory`, hosted, remembered or
    /// held (ADR 0275): a name is shared only with an archived session elsewhere.
    fn name_in(&self, directory: &Path, base: &str) -> String {
        let held = self.pending.iter().map(|(.., name)| name.as_str());
        let taken = self
            .sessions
            .iter()
            .filter(|session| !session.archived || session.directory == directory)
            .map(|session| session.name.as_str())
            .chain(held);
        unique_name(base, taken)
    }

    /// The session `key`'s `claude` ended with `status`, or a signal: stopped or failed.
    pub fn ended(&mut self, key: SessionKey, status: Option<i32>, changed: u64) -> Option<Exit> {
        let session = self.get_mut(key)?;
        let exit = exit_of(status);
        session.run = match exit {
            Exit::Stopped => Run::Stopped,
            Exit::Failed => Run::Failed,
        };
        session.changed = changed;
        session.bridge = None;
        session.permission_bridge = None;
        session.bridge_bound = None;
        session.permission_bound = None;
        Some(exit)
    }

    /// Every session, archived ones too, for the record.
    pub fn remembered(&self) -> Vec<Remembered> {
        self.sessions.iter().map(Hosted::remembered).collect()
    }

    /// Every id this instance has held.
    pub fn known(&self) -> &HashSet<SessionId> {
        &self.known
    }
}

/// How an end reads: status 0 is stopped; another status or a signal is failed. A session oso
/// ends itself, with `C-x k`, is archived with its buffer and never reported as ended.
pub fn exit_of(status: Option<i32>) -> Exit {
    if status == Some(0) {
        Exit::Stopped
    } else {
        Exit::Failed
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_platform::control::{Peer, PeerProcess};

    use super::{Claim, New, Run, Table, exit_of};
    use crate::channel::Connection;
    use crate::sessions::bridge::Starts;
    use crate::sessions::driver::Driver;
    use crate::sessions::identity::Origin;
    use crate::sessions::identity::SessionId;
    use crate::sessions::record::Remembered;
    use crate::sessions::state::Exit;

    fn new(n: u8) -> New {
        New {
            native: false,
            driver: Driver::Claude,
            model: None,
            id: SessionId::from_random([n; 16]),
            root: None,
            parent: None,
            origin: Origin::Person,
            unasked_brief: None,
            changed: 1,
        }
    }

    fn add(table: &mut Table, n: u8, directory: &str, base: &str) -> u64 {
        let (key, _) = table.reserve(Path::new(directory), base);
        table.add(key, new(n)).unwrap().key
    }

    /// A fork asks for its earlier turns before it is in the table, and is Claude Code's.
    #[test]
    fn a_session_not_here_yet_is_not_on_opencode() {
        let mut table = Table::default();
        let (key, _) = table.reserve(Path::new("/p"), "fork");
        assert!(table.get(key).is_none() && !table.on_opencode(key));
        for (n, driver) in [(1, Driver::Claude), (2, Driver::Opencode)] {
            let key = add(&mut table, n, "/p", "a");
            table.get_mut(key).unwrap().driver = driver;
            assert_eq!(table.on_opencode(key), driver == Driver::Opencode);
        }
    }

    #[test]
    fn an_agents_start_says_whose_its_first_message_is() {
        let mut table = Table::default();
        let parent = add(&mut table, 1, "/p", "oso-2");
        let parent = table.get(parent).unwrap().id.clone();
        let gone = SessionId::from_random([9; 16]);
        let name = Some("session oso-2".to_owned());
        let other = Some("another session".to_owned());
        for origin in [Origin::Answered, Origin::Unasked, Origin::Unknown] {
            assert_eq!(table.brief_from(origin, Some(&parent)), name);
            assert_eq!(table.brief_from(origin, Some(&gone)), other);
            assert_eq!(table.brief_from(origin, None), other);
            let (key, _) = table.reserve(Path::new("/q"), "child");
            let child = New {
                origin,
                parent: Some(parent.clone()),
                ..new(2)
            };
            let child = table.add(key, child).unwrap().id.clone();
            assert_eq!(table.started_by(&child), name);
            table.forget(key);
        }
        // The person's hand-off, which has a parent too.
        assert_eq!(table.brief_from(Origin::Person, Some(&parent)), None);
        assert_eq!(table.started_by(&parent), None);
        assert_eq!(table.started_by(&gone), None);
    }

    fn remembered(n: u8, archived: bool) -> Remembered {
        Remembered {
            native: false,
            driver: Driver::Claude,
            conversation: None,
            id: SessionId::from_random([n; 16]),
            name: format!("r{n}"),
            directory: PathBuf::from("/p"),
            root: None,
            parent: None,
            origin: Origin::Person,
            pinned: false,
            archived,
            changed: 5,
            baseline: None,
            space: Default::default(),
            reads: Vec::new(),
            model: None,
            wake: Default::default(),
        }
    }

    /// One in no space stays there over a start and a restart, which carries no space.
    #[test]
    fn the_mark_for_no_space_comes_back_with_the_record() {
        use crate::sessions::spaces::belongs::Belongs;
        let mut table = Table::default();
        let carried = add(&mut table, 1, "/p", "a");
        let marked = |n| Remembered {
            space: Belongs::NoSpace,
            ..remembered(n, false)
        };
        let back = table.recall(vec![marked(1), marked(2)]);
        for key in [carried, back[0]] {
            assert_eq!(table.get(key).unwrap().space, Belongs::NoSpace);
        }
    }

    /// A started session dropped stays known, so that the record drops its line rather than
    /// keep it as another instance's.
    #[test]
    fn a_started_session_dropped_stays_known_and_is_not_remembered() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "a");
        let id = SessionId::from_random([1; 16]);
        table.drop_started(key);
        assert!(table.get(key).is_none());
        assert!(table.known().contains(&id));
        assert!(table.remembered().iter().all(|kept| kept.id != id));
    }

    #[test]
    fn past_the_cap_archived_then_the_oldest_stopped_sessions_go_and_running_ones_stay() {
        use crate::sessions::record::MAX_SESSIONS;
        let many = |from: usize, count: usize| -> Vec<Remembered> {
            (from..from + count)
                .map(|i| {
                    let mut bytes = [0u8; 16];
                    bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
                    Remembered {
                        id: SessionId::from_random(bytes),
                        changed: 100 + i as u64,
                        ..remembered(0, false)
                    }
                })
                .collect()
        };
        let mut table = Table::default();
        let mut first = many(0, MAX_SESSIONS);
        first[5].archived = true;
        first[0].pinned = true;
        let keys = table.recall(first);
        let oldest_unpinned = keys[1];
        let running = table.iter().find(|s| s.changed == 102).unwrap().key;
        table.get_mut(running).unwrap().run = Run::Running { child: None };
        let buffer = oso_core::editor::Editor::default().window().buffer();
        table.get_mut(oldest_unpinned).unwrap().buffer = Some(buffer);
        assert!(table.prune().is_empty(), "at the cap, nothing goes");
        table.recall(many(MAX_SESSIONS, 1));
        let gone = table.prune();
        assert_eq!(gone.len(), 1, "one past the cap");
        assert_eq!(gone[0].2, None, "it had no buffer");
        assert!(table.get(gone[0].0).is_none(), "the one its key names");
        assert!(
            table.iter().all(|s| !s.archived),
            "the archived one went first"
        );
        table.recall(many(MAX_SESSIONS + 1, 2));
        let gone = table.prune();
        assert_eq!(gone.len(), 2);
        assert_eq!(
            gone.iter()
                .filter_map(|(.., buffer)| *buffer)
                .collect::<Vec<_>>(),
            [buffer]
        );
        assert_eq!(table.iter().count(), MAX_SESSIONS);
        assert!(
            table.get(oldest_unpinned).is_none(),
            "the oldest unpinned stopped one"
        );
        assert!(table.get(running).is_some(), "a running one stays");
        assert!(
            table.iter().any(|s| s.pinned),
            "a pinned one stays while others can go"
        );
        let newest = table.iter().map(|s| s.changed).max().unwrap();
        assert_eq!(newest, 100 + MAX_SESSIONS as u64 + 2);
    }

    #[test]
    fn a_start_s_name_is_unlike_any_not_archived_and_any_in_its_directory() {
        let mut table = Table::default();
        let (first, name) = table.reserve(Path::new("/p/oso"), "oso");
        assert_eq!(name, "oso");
        let (second, name) = table.reserve(Path::new("/p/oso"), "oso");
        assert_eq!(name, "oso-2", "held while the first gets ready");
        // Its directory is known while it is only reserved, and once it is added.
        assert_eq!(table.directory(second), Some(Path::new("/p/oso")));
        table.add(first, new(1)).unwrap();
        assert_eq!(table.directory(first), Some(Path::new("/p/oso")));
        // Elsewhere too, while the first is not archived (ADR 0275).
        let (third, name) = table.reserve(Path::new("/q/oso"), "oso");
        assert_eq!(name, "oso-3");
        table.release(third);
        table.release(second);
        assert_eq!(table.reserve(Path::new("/p/oso"), "oso").1, "oso-2");
        assert!(table.add(second, new(2)).is_none(), "released");
        // Archived, its name is free elsewhere, never in its own directory.
        table.get_mut(first).unwrap().archived = true;
        assert_eq!(table.reserve(Path::new("/q/oso"), "oso").1, "oso");
        assert_eq!(table.reserve(Path::new("/p/oso"), "oso").1, "oso-3");
    }

    #[test]
    fn recalled_sessions_come_back_stopped_and_archived_ones_stay_out() {
        let mut table = Table::default();
        let back = table.recall(vec![remembered(1, false), remembered(2, true)]);
        assert_eq!(back.len(), 1);
        let session = table.get(back[0]).unwrap();
        assert_eq!(session.run, Run::Stopped);
        assert_eq!(
            table.remembered().len(),
            2,
            "the archived one is still written"
        );
        // Recalled twice, nothing is added.
        assert!(table.recall(vec![remembered(1, false)]).is_empty());
    }

    #[test]
    fn a_bridge_holds_its_running_session_once() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let peer = Peer {
            process: Some(PeerProcess::new(9, Some("oso"))),
            parent: Some(PeerProcess::new(77, Some("claude"))),
            runs_this_program: true,
        };
        let (first, second) = (
            Connection { run: 1, number: 1 },
            Connection { run: 1, number: 2 },
        );
        assert!(
            table.admit(first, &peer, Some(&id), known()).is_none(),
            "starting"
        );
        table.get_mut(key).unwrap().run = Run::Running { child: Some(77) };
        assert!(table.admit(first, &peer, Some(&id), known()).is_some());
        assert!(
            table.admit(second, &peer, Some(&id), known()).is_none(),
            "held"
        );
        assert_eq!(table.by_connection(first).unwrap().key, key);
        table.bridge_gone(first);
        assert!(table.admit(second, &peer, Some(&id), known()).is_some());
        assert_eq!(table.ended(key, Some(0), 2), Some(Exit::Stopped));
        assert!(table.by_connection(second).is_none());
    }

    /// A session carried over a restart, whose `claude` oso starts again in this instance (a
    /// TUI switched to native, or resumed), takes its new child's bridge unasked: what the
    /// carried `claude` started at says nothing of it (ADR 0165, part 4d-2).
    #[test]
    fn a_carried_sessions_new_claude_is_judged_as_one_started_here() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let carried_at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let session = table.get_mut(key).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.carried = true;
        session.started = Some(carried_at);
        let peer = |parent| Peer {
            process: Some(PeerProcess::new(9, Some("oso"))),
            parent: Some(PeerProcess::new(parent, Some("claude"))),
            runs_this_program: true,
        };
        let connection = |number| Connection { run: 1, number };
        // The carried `claude`'s bridge: only with its start.
        let later = carried_at + std::time::Duration::from_secs(5);
        let parent = |parent| Starts { parent, ..known() };
        assert!(
            (table.admit(connection(1), &peer(77), Some(&id), parent(Some(later)))).is_none(),
            "another start"
        );
        assert!(
            (table.admit(
                connection(1),
                &peer(77),
                Some(&id),
                parent(Some(carried_at))
            ))
            .is_some()
        );
        table.bridge_gone(connection(1));
        // It ended; the switch starts `claude -p` here, which asks on the sessions' socket.
        assert_eq!(table.ended(key, Some(0), 2), Some(Exit::Stopped));
        let session = table.get_mut(key).unwrap();
        session.native = true;
        session.started_here(Some(88));
        let claim = table.answer_permission_claim(
            connection(2),
            &peer(88),
            Some(&id),
            parent(Some(later)),
            |_| true,
        );
        assert_eq!(claim, Claim::Holds(key));
        let session = table.get(key).unwrap();
        assert!(!session.carried && session.started.is_none());
        // The carried `claude`'s id is no longer believed, with its start or with none; the
        // new child's is, with no start known.
        table.permission_bridge_gone(connection(2));
        for started in [Some(carried_at), None] {
            let claim = table.answer_permission_claim(
                connection(3),
                &peer(77),
                Some(&id),
                parent(started),
                |_| true,
            );
            assert_eq!(claim, Claim::No, "{started:?}");
            assert!(
                table
                    .admit(connection(3), &peer(77), Some(&id), parent(started))
                    .is_none()
            );
        }
        let claim =
            table.answer_permission_claim(connection(4), &peer(88), Some(&id), known(), |_| true);
        assert_eq!(claim, Claim::Holds(key));
    }

    /// A running native session's bridge asks on the sessions' socket beside its connection to
    /// the channel; a terminal session's never does (ADR 0165, step 2).
    #[test]
    fn only_a_native_sessions_bridge_asks_and_one_at_a_time() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        table.get_mut(key).unwrap().run = Run::Running { child: Some(77) };
        let peer = Peer {
            process: Some(PeerProcess::new(9, Some("oso"))),
            parent: Some(PeerProcess::new(77, Some("claude"))),
            runs_this_program: true,
        };
        let (bridge, first, second) = (
            Connection { run: 1, number: 1 },
            Connection { run: 1, number: 2 },
            Connection { run: 1, number: 3 },
        );
        let asks = |table: &mut Table, connection| {
            table.answer_permission_claim(connection, &peer, Some(&id), known(), |_| true)
        };
        assert_eq!(asks(&mut table, first), Claim::No, "a terminal's");
        table.get_mut(key).unwrap().native = true;
        assert_eq!(asks(&mut table, first), Claim::Holds(key));
        assert!(
            table.admit(bridge, &peer, Some(&id), known()).is_some(),
            "its channel's beside it"
        );
        // A second claimant is told apart: the person hears of it.
        assert_eq!(asks(&mut table, second), Claim::Held(key));
        let holder = table.by_permission_bridge(first).map(|session| session.key);
        assert_eq!(holder, Some(key));
        table.permission_bridge_gone(first);
        assert!(table.by_permission_bridge(first).is_none());
        // One whose answer did not reach holds nothing.
        let late = table.answer_permission_claim(second, &peer, Some(&id), known(), |_| false);
        assert_eq!(late, Claim::No);
        assert!(table.get(key).unwrap().permission_bridge.is_none());
        assert_eq!(asks(&mut table, second), Claim::Holds(key));
        assert_eq!(table.ended(key, Some(0), 2), Some(Exit::Stopped));
        assert!(table.by_permission_bridge(second).is_none());
    }

    #[test]
    fn a_claim_whose_answer_came_too_late_holds_no_session() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        table.get_mut(key).unwrap().run = Run::Running { child: Some(77) };
        let peer = Peer {
            process: Some(PeerProcess::new(9, Some("oso"))),
            parent: Some(PeerProcess::new(77, Some("claude"))),
            runs_this_program: true,
        };
        let (late, next) = (
            Connection { run: 1, number: 1 },
            Connection { run: 1, number: 2 },
        );
        // The server stopped waiting: its receiver is gone, and the send fails.
        let (reply, gone) = std::sync::mpsc::channel::<bool>();
        drop(gone);
        let kept = table.answer_claim(late, &peer, Some(&id), known(), |admitted| {
            reply.send(admitted).is_ok()
        });
        assert_eq!(kept, Claim::No);
        assert!(table.by_connection(late).is_none());
        assert!(table.get(key).unwrap().bridge.is_none());
        // The session's next bridge is let in.
        let (reply, answered) = std::sync::mpsc::channel::<bool>();
        let kept = table.answer_claim(next, &peer, Some(&id), known(), |admitted| {
            reply.send(admitted).is_ok()
        });
        assert_eq!(kept, Claim::Holds(key));
        assert_eq!(answered.try_recv(), Ok(true));
    }

    /// A native session's channel slot takes only the process that holds its permission slot,
    /// which its bridge takes as MCP's `initialize` comes; a terminal session's takes any
    /// bridge, as before.
    #[test]
    fn a_native_sessions_channel_slot_is_the_bridge_that_asks_permission() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let session = table.get_mut(key).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.native = true;
        let peer = |pid, parent| Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            parent: Some(PeerProcess::new(parent, Some("claude"))),
            runs_this_program: true,
        };
        let connection = |number| Connection { run: 1, number };
        let channel = |table: &mut Table, number, pid| {
            table.answer_claim(
                connection(number),
                &peer(pid, 77),
                Some(&id),
                known(),
                |_| true,
            )
        };
        assert_eq!(
            channel(&mut table, 1, 9),
            Claim::No,
            "none asks yet: no second claimant"
        );
        let asks =
            table
                .answer_permission_claim(connection(2), &peer(9, 77), Some(&id), known(), |_| true);
        assert_eq!(asks, Claim::Holds(key));
        assert_eq!(
            channel(&mut table, 3, 10),
            Claim::Held(key),
            "another child"
        );
        assert_eq!(
            channel(&mut table, 4, 9),
            Claim::Holds(key),
            "the one that asks"
        );
        let terminal = add(&mut table, 2, "/q", "q");
        let terminal_id = table.get(terminal).unwrap().id.clone();
        table.get_mut(terminal).unwrap().run = Run::Running { child: Some(78) };
        let claim = table.answer_claim(
            connection(5),
            &peer(10, 78),
            Some(&terminal_id),
            known(),
            |_| true,
        );
        assert_eq!(claim, Claim::Holds(terminal));
    }

    /// When the test's bridges started, as the system said.
    fn known() -> Starts {
        Starts {
            process: Some(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(50)),
            parent: None,
        }
    }

    /// Once its bridge's connection went, a session's slot, on the channel and on the
    /// sessions' socket, is held again only by that same process while its `claude` runs; any
    /// other claimant is told apart, so the person hears of it.
    #[test]
    fn a_slot_is_kept_for_the_process_that_first_held_it() {
        let (mut table, key, id) = native_running();
        let connection = |number| Connection { run: 1, number };
        let (bridge, other) = (peer_of(9, 77), peer_of(10, 77));
        let restarted = Starts {
            process: known()
                .process
                .map(|at| at + std::time::Duration::from_secs(1)),
            parent: None,
        };
        for (slot, answer, gone) in SLOTS {
            assert_eq!(
                answer(&mut table, connection(1), &bridge, &id, known()),
                Claim::Holds(key),
                "{slot}: the first"
            );
            gone(&mut table, connection(1));
            // Each refused; the person is told of a second claimant only where the system's
            // word tells it from the one bound.
            for (case, who, starts, told) in [
                (
                    "another child of its claude",
                    &other,
                    known(),
                    Claim::Held(key),
                ),
                (
                    "a later process with its id",
                    &bridge,
                    restarted,
                    Claim::Held(key),
                ),
                ("a start not said", &bridge, Starts::default(), Claim::No),
            ] {
                assert_eq!(
                    answer(&mut table, connection(2), who, &id, starts),
                    told,
                    "{slot}: {case}"
                );
            }
            assert_eq!(
                answer(&mut table, connection(3), &bridge, &id, known()),
                Claim::Holds(key),
                "{slot}: the same process again"
            );
            gone(&mut table, connection(3));
        }
    }

    /// A later `claude` of the session is free of the binding, on both slots; one bound with
    /// no start said lets no process hold it again unasked, and a native session's channel
    /// slot, tied to it, takes none.
    #[test]
    fn a_later_claude_is_free_of_the_binding_and_one_with_no_start_holds_it() {
        let (mut table, key, id) = native_running();
        let connection = |number| Connection { run: 1, number };
        let (_, permission, permission_gone) = SLOTS[0];
        assert_eq!(
            permission(&mut table, connection(1), &peer_of(9, 77), &id, known()),
            Claim::Holds(key)
        );
        assert_eq!(table.ended(key, Some(0), 2), Some(Exit::Stopped));
        table.get_mut(key).unwrap().started_here(Some(88));
        for (slot, answer, gone) in SLOTS {
            assert_eq!(
                answer(&mut table, connection(4), &peer_of(10, 88), &id, known()),
                Claim::Holds(key),
                "{slot}: a later claude's"
            );
            gone(&mut table, connection(4));
        }
        assert_eq!(table.ended(key, Some(0), 3), Some(Exit::Stopped));
        table.get_mut(key).unwrap().started_here(Some(89));
        let unknown = peer_of(11, 89);
        let unsaid = Starts::default();
        assert_eq!(
            permission(&mut table, connection(5), &unknown, &id, unsaid),
            Claim::Holds(key)
        );
        permission_gone(&mut table, connection(5));
        // Refused, though not told as a second claimant: nothing tells it from the one bound.
        for (slot, answer, _) in SLOTS {
            assert_eq!(
                answer(&mut table, connection(6), &unknown, &id, known()),
                Claim::No,
                "{slot}: bound with no start"
            );
        }
    }

    /// A claim refused when no other process holds or held the slot is no second claimant,
    /// whom the person is told of; with no start said, the channel of a native session takes
    /// the process whose permission connection is open.
    #[test]
    fn a_second_claimant_is_only_another_process() {
        let (mut table, key, id) = native_running();
        let connection = |number| Connection { run: 1, number };
        let unsaid = Starts::default();
        let (_, permission, permission_gone) = SLOTS[0];
        let (_, channel, channel_gone) = SLOTS[1];
        assert_eq!(
            permission(&mut table, connection(1), &peer_of(9, 77), &id, unsaid),
            Claim::Holds(key)
        );
        assert_eq!(
            channel(&mut table, connection(2), &peer_of(9, 77), &id, unsaid),
            Claim::Holds(key),
            "its permission connection open"
        );
        channel_gone(&mut table, connection(2));
        permission_gone(&mut table, connection(1));
        for (case, pid, expected) in [
            ("the same process, its start not said", 9, Claim::No),
            ("another process", 10, Claim::Held(key)),
        ] {
            assert_eq!(
                channel(&mut table, connection(3), &peer_of(pid, 77), &id, unsaid),
                expected,
                "{case}"
            );
        }
    }

    /// A session carried over a restart keeps its channel slot for the process the state said
    /// it was kept for: another child of its `claude` is told apart, and that process gets in.
    #[test]
    fn a_carried_sessions_slot_is_kept_for_the_process_the_restart_said() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let carried_at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let bridge_at = known().process.unwrap();
        let session = table.get_mut(key).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.carried = true;
        session.started = Some(carried_at);
        session.bridge_bound = Some(crate::sessions::bridge::Bound::carried(77, 9, bridge_at));
        let starts = Starts {
            process: Some(bridge_at),
            parent: Some(carried_at),
        };
        let connection = |number| Connection { run: 1, number };
        let claim = |table: &mut Table, number, pid| {
            table.answer_claim(
                connection(number),
                &peer_of(pid, 77),
                Some(&id),
                starts,
                |_| true,
            )
        };
        assert_eq!(claim(&mut table, 1, 10), Claim::Held(key), "another child");
        assert_eq!(
            claim(&mut table, 2, 9),
            Claim::Holds(key),
            "the one kept for"
        );
        // It connects again before oso saw its last connection end: no second process.
        assert_eq!(claim(&mut table, 3, 9), Claim::No, "the same one");
        assert_eq!(claim(&mut table, 4, 10), Claim::Held(key), "another child");
    }

    /// An update swapped the build aside at the restart: the bridge kept for still gets in,
    /// though it no longer runs this program by its path; another process of that build is a
    /// second claimant, and one refused only by its program, as none is kept for, is of
    /// another build: the person is told of each.
    #[test]
    fn a_carried_sessions_bridge_from_the_build_before_an_update_gets_in() {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let carried_at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let bridge_at = known().process.unwrap();
        let session = table.get_mut(key).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.carried = true;
        session.started = Some(carried_at);
        session.bridge_bound = Some(crate::sessions::bridge::Bound::carried(77, 9, bridge_at));
        let starts = Starts {
            process: Some(bridge_at),
            parent: Some(carried_at),
        };
        let moved = |pid| Peer {
            runs_this_program: false,
            ..peer_of(pid, 77)
        };
        let connection = |number| Connection { run: 1, number };
        let claim = |table: &mut Table, number, peer: &Peer| {
            table.answer_claim(connection(number), peer, Some(&id), starts, |_| true)
        };
        assert_eq!(
            claim(&mut table, 1, &moved(10)),
            Claim::Held(key),
            "another process of the build before"
        );
        assert!(table.by_connection(connection(1)).is_none());
        assert_eq!(
            claim(&mut table, 2, &moved(9)),
            Claim::Holds(key),
            "the one kept for"
        );
        assert_eq!(table.by_connection(connection(2)).unwrap().key, key);
        table.bridge_gone(connection(2));
        assert_eq!(
            claim(&mut table, 3, &peer_of(10, 77)),
            Claim::Held(key),
            "another process of this build is a second claimant, as before"
        );
        table.get_mut(key).unwrap().bridge_bound = None;
        assert_eq!(
            claim(&mut table, 4, &moved(9)),
            Claim::AnotherBuild(key),
            "none kept for: refused only by its program"
        );
        assert!(table.by_connection(connection(4)).is_none());
    }

    /// A table with one native session whose `claude` is 77: it, its key and its id.
    fn native_running() -> (Table, u64, SessionId) {
        let mut table = Table::default();
        let key = add(&mut table, 1, "/p", "p");
        let id = table.get(key).unwrap().id.clone();
        let session = table.get_mut(key).unwrap();
        session.run = Run::Running { child: Some(77) };
        session.native = true;
        (table, key, id)
    }

    /// `oso` process `pid`, whose parent is `parent`.
    fn peer_of(pid: u32, parent: u32) -> Peer {
        Peer {
            process: Some(PeerProcess::new(pid, Some("oso"))),
            parent: Some(PeerProcess::new(parent, Some("claude"))),
            runs_this_program: true,
        }
    }

    type Answer = fn(&mut Table, Connection, &Peer, &SessionId, Starts) -> Claim;
    type Gone = fn(&mut Table, Connection);

    /// A session's two slots, in the order its native bridge takes them as MCP's
    /// `initialize` comes: how a claim of each is answered, and how its connection goes.
    const SLOTS: [(&str, Answer, Gone); 2] = [
        (
            "permission",
            |table, connection, peer, id, starts| {
                table.answer_permission_claim(connection, peer, Some(id), starts, |_| true)
            },
            Table::permission_bridge_gone,
        ),
        (
            "channel",
            |table, connection, peer, id, starts| {
                table.answer_claim(connection, peer, Some(id), starts, |_| true)
            },
            Table::bridge_gone,
        ),
    ];

    #[test]
    fn a_removal_archives_the_sessions_in_and_under_its_worktree_that_do_not_run() {
        let mut table = Table::default();
        let at = add(&mut table, 1, "/r/wt/a", "at");
        let under = add(&mut table, 2, "/r/wt/a/crates/x", "under");
        let sibling = add(&mut table, 3, "/r/wt/a-2", "sibling");
        let primary = add(&mut table, 4, "/r", "primary");
        let running = add(&mut table, 5, "/r/wt/a", "running");
        let hung_up = add(&mut table, 6, "/r/wt/a", "hung");
        let before = add(&mut table, 7, "/r/wt/a", "before");
        for key in [at, under, sibling, primary, before] {
            table.get_mut(key).unwrap().run = Run::Stopped;
        }
        for key in [running, hung_up] {
            table.get_mut(key).unwrap().run = Run::Running { child: Some(9) };
        }
        table.get_mut(before).unwrap().archived = true;
        let ids = table.archive_under(Path::new("/r/wt/a"), |key| key == hung_up);
        let id = |key| table.get(key).unwrap().id.clone();
        assert_eq!(ids, vec![id(at), id(under), id(hung_up)]);
        let archived = |key| table.get(key).unwrap().archived;
        assert!(archived(at) && archived(under) && archived(hung_up));
        assert!(!archived(sibling), "a sibling with the same prefix stays");
        assert!(!archived(primary), "the main checkout above stays");
        assert!(!archived(running), "one that runs, not hung up, stays");
        assert!(
            archived(before),
            "one archived before stays archived, not counted"
        );
    }

    #[test]
    fn an_end_is_stopped_or_failed() {
        assert_eq!(exit_of(Some(0)), Exit::Stopped);
        assert_eq!(exit_of(Some(3)), Exit::Failed);
        assert_eq!(exit_of(None), Exit::Failed);
    }
}
