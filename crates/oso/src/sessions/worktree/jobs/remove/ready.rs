//! What a removal goes on with once its checks ran (ADR 0121, ADR 0220, ADR 0331): every check
//! again, the patch a saving removal saves, and the app's word to go on.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread.

use super::super::{Asked, Checked, Report, check};
use super::{Hold, Ready, Removal, Removed, STOPPED_BEFORE_GIT, agreed, cleared};
use crate::sessions::worktree::checks::{Check, Depth};
use crate::sessions::worktree::git::Repo;
use crate::sessions::worktree::patch;

impl Removal {
    /// Runs every check again and, once they hold, has the app clear the worktree and saves
    /// what a saving removal saves; `held` is its place among the removals.
    ///
    /// # Errors
    ///
    /// Why it is not removed.
    pub(super) fn ready(
        &self,
        repo: &Repo,
        held: &Hold,
        send: &dyn Fn(Report),
    ) -> Result<Ready, String> {
        held.resolve(&self.path)?;
        // Stopped while it waited for a thread: nothing is checked or cleared.
        if held.stopped() {
            return Err(STOPPED_BEFORE_GIT.to_owned());
        }
        let depth = if self.asked == Asked::Saving {
            Depth::Saving
        } else {
            Depth::UntilRefused
        };
        let registry = self.registry.as_deref();
        let place = (&*self.path, &self.snapshot, depth);
        let checked =
            check(repo, &self.reading, registry, place, send).map_err(|check| check.why())?;
        let checked = match (checked, &self.asked) {
            // The person is asked first: nothing is cleared.
            (
                checked @ Checked {
                    unmerged: Some(_), ..
                },
                Asked::Unasked,
            ) => return Ok(Ready::Ask(Box::new(checked))),
            (checked, Asked::Named { ignored, unmerged }) => {
                agreed(&checked, *ignored, unmerged.as_ref())?;
                checked
            }
            (checked, Asked::Unasked | Asked::Saving) => checked,
            // Another space's session is in it: the person is asked, merged or not.
            (checked, Asked::Asking) => return Ok(Ready::Ask(Box::new(checked))),
        };
        let state = self.state.as_deref();
        // What a saving removal saves is built once before the app clears it, so that one that
        // cannot be saved stops no session (ADR 0331).
        if checked.status.dirty() {
            let state = state.ok_or("oso has no state directory")?;
            patch::build(repo, &self.path, state, patch::MAX_PATCH)
                .map_err(|why| unsaved(&checked, &why))?;
        }
        // A removal stopped during its checks clears nothing; one stopped while the app was to
        // clear it is called off there.
        if held.stopped() {
            return Err(STOPPED_BEFORE_GIT.to_owned());
        }
        if let Err(why) = cleared(self.token, &self.path, send) {
            return Err(if held.stopped() {
                STOPPED_BEFORE_GIT.to_owned()
            } else {
                why
            });
        }
        // Saved again now that its sessions are stopped, just before git runs.
        let saved = if checked.status.dirty() {
            let state = state.ok_or("oso has no state directory")?;
            let branch = checked.branch.as_deref();
            let saved = patch::save(repo, &self.path, branch, state)
                .map_err(|why| unsaved(&checked, &why))?;
            Some(saved)
        } else {
            None
        };
        Ok(Ready::Remove(Removed {
            token: self.token,
            path: self.path.clone(),
            ignored: checked.ignored,
            saved,
        }))
    }
}

/// Why a saving removal of a worktree whose `checked` files could not be saved, for `why`, is
/// refused: as check 2 refuses it, with why (ADR 0331).
fn unsaved(checked: &Checked, why: &str) -> String {
    format!(
        "{}, and they could not be saved: {why}",
        Check::Dirty(checked.status).why()
    )
}
