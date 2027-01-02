//! What holds a session's start back, on its start thread (ADR 0121, "Restore and the fork
//! hazard"): a missing directory, and Claude Code's registry's checks, a resume whose
//! conversation is live elsewhere or a new session where another runs, and the second look
//! after a resume.
//!
//! Must not depend on: `app` or the UI thread; it runs on the session's start thread.

#[cfg(unix)]
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::{Duration, Instant};

use oso_platform::process;

use super::super::identity::SessionId;
use super::super::registry;
use super::{Kind, Order, Report};

/// What stops `order` before anything is made: a missing directory, a new session's directory
/// where another live one runs when it is to ask first, or a resume whose conversation is live.
pub(super) fn held_back(order: &Order) -> Option<Report> {
    let token = order.token;
    if !order.directory.is_dir() {
        return Some(Report::Refused {
            token,
            why: "The session's directory is not there any more".into(),
        });
    }
    match &order.kind {
        // The registry is Claude Code's: it knows none on opencode, whose hosts are asked instead.
        Kind::Resume(id) if order.runs.opencode().is_some() => {
            hosted(id).map(|why| Report::Refused {
                token,
                why: format!("Session {} does not resume: {why}", order.name),
            })
        }
        Kind::Resume(id) => live(id).map(|(pid, directory)| Report::Live {
            token,
            pid,
            directory,
        }),
        Kind::New | Kind::Fork(_) => {
            (order.check_shared && runs_in(&order.directory)).then_some(Report::Shared { token })
        }
    }
}

/// How long hosts that do not say what they run are asked again, and how often.
#[cfg(unix)]
const SAYS_WITHIN: Duration = Duration::from_secs(2);
#[cfg(unix)]
pub(super) const ASKS_AGAIN: Duration = Duration::from_millis(100);

/// What holds a resume on opencode back.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// A host says that it runs the session.
    Runs,
    /// The host with this process ID does not say what it runs.
    MayRun(u32),
    /// The hosts could not be listed.
    Unlisted,
}

#[cfg(unix)]
impl Held {
    fn says(self) -> String {
        match self {
            Self::Runs => "its host still runs it (session-hosts lists it)".to_owned(),
            // The person may have to end it: oso stops none that is not proven.
            Self::MayRun(pid) => {
                format!("a host that does not say what it runs (process {pid}) may run it")
            }
            Self::Unlisted => "oso could not look for its host".to_owned(),
        }
    }
}

/// Why session `id` on opencode is not resumed: a host runs it, whichever oso has that host, or may run it (ADR
/// 0341, step 7.4). A host that does not say is asked again for a while, as one that is ending says nothing
/// either.
#[cfg(unix)]
fn hosted(id: &SessionId) -> Option<String> {
    use super::super::hosts::{Unseen, look_all};
    use super::super::stream::host;
    // With no host beside oso's executable, none can be told from another process.
    let program = host::present()?;
    let until = Instant::now() + SAYS_WITHIN;
    loop {
        let (held, seen) = match look_all(host::versions(), program.path()) {
            Ok(seen) => {
                let entries = registry::directory().map(|dir| registry::read(&dir));
                let held = hosted_among(&seen, id, |host| {
                    runs_claude(host, entries.as_deref().unwrap_or_default())
                });
                (held, seen)
            }
            // No private directory: no host was started.
            Err(e) if e.kind() == ErrorKind::NotFound => (None, Vec::new()),
            Err(_) => (Some(Held::Unlisted), Vec::new()),
        };
        if matches!(held, None | Some(Held::Runs)) || Instant::now() >= until {
            // Should one be a live host after all, this explains a second process.
            for passed in (seen.iter()).filter(|seen| matches!(seen.what, Err(Unseen::Unreachable)))
            {
                log::warn!(
                    "session hosts: a resume on opencode passed over the socket of process {}, which runs but \
                     takes no connection",
                    passed.pid
                );
            }
            return held.map(Held::says);
        }
        std::thread::sleep(ASKS_AGAIN);
    }
}

#[cfg(not(unix))]
fn hosted(_id: &SessionId) -> Option<String> {
    None
}

/// Whether a live `claude` of the registry's `entries` runs under process `host`: then it runs no opencode.
#[cfg(unix)]
pub(super) fn runs_claude(host: u32, entries: &[registry::Entry]) -> bool {
    (entries.iter())
        .filter(|entry| registry::liveness(entry, process::start_time) == registry::Live::Yes)
        .any(|entry| oso_platform::control::descends(entry.pid, host))
}

/// [`hosted`], among the hosts `seen`. One that took no connection is passed over: most likely another process
/// has a gone host's number.
#[cfg(unix)]
fn hosted_among(
    seen: &[super::super::hosts::Seen],
    id: &SessionId,
    runs_claude: impl Fn(u32) -> bool,
) -> Option<Held> {
    use super::super::hosts::Unseen;
    use super::super::stream::host::since_epoch;
    use oso_session_host::wire::Claude;
    // A host may say so for a moment after its process ended, until it reaps it: that process no longer counts.
    let runs = (seen.iter())
        .filter_map(|seen| seen.what.as_ref().ok())
        .filter(|host| host.session == id.as_str())
        .any(|host| match host.claude {
            Claude::Running { pid, started_ns } => {
                process::Carried::new(pid, since_epoch(started_ns))
                    .runs()
                    .unwrap_or(true)
            }
            Claude::Ended(_) => false,
        });
    if runs {
        return Some(Held::Runs);
    }
    (seen.iter())
        .filter(|seen| (seen.what.as_ref()).is_err_and(|why| *why != Unseen::Unreachable))
        .find(|seen| !runs_claude(seen.pid))
        .map(|seen| Held::MayRun(seen.pid))
}

/// A live process of the session `id`, by the registry: its pid and directory. With no pid,
/// the registry could not tell: its directory is not known, or it was not listed and read in
/// full (`registry::Listing::complete`). A resume is then refused too, as the safe side.
fn live(id: &SessionId) -> Option<(Option<u32>, Option<PathBuf>)> {
    live_in(registry::directory().as_deref(), id)
}

/// [`live`] in the registry `directory`, `None` if it is not known.
fn live_in(directory: Option<&Path>, id: &SessionId) -> Option<(Option<u32>, Option<PathBuf>)> {
    let Some(directory) = directory else {
        return Some((None, None));
    };
    let listing = registry::list(directory);
    let live = registry::live_with(&listing.entries, id, process::start_time);
    match live.first() {
        Some(entry) => Some((Some(entry.pid), entry.cwd.clone())),
        None => (!listing.complete()).then_some((None, None)),
    }
}

/// Whether the registry has a live session whose directory is `directory`.
fn runs_in(directory: &Path) -> bool {
    let Some(dir) = registry::directory() else {
        return false;
    };
    registry::read(&dir).iter().any(|entry| {
        entry
            .cwd
            .as_deref()
            .is_some_and(|cwd| oso_core::project::same_place(cwd, directory))
            && registry::liveness(entry, process::start_time) != registry::Live::No
    })
}

/// How many live processes the registry has for `id`.
pub(super) fn live_count(id: &SessionId) -> usize {
    let Some(directory) = registry::directory() else {
        return 0;
    };
    let entries = registry::read(&directory);
    registry::live_with(&entries, id, process::start_time).len()
}

// Hosted sessions run on Unix only (ADR 0120).
#[cfg(all(test, unix))]
mod tests {
    use super::{Held, hosted_among, live_in};
    use crate::sessions::identity::SessionId;

    /// A scratch directory, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Whoever has the host, and only while its process runs; and one that does not say may run it.
    #[test]
    fn a_session_on_opencode_is_held_by_its_host() {
        use crate::sessions::hosts::{Seen, Unseen};
        use oso_session_host::wire::{Claude, End, Looked, StateDir};
        let id = SessionId::from_random([7; 16]);
        let other = SessionId::from_random([8; 16]);
        // This process, as a host would say it.
        let pid = std::process::id();
        let started = oso_platform::process::start_time(pid).unwrap().unwrap();
        let started = started.duration_since(std::time::UNIX_EPOCH).unwrap();
        let running = Claude::Running {
            pid,
            started_ns: u64::try_from(started.as_nanos()).unwrap(),
        };
        let host = |session: &SessionId, claude, owner| Seen {
            pid: 40,
            started: None,
            what: Ok(Looked {
                versions: (1, 2),
                session: session.as_str().to_owned(),
                state_dir: StateDir {
                    device: 1,
                    inode: 2,
                },
                oso: Vec::new(),
                claude,
                owner,
                orphaned_ms: 0,
            }),
        };
        let unseen = |why| Seen {
            pid: 42,
            started: None,
            what: Err(why),
        };
        let among = |seen: &[Seen], claude: bool| hosted_among(seen, &id, |_| claude);
        for owner in [None, Some(5)] {
            let seen = [unseen(Unseen::Silent), host(&id, running, owner)];
            assert_eq!(among(&seen, false), Some(Held::Runs));
        }
        let gone = unseen(Unseen::Unreachable);
        assert_eq!(among(&[gone, host(&other, running, None)], false), None);
        let ended = host(&id, Claude::Ended(End::Code(0)), None);
        assert_eq!(among(&[ended], false), None);
        // Its process ended, and the host has not reaped it yet.
        let stale = Claude::Running { pid, started_ns: 1 };
        assert_eq!(among(&[host(&id, stale, None)], false), None);
        // The person learns which process to look at.
        let said = Held::MayRun(42).says();
        assert!(said.contains("(process 42)"), "{said}");
        // Unless Claude Code runs under it.
        for why in [Unseen::Silent, Unseen::Unverified, Unseen::Replaced] {
            assert_eq!(among(&[unseen(why)], false), Some(Held::MayRun(42)));
            assert_eq!(among(&[unseen(why)], true), None);
        }
    }

    #[test]
    fn a_resume_counts_a_registry_not_read_in_full_as_live() {
        use std::os::unix::fs::PermissionsExt as _;
        let id = SessionId::from_random([7; 16]);
        let scratch = Scratch(std::env::temp_dir().join(format!(
            "oso-start-live-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        )));
        let dir = scratch.0.as_path();
        std::fs::create_dir(dir).unwrap();
        // Nothing there: no session wrote to it.
        assert_eq!(live_in(Some(&dir.join("missing")), &id), None);
        assert_eq!(live_in(Some(dir), &id), None);
        assert_eq!(live_in(None, &id), Some((None, None)));
        // An entry file that cannot be read. Root reads it anyway.
        let shut = dir.join("1.json");
        std::fs::write(&shut, r#"{"pid":1}"#).unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        let want = std::fs::File::open(&shut).is_err().then_some((None, None));
        assert_eq!(live_in(Some(dir), &id), want);
        std::fs::remove_file(&shut).unwrap();
        // One that holds no entry for its process, root or not.
        std::fs::write(&shut, "not json").unwrap();
        assert_eq!(live_in(Some(dir), &id), Some((None, None)));
        std::fs::remove_file(&shut).unwrap();
        // A file where the directory should be cannot be listed.
        std::fs::write(dir.join("file"), "").unwrap();
        assert_eq!(live_in(Some(&dir.join("file")), &id), Some((None, None)));
        for pid in 1..=crate::sessions::registry::MAX_FILES + 1 {
            let entry = format!(r#"{{"pid":{pid}}}"#);
            std::fs::write(dir.join(format!("{pid}.json")), entry).unwrap();
        }
        assert_eq!(live_in(Some(dir), &id), Some((None, None)));
    }
}
