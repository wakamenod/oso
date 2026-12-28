//! Worktree sessions (ADR 0121, "Worktree sessions"): making a git worktree for a new session
//! with a brief, copying `.worktreeinclude`'s files into it, listing a repository's linked
//! worktrees, removing one only when nothing in it would be lost, and the hook that steers
//! Claude away from its own worktree tools. Every `git` and `gh` call runs on the
//! `oso-sessions-git` threads, but a removal's `git worktree remove`, which runs on
//! `oso-sessions-remove`, through `oso-platform::process`, only for a trusted project whose
//! main repository is trusted too.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the app asks for jobs and
//! carries out what they report.
//!
//! - `slug`: a branch's directory name, and where its worktree goes.
//! - `porcelain`: what git prints, parsed.
//! - `brief`: the brief's header and hand-off facts.
//! - `transcript`: the starting session's transcript, and the files it touched.
//! - `include`: `.worktreeinclude`'s files, matched and copied.
//! - `steer`: `oso hook deny-worktree`, which `sessions::settings` installs for a session.
//! - `git`: git and `gh` for a repository and its linked worktrees.
//! - `open_pulls`: the tree's read of a repository's open pull requests, their checks after.
//! - `facts`: what a job reads of a repository once, for every worktree it looks at.
//! - `landing`: the branches work lands in, and the fetch that keeps their refs fresh.
//! - `leftovers`: what a worktree holds on this machine only (ADR 0275, section 3).
//! - `merged`: whether a branch is merged, and whether it landed (check 5).
//! - `forecast`: whether a branch not landed would merge into its landing branch cleanly
//!   (ADR 0287).
//! - `checks`: what is known of a worktree, and the five checks of a removal.
//! - `foreign`: the sessions of drivers this oso does not know, which hold a worktree (ADR 0341).
//! - `patch`: a worktree's uncommitted work saved before an orchestrator's unasked removal (ADR
//!   0331).
//! - `seen`: what oso sees of a worker's files as it files a report, and whether they changed since (ADR 0352).
//! - `create`: making a worktree for a session.
//! - `prepare`: what an agent's session tool needs to know before the person is asked.
//! - `pool`: the `oso-sessions-git` threads, and `jobs`: the jobs the app asks for on them,
//!   with a removal's own thread.
//! - `list`: the text of `*Worktrees*`.

pub mod brief;
pub mod checks;
pub mod create;
pub mod facts;
pub mod forecast;
pub mod foreign;
pub mod git;
pub mod include;
pub mod jobs;
pub mod landing;
pub mod leftovers;
pub mod list;
pub mod merged;
pub mod open_pulls;
pub mod patch;
pub mod pool;
pub mod porcelain;
pub mod prepare;
pub mod seen;
pub mod slug;
pub mod steer;
pub mod transcript;

#[cfg(all(test, unix))]
mod tests;
