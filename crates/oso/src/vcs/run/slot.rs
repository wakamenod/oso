//! One run at a time in a repository, its worktrees together (ADR 0127, follow-up): the
//! repositories a run goes in now, which every run thread the app starts shares, each known by
//! its git common directory, which a main checkout and its linked worktrees have in common.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; a run thread claims its
//! repository here just before git runs, and git is asked where that is on that thread.
//!
//! - Two worktrees of one repository are two projects, each with its own run thread; a fetch, a
//!   push, a branch's or a tag's run in each at once would race for the refs they share.
//! - A run takes the slot before git starts and gives it back as it ends, a panic included; a
//!   second run in the repository is refused, not queued.
//! - What a worktree keeps alone, its index and its lock, needs no slot: the status's staging,
//!   a discard's restore and a lock's removal stay with each project's own check.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::git::Git;

/// Why a run is refused while another worktree of its repository runs git.
pub(crate) const ELSEWHERE: &str =
    "git runs in another worktree of this repository: $ in its status shows it";

/// The repositories a run goes in now, by their git common directory, made sure of. Its clones
/// share one set.
#[derive(Clone, Debug, Default)]
pub(crate) struct Slots(Arc<Mutex<HashSet<PathBuf>>>);

/// A run thread's way to its repository's slot: the shared set, and its repository's key,
/// asked of git once.
pub(super) struct Slot {
    slots: Slots,
    key: OnceCell<PathBuf>,
}

/// A repository's slot, taken while a run goes; dropping it gives it back.
#[must_use]
pub(super) struct Claim {
    slots: Slots,
    key: PathBuf,
}

impl Slot {
    pub(super) fn new(slots: Slots) -> Self {
        Slot {
            slots,
            key: OnceCell::new(),
        }
    }

    /// Takes the slot of `git`'s repository, or says why not: another run goes in it.
    pub(super) fn claim(&self, git: &Git) -> Result<Claim, String> {
        let key = self.key.get_or_init(|| key_of(git));
        let mut held = (self.slots.0.lock()).unwrap_or_else(PoisonError::into_inner);
        if !held.insert(key.clone()) {
            return Err(ELSEWHERE.to_owned());
        }
        Ok(Claim {
            slots: self.slots.clone(),
            key: key.clone(),
        })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut held = (self.slots.0.lock()).unwrap_or_else(PoisonError::into_inner);
        held.remove(&self.key);
    }
}

/// What knows `git`'s repository: its git common directory, made sure of, or, if git does not
/// say, its top, so that its worktree has a slot of its own as before.
fn key_of(git: &Git) -> PathBuf {
    let words = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let common = git.line(&words).map(PathBuf::from);
    let sure = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    common.map_or_else(|| sure(git.top()), |common| sure(&common))
}
