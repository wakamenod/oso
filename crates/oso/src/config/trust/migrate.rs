//! ADR 0204's one migration of `trusted-projects`: a line that keeps a root's device and inode,
//! which macOS may number otherwise after a restart, is written with the root's volume identity
//! when the directory there qualifies (`git::migrated`), as oso's own change, not a person's. On
//! Linux, which may give a removed directory's inode again, it is written with the root's birth
//! time (ADR 0285).
//!
//! Must not depend on: `app` or `dispatch`; it looks at the disk on a thread of its own, and
//! hands what it found to the record's thread.

use std::collections::HashSet;
use std::sync::{Arc, PoisonError};
use std::thread;
use std::time::Duration;

use oso_core::project::{DirIdentity, RootIdentity, TrustChange, TrustList};

use super::Shared;

/// How long the thread waits for [`migrate_apart`]'s look before it hands over what it read:
/// past it, the lines are migrated when the look answers, as a person's changes are made.
const REKEY_WAIT: Duration = Duration::from_millis(250);

/// ADR 0204's one migration of the lines of `list` that keep a root's device and inode, which
/// macOS may number otherwise after a restart, on a thread of its own, as a mount that does not
/// answer must not hold the record's: each that qualifies (`git::migrated`) is made a
/// [`TrustChange::Migrate`], put with the person's changes, which the thread makes. A line is
/// looked at once a run, in `looked`, so one that does not qualify is not looked at again, nor
/// one of another machine's share or the automounter's. Only macOS has volume identities and
/// only Linux birth times, so elsewhere nothing is looked at. Whether a look answered
/// within [`REKEY_WAIT`].
pub(super) fn migrate_apart(
    list: &TrustList,
    looked: &mut HashSet<RootIdentity>,
    shared: &Arc<Shared>,
) -> bool {
    if !crate::git::MIGRATES {
        return false;
    }
    let kept: Vec<RootIdentity> = (list.roots().iter())
        .filter(|root| matches!(root.identity, Some(DirIdentity::Device { .. })))
        .filter(|root| !crate::sessions::spaces::probe::far(&root.path))
        .filter(|root| looked.insert((*root).clone()))
        .cloned()
        .collect();
    if kept.is_empty() {
        return false;
    }
    let answered = shared.lock().rekeys_answered;
    let thread_shared = Arc::clone(shared);
    let spawned = thread::Builder::new()
        .name("oso-trust-rekey".into())
        .spawn(move || {
            let changes: Vec<TrustChange> = (kept.into_iter())
                .filter_map(|root| {
                    let (to, _) = crate::git::migrated(root.identity?, &root.path)?;
                    Some(TrustChange::Migrate { root, to })
                })
                .collect();
            if !changes.is_empty() {
                log::info!(
                    "migrating {} trusted roots' identities (ADR 0204, ADR 0285)",
                    changes.len()
                );
            }
            let mut state = thread_shared.lock();
            state.rekeys_answered += 1;
            if !state.stopped {
                state.changes.extend(changes);
            }
            thread_shared.changed.notify_all();
        });
    if let Err(e) = spawned {
        log::warn!("the look for trusted roots to migrate cannot start: {e}");
        return false;
    }
    let deadline = std::time::Instant::now() + REKEY_WAIT;
    let mut state = shared.lock();
    while state.rekeys_answered == answered {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        state = (shared.changed.wait_timeout(state, left))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    true
}
