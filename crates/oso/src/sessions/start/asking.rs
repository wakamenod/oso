//! What `session-resume` asks the session hosts of a session on opencode whose conversation the record does not
//! name (ADR 0341, "A resume asks the host again"): which of them runs it, and that one is attached.
//!
//! Must not depend on: `app` or the UI thread; it runs on a thread of its own.
//!
//! - A host that does not say what it runs is asked again for [`ANSWERS_WITHIN`]: it may be the session's.
//! - Only the session's own host is attached. Every other is looked at, as `session-hosts` looks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::live::{ASKS_AGAIN, runs_claude};
use crate::sessions::hosts::{Unseen, look_all};
use crate::sessions::identity::SessionId;
use crate::sessions::registry;
use crate::sessions::stream::host;
use crate::sessions::stream::host::found::{self, Hosts, Why};

/// How long a host that does not answer is asked again. The last look goes on for its own time.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/// What a look at every host says of one session's.
enum Look {
    /// The host with this process ID runs it.
    Theirs(u32),
    /// None says so, and one does not say what it runs.
    Silent,
    /// Each says that it runs another.
    Nowhere,
}

/// The host of session `id`, attached if it answers in time, unless `dropped` by then.
pub fn ask(id: &SessionId, dropped: &AtomicBool) -> Hosts {
    // With no host beside oso's executable, none can be told from another process.
    let Some(program) = host::present() else {
        return Hosts::default();
    };
    let look = || {
        let seen = look_all(host::versions(), program.path()).unwrap_or_default();
        let theirs = (seen.iter())
            .find(|seen| (seen.what.as_ref()).is_ok_and(|looked| looked.session == id.as_str()));
        if let Some(theirs) = theirs {
            return Look::Theirs(theirs.pid);
        }
        let entries = registry::directory().map_or_else(Vec::new, |dir| registry::read(&dir));
        let silent = (seen.iter())
            .filter(|seen| (seen.what.as_ref()).is_err_and(|why| *why != Unseen::Unreachable))
            .any(|seen| !runs_claude(seen.pid, &entries));
        if silent { Look::Silent } else { Look::Nowhere }
    };
    let attach = |pid| found::attach_one(pid, id.as_str().to_owned());
    ask_until(Instant::now() + ANSWERS_WITHIN, dropped, look, attach)
}

/// [`ask`], with `look` and `attach`, until `until`.
fn ask_until(
    until: Instant,
    dropped: &AtomicBool,
    mut look: impl FnMut() -> Look,
    mut attach: impl FnMut(u32) -> Hosts,
) -> Hosts {
    loop {
        let found = match look() {
            Look::Nowhere => return Hosts::default(),
            // Attached only while it is still wanted.
            Look::Theirs(pid) if !dropped.load(Ordering::Acquire) => attach(pid),
            Look::Theirs(_) | Look::Silent => Hosts::default(),
        };
        // It may have fallen silent between the look and the attach.
        let said = (found.left.iter()).any(|left| !matches!(left.why, Why::Unseen(_)));
        if said
            || !found.looked.is_empty()
            || dropped.load(Ordering::Acquire)
            || Instant::now() >= until
        {
            return found;
        }
        std::thread::sleep(ASKS_AGAIN);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::sessions::stream::host::found::{Left, Looked};
    use oso_session_host::wire::End;

    fn left(why: Why) -> Hosts {
        let left = Left {
            pid: 7,
            started: None,
            began: None,
            session: None,
            why,
        };
        Hosts {
            looked: Vec::new(),
            left: vec![left],
        }
    }

    fn ended() -> Hosts {
        let looked = Looked::Ended {
            session: "a".to_owned(),
            end: End::Code(0),
            conversation: Some("c".to_owned()),
            never_opened: false,
        };
        Hosts {
            looked: vec![looked],
            left: Vec::new(),
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(3600)
    }

    /// Silent at first, then silent again as it is attached, and it answers in the end.
    #[test]
    fn a_silent_host_is_asked_again_until_it_answers() {
        let (looks, attaches) = (Cell::new(0), Cell::new(0));
        let look = || {
            looks.set(looks.get() + 1);
            match looks.get() {
                1 | 2 => Look::Silent,
                _ => Look::Theirs(7),
            }
        };
        let attach = |pid| {
            assert_eq!(pid, 7);
            attaches.set(attaches.get() + 1);
            match attaches.get() {
                1 => left(Why::Unseen(Unseen::Silent)),
                _ => ended(),
            }
        };
        let found = ask_until(later(), &AtomicBool::new(false), look, attach);
        assert_eq!(found.looked.len(), 1);
        assert_eq!((looks.get(), attaches.get()), (4, 2));
    }

    #[test]
    fn it_ends_where_no_host_may_run_it_where_one_says_why_not_and_in_time() {
        let none = AtomicBool::new(false);
        let found = ask_until(later(), &none, || Look::Nowhere, |_| unreachable!());
        assert!(found.looked.is_empty() && found.left.is_empty());
        let owned = Why::Owned(Some(3));
        let found = ask_until(later(), &none, || Look::Theirs(7), |_| left(owned));
        assert_eq!(found.left[0].why, owned);
        let found = ask_until(Instant::now(), &none, || Look::Silent, |_| unreachable!());
        assert!(found.looked.is_empty() && found.left.is_empty());
    }

    /// Dropped while it is looked for, its host is not attached.
    #[test]
    fn once_dropped_no_host_is_attached() {
        let dropped = AtomicBool::new(false);
        let look = || {
            dropped.store(true, Ordering::Release);
            Look::Theirs(7)
        };
        let found = ask_until(later(), &dropped, look, |_| unreachable!());
        assert!(found.looked.is_empty() && found.left.is_empty());
    }
}
