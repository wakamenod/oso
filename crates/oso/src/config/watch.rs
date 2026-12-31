//! The thread that reads the user configuration file at start, and again when it changes on
//! disk, checks it and parses it (ADR 0108, ADR 0110). It looks once a second, and when asked,
//! as files changed on disk are looked for (ADR 0083).
//!
//! Must not depend on: `app` or `dispatch`; it says what it found through the function it is
//! given, and the app applies it.
//!
//! It is not the loader's watcher: it reads and parses on its own thread, with the stack a
//! crafted file needs (`config::STACK`), and keeps one file, read as a whole. It looks as that
//! watcher does: by the same file stamp, once a second, and when asked, which also tries a file
//! it refused again, as a directory's mode may have changed without the file's. A second change within one
//! step of the clock that gives the times, 16 ms on Windows and up to 2 s on some disks, leaves the same
//! stamp, so a file changed just before a look is read at the next one too ([`Looked`]).

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

use oso_core::buffer::FileStamp;

use super::agent_rules::{RulesReport, RulesWatch};
use super::checked::{Unread, read};
use super::claude_settings::ClaudeWatch;
use super::snippets::{SnippetsReport, SnippetsWatch};
use super::{Builtin, Loaded, STACK, Source, parse};
use crate::loader::stamp_of;
use crate::sessions::start::connect::at_startup::Reading;
use crate::{bindings, commands};

/// The largest file read (ADR 0110).
pub const MAX_BYTES: u64 = 256 * 1024;

/// How often the file is looked at, as files changed on disk are (ADR 0083).
const INTERVAL: Duration = Duration::from_secs(1);

/// What a look at the file found.
#[derive(Debug)]
pub enum Report {
    /// There is no file: the compiled-in defaults apply.
    Missing,
    /// The file was not read: it failed a check, or reading it did. What was in force stays.
    Refused(String),
    /// The file was read and parsed. `group_writes` if the users of its group, or of its
    /// directory's, may change it, which is said beside what it holds.
    Read {
        loaded: Box<Loaded>,
        group_writes: bool,
    },
}

/// What the file was when last looked at, to tell when to read it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Seen {
    Missing,
    Stamp(FileStamp),
    /// It could not be looked at, for this reason.
    Unknown(io::ErrorKind),
}

/// How long before a look a change is one that another may have followed with the same stamp: more than
/// the longest step of a file system's clock.
const SETTLES: Duration = Duration::from_secs(3);

/// What a file or folder was at a look, and whether any later change gives it another stamp.
pub(super) struct Looked {
    pub(super) seen: Seen,
    settled: bool,
}

impl Looked {
    pub(super) fn at(path: &Path) -> Self {
        // Before the look, so that what changes during it is after it.
        let now = SystemTime::now();
        let seen = look(path);
        let settled = match &seen {
            Seen::Stamp(stamp) => {
                let apart = now.duration_since(stamp.modified);
                apart.unwrap_or_else(|ahead| ahead.duration()) > SETTLES
            }
            Seen::Missing | Seen::Unknown(_) => true,
        };
        Self { seen, settled }
    }

    /// Whether `path` is surely as it was then.
    pub(super) fn is_still(&self, path: &Path) -> bool {
        self.settled && look(path) == self.seen
    }
}

/// The configuration's thread, which stops when this is dropped.
pub struct Reader {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// What the last look found, until it is taken.
    report: Option<Report>,
    /// What the last look at the agent rules file found, until it is taken (ADR 0121).
    rules: Option<RulesReport>,
    /// What the last look at the person's snippets found, until it is taken (ADR 0383).
    snippets: Option<SnippetsReport>,
    /// What Claude Code's settings say of Remote Control at start, when it changed (ADR 0189).
    claude: Option<Reading>,
    /// Whether that is the launch's: the first look, which no later one replaced before it was
    /// taken. Only it starts the agent channel (ADR 0108).
    launch: bool,
    /// Whether a look has said anything yet.
    delivered: bool,
    /// Called with the lock held: it only posts an event, and never calls back here.
    wake: Option<Box<dyn Fn() + Send>>,
    poked: bool,
    stopped: bool,
}

/// What the thread last said, to say it only when it changes: a refusal again only for a new
/// reason or a changed file, and a file read again only for new text, so that a look asked for
/// on every focus and save says nothing new.
#[derive(PartialEq, Eq)]
enum Said {
    Missing,
    Refused(String, Seen),
    Read(u64),
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self) -> Option<(Report, bool)> {
        let mut state = self.lock();
        let report = state.report.take()?;
        Some((report, std::mem::take(&mut state.launch)))
    }

    fn take_rules(&self) -> Option<RulesReport> {
        self.lock().rules.take()
    }

    fn take_snippets(&self) -> Option<SnippetsReport> {
        self.lock().snippets.take()
    }

    fn take_claude(&self) -> Option<Reading> {
        self.lock().claude.take()
    }
}

impl Reader {
    /// Starts reading `source`'s file, at once. `None` for no file, or if the thread cannot
    /// start, which is logged: the defaults apply.
    pub fn start(source: &Source) -> Option<Self> {
        let Some(file) = source.file() else {
            if *source == Source::Home {
                log::info!("no configuration directory to read: the defaults apply");
            }
            return None;
        };
        let shared = Arc::new(Shared::default());
        let thread_shared = Arc::clone(&shared);
        let rules = RulesWatch::beside(&file);
        let snippets = SnippetsWatch::beside(&file);
        let claude = ClaudeWatch::person();
        let spawned = thread::Builder::new()
            .name("oso-config".into())
            .stack_size(STACK)
            .spawn(move || run(&file, (rules, snippets), claude, &thread_shared));
        if let Err(e) = spawned {
            log::warn!("cannot read the configuration: {e}");
            return None;
        }
        Some(Self { shared })
    }

    /// Calls `wake` whenever a look finds something new to take, and now if it already has.
    pub fn set_wake(&self, wake: impl Fn() + Send + 'static) {
        let mut state = self.shared.lock();
        let any = state.report.is_some()
            || state.rules.is_some()
            || state.snippets.is_some()
            || state.claude.is_some();
        if any {
            wake();
        }
        state.wake = Some(Box::new(wake));
    }

    /// What the last look found, if it found something new since this was last asked, and
    /// whether it is the launch's: the first look, which no later one replaced before it was
    /// taken. A look done before the app takes any can replace a bad first one, and the file
    /// it found fixed is not the launch's.
    pub fn take(&self) -> Option<(Report, bool)> {
        self.shared.take()
    }

    /// What the last look at the agent rules file found, if it found something new since this
    /// was last asked (ADR 0121).
    pub fn take_rules(&self) -> Option<RulesReport> {
        self.shared.take_rules()
    }

    /// What the last look at the person's snippets found, if it found something new since this was
    /// last asked (ADR 0383).
    pub fn take_snippets(&self) -> Option<SnippetsReport> {
        self.shared.take_snippets()
    }

    /// What Claude Code's settings say of Remote Control at start, if it changed since this was
    /// last asked: the first look says it too (ADR 0189).
    pub fn take_claude(&self) -> Option<Reading> {
        self.shared.take_claude()
    }

    /// Looks at the file now: oso gained the focus, or saved a file. A file refused is read
    /// again whatever it looks like.
    pub fn look_again(&self) {
        self.shared.lock().poked = true;
        self.shared.changed.notify_one();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.changed.notify_one();
    }
}

/// The agent rules file and the snippets' folder beside the file.
type Beside = (Option<RulesWatch>, Option<SnippetsWatch>);

/// The thread: reads `file` at once, and again whenever it is found changed. A panic anywhere
/// on it, as the loader and the saver catch theirs, is said, and ends it.
fn run(file: &Path, beside: Beside, claude: ClaudeWatch, shared: &Shared) {
    dev_delay_first_look();
    if catch_unwind(AssertUnwindSafe(|| watch(file, beside, claude, shared))).is_err() {
        let refused = Report::Refused("reading it failed".to_owned());
        let _ = catch_unwind(AssertUnwindSafe(|| deliver(shared, refused)));
    }
}

/// A dev build's end-to-end flow's delay of the first look, in ms (`OSO_DEV_CONFIG_DELAY_MS`,
/// at most a minute), on this thread: what starts meanwhile waits for it (ADR 0173).
#[cfg(feature = "dev")]
fn dev_delay_first_look() {
    let delay = std::env::var("OSO_DEV_CONFIG_DELAY_MS").ok();
    if let Some(ms) = delay.and_then(|ms| ms.parse::<u64>().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(ms.min(60_000)));
    }
}

#[cfg(not(feature = "dev"))]
fn dev_delay_first_look() {}

/// Reads `file` whenever it is found changed, or a look is asked for, and says what is new; and
/// the agent rules file beside it and Claude Code's settings, in the same way.
fn watch(file: &Path, (mut rules, mut snippets): Beside, mut claude: ClaudeWatch, shared: &Shared) {
    let registry = commands::registry();
    let defaults = bindings::global_keymap(&registry);
    let session = bindings::session_keymap(&registry);
    let menus = bindings::built_in_menus(&registry);
    let themes: Vec<&str> = oso_render::theme::sources()
        .iter()
        .map(|theme| theme.name())
        .collect();
    let mut seen: Option<Looked> = None;
    let mut said: Option<Said> = None;
    let mut poked = false;
    loop {
        // Before the file's report, so that the first look has both (ADR 0173), and one wake
        // says both.
        let claude_new = look_at_claude(&mut claude, poked, shared);
        let mut woke = false;
        let still = seen.as_ref().is_some_and(|seen| seen.is_still(file));
        let refused = matches!(said, Some(Said::Refused(..)));
        if (poked && refused) || !still {
            let now = Looked::at(file);
            let (report, saying) = match &now.seen {
                Seen::Missing => (Report::Missing, Said::Missing),
                Seen::Stamp(_) | Seen::Unknown(_) => {
                    let builtin = Builtin {
                        registry: &registry,
                        defaults: &defaults,
                        session: &session,
                        menus: &menus,
                        themes: &themes,
                    };
                    match read_and_parse(file, builtin) {
                        (Report::Refused(why), _) => (
                            Report::Refused(why.clone()),
                            Said::Refused(why, now.seen.clone()),
                        ),
                        (Report::Missing, _) => (Report::Missing, Said::Missing),
                        (report, text) => (report, Said::Read(text)),
                    }
                }
            };
            seen = Some(now);
            if said.as_ref() != Some(&saying) {
                said = Some(saying);
                deliver(shared, report);
                woke = true;
            }
        }
        if claude_new && !woke {
            wake(shared);
        }
        if let Some(watch) = &mut rules {
            look_at_rules(watch, poked, shared);
        }
        if let Some(watch) = &mut snippets {
            look_at_snippets(watch, poked, shared);
        }
        let mut state = shared.lock();
        if !state.poked && !state.stopped {
            state = shared
                .changed
                .wait_timeout(state, INTERVAL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if state.stopped {
            return;
        }
        poked = std::mem::take(&mut state.poked);
    }
}

/// Reads `file` and parses it, with a hash of what was read, to tell new text from old.
fn read_and_parse(file: &Path, builtin: Builtin<'_>) -> (Report, u64) {
    let read = catch_unwind(AssertUnwindSafe(|| match read(file) {
        Ok((text, group_writes)) => {
            let mut hash = DefaultHasher::new();
            (&text, group_writes).hash(&mut hash);
            let mut loaded = parse(&text, builtin);
            if may_hold_secrets(file) {
                for problem in &mut loaded.problems {
                    problem.message = WITHHELD.to_owned();
                }
            }
            let report = Report::Read {
                loaded: Box::new(loaded),
                group_writes,
            };
            (report, hash.finish())
        }
        Err(Unread::Missing) => (Report::Missing, 0),
        Err(Unread::Refused(why)) => (Report::Refused(why), 0),
    }));
    read.unwrap_or_else(|_| (Report::Refused("reading it failed".to_owned()), 0))
}

/// What a problem says in a file whose name, or where it leads, says it may hold secrets
/// (ADR 0044): its line and column, and none of its text.
pub(super) const WITHHELD: &str = "a problem here, not quoted, as the file may hold secrets";

/// Whether `file`'s name, or where it leads, says it may hold secrets, as a buffer of it would
/// be judged.
pub(super) fn may_hold_secrets(file: &Path) -> bool {
    let mut probe = oso_core::buffer::Buffer::visiting(file.to_path_buf());
    crate::loader::resolve(file).judge(&mut probe);
    probe.verdict().is_withheld()
}

/// Hands `report` to the app, and wakes it.
fn deliver(shared: &Shared, report: Report) {
    let untaken = {
        let mut state = shared.lock();
        let untaken = state.report.replace(report);
        state.launch = !state.delivered;
        state.delivered = true;
        if let Some(wake) = &state.wake {
            wake();
        }
        untaken
    };
    // A report the app did not take may hold a large keymap: it goes with the lock released,
    // so that the UI thread never waits for it.
    drop(untaken);
}

/// Looks at the agent rules file, and hands what is new to the app. A panic there is said
/// against that file, and does not end the thread: `config.toml` still reloads (ADR 0121).
fn look_at_rules(watch: &mut RulesWatch, poked: bool, shared: &Shared) {
    match catch_unwind(AssertUnwindSafe(|| watch.look(poked))) {
        Ok(Some(report)) => deliver_rules(shared, report),
        Ok(None) => {}
        Err(_) => {
            let notes = vec![format!(
                "{} not read: reading it failed; the rules in force stay",
                crate::sessions::rules::LOCAL_FILE
            )];
            deliver_rules(shared, RulesReport { rules: None, notes });
        }
    }
}

/// Looks at the person's snippets, and hands what is new to the app (ADR 0383). A panic there is said,
/// and leaves those in force.
fn look_at_snippets(watch: &mut SnippetsWatch, poked: bool, shared: &Shared) {
    let report = match catch_unwind(AssertUnwindSafe(|| watch.look(poked))) {
        Ok(Some(report)) => report,
        Ok(None) => return,
        Err(_) => {
            log::warn!("the snippets were not read: reading them failed");
            return;
        }
    };
    let mut state = shared.lock();
    // What an earlier look said and the app has not taken yet is said too.
    let mut notes = (state.snippets.take()).map_or_else(Vec::new, |untaken| untaken.notes);
    notes.extend(report.notes);
    state.snippets = Some(SnippetsReport { notes, ..report });
    drop(state);
    wake(shared);
}

/// Looks at Claude Code's settings, and keeps what is new for the app, whom the caller wakes.
/// Whether there is something new. A panic there reads as off.
fn look_at_claude(watch: &mut ClaudeWatch, poked: bool, shared: &Shared) -> bool {
    let reading = catch_unwind(AssertUnwindSafe(|| watch.look(poked)))
        .unwrap_or_else(|_| Some(Reading::Unread("reading them failed".to_owned())));
    let Some(reading) = reading else {
        return false;
    };
    shared.lock().claude = Some(reading);
    true
}

/// Wakes the app, to take what is new.
fn wake(shared: &Shared) {
    if let Some(wake) = &shared.lock().wake {
        wake();
    }
}

/// Hands `report`, of the agent rules file, to the app, and wakes it.
fn deliver_rules(shared: &Shared, report: RulesReport) {
    let untaken = {
        let mut state = shared.lock();
        let untaken = state.rules.replace(report);
        if let Some(wake) = &state.wake {
            wake();
        }
        untaken
    };
    // Rules the app did not take go with the lock released.
    drop(untaken);
}

/// What `file` is now, through links: a change in its time, size, mode, device or inode, or its
/// coming or going, reads it again.
pub(super) fn look(file: &Path) -> Seen {
    match fs::metadata(file) {
        Ok(metadata) => match stamp_of(&metadata) {
            Ok(stamp) => Seen::Stamp(stamp),
            Err(e) => Seen::Unknown(e.kind()),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Seen::Missing,
        Err(e) => Seen::Unknown(e.kind()),
    }
}

#[cfg(test)]
mod tests;
