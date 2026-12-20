//! The new oso's looks at the native sessions' hosts the instance going names, before the
//! export of `oso-restart` (ADR 0312, "The hosts looked at before a restart, as amended"):
//! whether this oso could attach each.
//!
//! Must not depend on: `app` or the UI thread; [`look_before_restart`] runs on the thread that
//! reads the pair, and each look on a thread of its own.
//!
//! - Each host is looked at as the list of hosts looks at it, which changes neither its owner
//!   nor its orphan timeout, and nothing is signalled.
//! - At most [`AT_ONCE`] at once, and the answer is given within [`LIMIT`], whatever is still
//!   open: no look begins after it, and a host not told of by then is left out of the answer,
//!   which the instance going takes as not known. A look still open ends by its own limits.
//! - Only a clear no says that a host could not be attached ([`judged`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_session_host::attach::{NotAttached, look};
use oso_session_host::wire::{Looked, Refusal, StateDir};

use super::{AT_ONCE, state_dir};
use crate::carry::host_looks::{HostAsked, Look};
use crate::sessions::stream::host::{present, versions};

/// How long the looks may take in all: the instance going waits 10 s for the answer.
const LIMIT: Duration = Duration::from_secs(5);

/// Whether this oso could attach each of `hosts`, proven as the host beside its executable. With
/// no such host here, or a state directory that cannot be read, nothing is known of any.
pub fn look_before_restart(hosts: Vec<HostAsked>) -> Vec<(u32, Look)> {
    let (Some(program), Ok(here)) = (present(), state_dir()) else {
        log::warn!("oso-restart: the sessions' hosts could not be looked at");
        return Vec::new();
    };
    let asked = hosts.len();
    let looks = within(hosts, LIMIT, move |host| {
        let looked = look(host.pid, versions(), program.path());
        let judged = judged(looked.as_ref(), &host.session, here);
        if judged != Look::Attaches {
            log::info!("oso-restart: session host {}: {looked:?}", host.pid);
        }
        judged
    });
    if looks.len() < asked {
        log::info!(
            "oso-restart: {} of {asked} session hosts looked at",
            looks.len()
        );
    }
    looks
}

/// What `looked`, a look at the host of `session`, says of attaching it to an oso whose state
/// directory is `here`.
fn judged(looked: Result<&Looked, &NotAttached>, session: &str, here: StateDir) -> Look {
    match looked {
        Ok(looked) if looked.session == session && looked.state_dir == here => Look::Attaches,
        Ok(_) => Look::Cannot,
        Err(NotAttached::Unproven | NotAttached::Replaced) => Look::Cannot,
        Err(NotAttached::Refused(why)) => match why {
            // A host of version 1 refuses any look so, and is attached as it is.
            Refusal::Malformed => Look::Attaches,
            Refusal::Version | Refusal::StateDir | Refusal::Unverified => Look::Cannot,
            Refusal::Busy => Look::Unknown,
        },
        Err(NotAttached::Unreachable(_) | NotAttached::Malformed) => Look::Unknown,
    }
}

/// What `look` says of each of `hosts`, [`AT_ONCE`] at once, of those told of within `limit`.
fn within(
    hosts: Vec<HostAsked>,
    limit: Duration,
    look: impl Fn(&HostAsked) -> Look + Send + Sync + 'static,
) -> Vec<(u32, Look)> {
    let by = Instant::now() + limit;
    let threads = AT_ONCE.min(hosts.len());
    let work = Arc::new((hosts, AtomicUsize::new(0), look));
    let (found, looks) = mpsc::channel();
    for _ in 0..threads {
        let (work, found) = (Arc::clone(&work), found.clone());
        let started = (std::thread::Builder::new())
            .name("oso-host-look".into())
            .spawn(move || {
                let (hosts, next, look) = &*work;
                while let Some(host) = hosts.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if Instant::now() >= by || found.send((host.pid, look(host))).is_err() {
                        return;
                    }
                }
            });
        if let Err(e) = started {
            log::warn!("oso-restart: cannot look at a session host: {e}");
        }
    }
    drop(found);
    let mut looked = Vec::new();
    while let Ok(one) = looks.recv_timeout(by.saturating_duration_since(Instant::now())) {
        looked.push(one);
    }
    looked
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use oso_session_host::attach::NotAttached;
    use oso_session_host::wire::{Claude, End, Looked, Refusal, StateDir};

    use super::{judged, within};
    use crate::carry::host_looks::{HostAsked, Look};

    const HERE: StateDir = StateDir {
        device: 1,
        inode: 2,
    };

    fn hosts(count: u32) -> Vec<HostAsked> {
        (1..=count)
            .map(|pid| HostAsked {
                pid,
                session: String::new(),
            })
            .collect()
    }

    fn looked(session: &str, state_dir: StateDir) -> Looked {
        Looked {
            versions: (1, 2),
            oso: Vec::new(),
            session: session.into(),
            state_dir,
            owner: Some(9),
            orphaned_ms: 0,
            claude: Claude::Ended(End::Unknown),
        }
    }

    #[test]
    fn a_host_of_this_session_and_state_directory_attaches_and_anothers_does_not() {
        let elsewhere = StateDir { inode: 3, ..HERE };
        for (session, state_dir, look) in [
            ("a", HERE, Look::Attaches),
            ("b", HERE, Look::Cannot),
            ("a", elsewhere, Look::Cannot),
        ] {
            let looked = looked(session, state_dir);
            assert_eq!(judged(Ok(&looked), "a", HERE), look, "{looked:?}");
        }
    }

    #[test]
    fn only_a_clear_no_keeps_a_host_from_going_over() {
        let gone = || io::Error::from(io::ErrorKind::ConnectionRefused);
        for (why, look) in [
            (NotAttached::Unproven, Look::Cannot),
            (NotAttached::Replaced, Look::Cannot),
            (NotAttached::Refused(Refusal::Unverified), Look::Cannot),
            (NotAttached::Refused(Refusal::Version), Look::Cannot),
            (NotAttached::Refused(Refusal::StateDir), Look::Cannot),
            // A host of version 1.
            (NotAttached::Refused(Refusal::Malformed), Look::Attaches),
            (NotAttached::Refused(Refusal::Busy), Look::Unknown),
            (NotAttached::Unreachable(gone()), Look::Unknown),
            (NotAttached::Malformed, Look::Unknown),
        ] {
            assert_eq!(judged(Err(&why), "a", HERE), look, "{why:?}");
        }
    }

    #[test]
    fn every_host_is_looked_at_once_at_most_four_at_once() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (at, peak) = (Arc::clone(&now), Arc::clone(&most));
        let mut looks = within(hosts(64), Duration::from_secs(60), move |_| {
            peak.fetch_max(at.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::yield_now();
            at.fetch_sub(1, Ordering::SeqCst);
            Look::Attaches
        });
        looks.sort_unstable_by_key(|(pid, _)| *pid);
        let pids: Vec<u32> = looks.iter().map(|(pid, _)| *pid).collect();
        assert_eq!(pids, (1..=64).collect::<Vec<_>>());
        assert!(most.load(Ordering::SeqCst) <= 4);
        assert_eq!(
            within(hosts(0), Duration::from_secs(60), |_| Look::Cannot),
            []
        );
    }

    /// Hosts that never answer keep neither the answer past its limit, nor the others' out of
    /// it, and no look begins once the limit has passed.
    #[test]
    fn hosts_that_never_answer_are_left_out_once_the_limit_passed() {
        let begun = Arc::new(AtomicUsize::new(0));
        let shut = Arc::new((Mutex::new(true), Condvar::new()));
        let (count, gate) = (Arc::clone(&begun), Arc::clone(&shut));
        let from = Instant::now();
        let looks = within(hosts(64), Duration::from_millis(200), move |host| {
            count.fetch_add(1, Ordering::SeqCst);
            if host.pid > 1 {
                let closed = gate.0.lock().unwrap();
                drop(gate.1.wait_while(closed, |shut| *shut).unwrap());
            }
            Look::Attaches
        });
        assert!(from.elapsed() >= Duration::from_millis(200));
        assert_eq!(looks, [(1, Look::Attaches)]);
        let begun_then = begun.load(Ordering::SeqCst);
        assert_eq!(begun_then, 5, "the one answered, and four at once");
        // Let go, they begin no other.
        *shut.0.lock().unwrap() = false;
        shut.1.notify_all();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(begun.load(Ordering::SeqCst), begun_then);
    }
}
