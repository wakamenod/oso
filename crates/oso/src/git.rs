//! What every run of git in oso shares (ADR 0127, as built): the runner, with oso's own
//! arguments and environment and every read bounded (`run`); object ids (`id`); the root of a
//! trusted project, the only place git starts from (`trust`); names as git writes them and
//! whether one may hold secrets (`path`); what knows a directory again across a restart, and
//! the one migration of what was kept before (`dir_identity`, ADR 0204); the empty directory git
//! is told holds the hooks (`hooks`); runs with no time limit, which the person stops
//! (`long`); `gh`, about the
//! repository a remote names, and which remote pull requests are asked about (`gh`); the
//! worktrees git lists (`worktrees`); what ties a local branch to a remote's (`ties`) and which
//! worktree a pull request's head is checked out in (`pull_head`, ADR 0321); and text from a run made
//! safe to show (`said`). A review (ADR
//! 0122), the worktree jobs (ADR 0121), and a git status and its commits (ADR 0127) use it; a
//! space's naming run reads `claude`'s answer with `read_at_most` too (ADR 0159).
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread, nor on what uses it; this
//! runs on the threads that run git, and waits for git. Its ids and its name check, which do no
//! I/O, also serve a review's view thread (ADR 0122, step 9).

pub(crate) mod apply;
mod dir_identity;
mod gh;
mod hooks;
mod id;
mod long;
mod path;
mod pull_head;
mod run;
mod said;
pub(crate) mod ties;
mod trust;
mod worktrees;

pub(crate) use dir_identity::{MIGRATES, dir_identity, is_kept, migrated, still_kept};
pub(crate) use gh::{GH_LIMIT, Gh, GhAnswer, GhRepo, MAX_GH, PullTarget};
pub(crate) use hooks::empty_hooks;
pub(crate) use id::{Id, trim_line};
pub(crate) use long::{Ender, GRACE, Long, Next};
pub(crate) use path::{
    identity, may_hold_secrets, name_of, os as os_path, os_lossy, plain_branch,
    verdict as path_verdict,
};
pub(crate) use pull_head::{PullHead, PullPlace, pull_place};
pub(crate) use run::{
    Git, GitError, MAX_SHORT, MAX_STDERR, Output, RUN_LIMIT, check_revision, collect, for_git,
    read_at_most, stop,
};
pub(crate) use said::{own_line, printable};
pub(crate) use trust::TrustedRoot;
pub(crate) use worktrees::{ListedWorktree, list as list_worktrees};
