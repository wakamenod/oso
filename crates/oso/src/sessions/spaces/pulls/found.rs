//! An open pull request a read listed, tied to a space (ADR 0243, as amended): by its head
//! branch's name; else by its number, if the record has it; else to the worktree git says it
//! was pushed from under another name.
//!
//! Must not depend on: threads, the UI, `app` or processes; what git and `gh` said is given.
//!
//! - Once tied, it keeps its space and its worktree, whatever is committed there later: only a
//!   worktree whose branch has its head branch's name takes it over.
//! - Worktrees of several spaces it may be of tie it to none; of several in one space, the one
//!   made first has it, as a later one was cut from that one's work.

use std::path::PathBuf;

use oso_core::project::same_place;

use super::{Found, HeldWorktree, PullState, SpacePull, SpacePulls, cut_title};

impl SpacePulls {
    /// Open pull request `found` of `repo`, as a read listed it at `now` (ms), with the linked
    /// worktrees spaces hold in that repository and those git says it `may_be` of.
    pub fn listed(
        &mut self,
        (repo, found): (&str, &Found),
        held: &[HeldWorktree],
        may_be: &[PathBuf],
        now: u64,
    ) {
        let mut named = false;
        for worktree in held {
            named |= self.seen(repo, found, worktree, now);
        }
        if named || self.seen_again(repo, found, now) {
            return;
        }
        if let Some(worktree) = only_space_s_first(held, may_be) {
            self.take(repo, found, worktree, now);
        }
    }

    /// Those of `held`, worktrees spaces hold, that the record knows no open pull request of.
    pub fn lacking(&self, held: &[PathBuf]) -> Vec<PathBuf> {
        let open: Vec<&SpacePull> = (self.items.iter())
            .filter(|pull| pull.state.is_open())
            .collect();
        let has = |path: &PathBuf| open.iter().any(|pull| same_place(&pull.worktree, path));
        held.iter().filter(|path| !has(path)).cloned().collect()
    }

    /// Brings what the record keeps of `found`, open, up to date where it is: whether the record
    /// has it. One it calls merged stays so, as that is for good and the list was read before.
    fn seen_again(&mut self, repo: &str, found: &Found, now: u64) -> bool {
        let Some(at) = self.position(repo, found.number) else {
            return false;
        };
        let kept = &mut self.items[at];
        if kept.state == PullState::Merged || kept.branch != found.branch {
            return true;
        }
        kept.state = found.state;
        kept.ended = None;
        kept.title = cut_title(&found.title);
        kept.read = now;
        self.unsaved = true;
        true
    }
}

/// The worktree of `held` at one of `may_be` that was made first, if one space holds them all.
fn only_space_s_first<'a>(
    held: &'a [HeldWorktree],
    may_be: &[PathBuf],
) -> Option<&'a HeldWorktree> {
    let of: Vec<&HeldWorktree> = (held.iter())
        .filter(|worktree| may_be.iter().any(|path| same_place(path, &worktree.path)))
        .collect();
    let space = &of.first()?.space;
    (of.iter().all(|worktree| &worktree.space == space)).then_some(())?;
    (of.into_iter()).min_by_key(|worktree| (worktree.made.is_none(), worktree.made))
}

#[cfg(test)]
mod tests;
