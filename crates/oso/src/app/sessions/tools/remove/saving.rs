//! An orchestrator's removal of its own space's worktree that the person's `[sessions]
//! orchestrators_remove_worktrees_without_asking` lets go unasked (ADR 0331): who may, and what
//! the reply and the echo area say of the branch kept and the patch saved.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::Path;

use serde_json::json;

use super::super::super::super::App;
use super::super::Caller;
use super::shown;
use crate::git::printable;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools as rules;
use crate::sessions::worktree::patch::Saved;

impl App {
    /// Whether `caller`'s removal of the worktree at `path` goes with no question, landed or
    /// not, saving its uncommitted and untracked files first (ADR 0331).
    pub(super) fn saves_unasked(&self, caller: &Caller, path: &Path) -> bool {
        (self.saving_space(caller)).is_some_and(|space| self.space_holds(space, path))
    }

    /// The space whose worktrees `caller` removes with no question where that space, open,
    /// holds them, if the person's setting lets it: its own (ADR 0331).
    pub(in crate::app::sessions::tools) fn saving_space<'a>(
        &self,
        caller: &'a Caller,
    ) -> Option<&'a SpaceId> {
        let who = (caller.orchestrator(), caller.origin.by_the_person());
        (caller.own_space()).filter(|_| saves_unasked(self.configuration.launched.removes, who))
    }

    /// Whether the space `space` is open and holds the worktree at `path`.
    pub(in crate::app::sessions::tools) fn space_holds(
        &self,
        space: &SpaceId,
        path: &Path,
    ) -> bool {
        let spaces = self.watch.spaces();
        (spaces.find(space))
            .and_then(|at| spaces.get(at))
            .is_some_and(|space| space.is_open() && space.stored.holds_worktree(path))
    }
}

/// Whether a caller removes its own open space's worktrees with no question, saving their
/// uncommitted and untracked files first (ADR 0331): `on`, the person's setting as the launch
/// applied it; and a caller that is its space's `orchestrator` and that the person started
/// (`by_the_person`, with a key or a `y`), as for starts without asking (ADR 0135).
fn saves_unasked(on: bool, (orchestrator, by_the_person): (bool, bool)) -> bool {
    on && orchestrator && by_the_person
}

/// What the echo area says of a removal's branch and of the patch its files were saved in, if
/// any (ADR 0331).
pub(super) fn saved_said(saved: Option<&Saved>) -> String {
    let Some(saved) = saved else {
        return "its branch is kept".to_owned();
    };
    let branch = (saved.branch.as_deref())
        .map_or_else(String::new, |branch| format!(" {}", rules::quoted(branch)));
    format!(
        "its branch{branch} is kept, and its uncommitted and untracked files ({} in {} bytes) \
         are saved in {}",
        saved.files,
        saved.bytes,
        printable(&shown(&saved.path), 400)
    )
}

/// The reply's word on the patch a removal saved (ADR 0331).
pub(super) fn patch_json(saved: &Saved) -> serde_json::Value {
    json!({
        "path": shown(&saved.path),
        "bytes": saved.bytes,
        "files": saved.files,
    })
}

#[cfg(test)]
mod tests {
    use super::{patch_json, saved_said, saves_unasked};
    use crate::sessions::worktree::patch::Saved;
    use std::path::PathBuf;

    #[test]
    fn only_a_person_started_orchestrator_of_the_space_that_holds_it_removes_unasked_when_set() {
        // Off, the default: every caller is judged as before, and asks for a branch not
        // landed.
        assert!(!saves_unasked(false, (true, true)));
        // On: the orchestrator the person started, of the open space that holds the worktree,
        // as `space_holds` says.
        assert!(saves_unasked(true, (true, true)));
        // Any other session, a worker of the space too.
        assert!(!saves_unasked(true, (false, true)));
        // An orchestrator another agent started without asking.
        assert!(!saves_unasked(true, (true, false)));
    }

    #[test]
    fn a_removal_that_saved_files_names_the_branch_the_patch_and_its_size() {
        assert_eq!(saved_said(None), "its branch is kept");
        let saved = Saved {
            path: PathBuf::from("/s/worktree-patches/r/w-20261221T101010Z.patch"),
            bytes: 2048,
            files: 3,
            branch: Some("fix".into()),
        };
        assert_eq!(
            saved_said(Some(&saved)),
            "its branch \"fix\" is kept, and its uncommitted and untracked files (3 in 2048 \
             bytes) are saved in /s/worktree-patches/r/w-20261221T101010Z.patch"
        );
        assert_eq!(
            patch_json(&saved),
            serde_json::json!({
                "path": "/s/worktree-patches/r/w-20261221T101010Z.patch",
                "bytes": 2048,
                "files": 3,
            })
        );
    }
}
