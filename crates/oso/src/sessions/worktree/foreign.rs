//! The sessions of drivers this oso does not know, which it leaves alone (ADR 0341, step 4), as a
//! worktree's removal sees them: it refuses while one is in the worktree, as oso cannot tell
//! whether it runs.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the app gives the sessions, and
//! `checks` refuses.

use std::path::{Path, PathBuf};

use crate::sessions::record::foreign::named;

/// A session of a driver this oso does not know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignSession {
    pub directory: PathBuf,
    /// Its driver's name, if it may be said.
    pub driver: Option<String>,
}

/// The drivers of the `sessions` in the worktree at `path`, a name for each that may be said.
pub fn foreign_in(sessions: &[ForeignSession], path: &Path) -> Vec<Option<String>> {
    (sessions.iter())
        .filter(|session| session.directory.starts_with(path))
        .map(|session| session.driver.clone())
        .collect()
}

/// Why a worktree that holds sessions of `drivers` is not removed, for a person.
pub fn why(drivers: &[Option<String>]) -> String {
    let named = named(drivers.iter().filter_map(Option::as_deref));
    match drivers.len() {
        1 => format!("this oso does not know the driver of a session in it{named}"),
        n => format!("this oso does not know the drivers of {n} sessions in it{named}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{ForeignSession, foreign_in};
    use crate::sessions::worktree::checks::{Check, Held, held_refusal};

    /// A session of a driver this oso does not know keeps its worktree, and the refusal
    /// names the driver (ADR 0341, step 4).
    #[test]
    fn a_session_of_a_driver_not_known_keeps_its_worktree() {
        let at = |directory: &str, driver: Option<&str>| ForeignSession {
            directory: directory.into(),
            driver: driver.map(str::to_owned),
        };
        let sessions = [
            at("/r/w", Some("opencode")),
            at("/r/w/sub", None),
            at("/r/w2", Some("other")),
        ];
        let holding = |path: &str| Held {
            foreign: foreign_in(&sessions, path.as_ref()),
            ..Held::default()
        };
        let refused = |path| held_refusal(&holding(path)).map(|check| check.why());
        assert_eq!(
            refused("/r/w"),
            Some("this oso does not know the drivers of 2 sessions in it (opencode)".to_owned())
        );
        assert_eq!(
            refused("/r/w/sub"),
            Some("this oso does not know the driver of a session in it".to_owned())
        );
        assert_eq!(refused("/r/w3"), None);
        // A busy session is said first.
        let busy = Held {
            busy: vec!["a".to_owned()],
            ..holding("/r/w")
        };
        let first = held_refusal(&busy);
        assert_eq!(first, Some(Check::Busy(busy.busy.clone())));
    }
}
