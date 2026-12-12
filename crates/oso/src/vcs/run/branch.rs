//! Branches on the repository's run thread (ADR 0127, step 3b): listing them for a prompt and
//! planning a delete, which are reads, and checking one out, creating, renaming and deleting.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; these run on `oso-vcs-run`
//! and wait for git.
//!
//! - Reads use the plain git; the runs that change refs have the repository's own hooks
//!   (`post-checkout`, the reference transaction's), as a commit does.
//! - A forced delete is `git update-ref -d` with the tip its question saw, which named what it
//!   would drop then, so that git refuses it once the branch moved; just before it, oso refuses
//!   a branch a worktree has checked out or a worktree's rebase or bisect started from, which
//!   `update-ref`, unlike `git branch -D`, does not. Once it went well, the branch's section of
//!   the configuration goes, with the plain git.
//! - What moves `HEAD` (a checkout, a branch made to check out, a graph's detached checkout) is
//!   refused while something is stopped, judged here just before git runs (step 4b).
//! - A merge's plan is read here too, and the merge run by `merge` (step 3c).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::super::branch::{self, BranchRead, BranchRun, Branches, DeletePlan};
use super::super::remote::check_branch;
use super::remotes::{MAX_LISTED, current_branch, dropped, tip_of};
use super::sequence::refused_while_stopped;
use super::stream::{ended_as, stream};
use super::{RunEnd, RunReport, Watch};
use crate::git::{Git, MAX_SHORT, for_git};

/// The most bytes of a list of branches read.
const MAX_LIST: usize = 1024 * 1024;
/// The most linked worktrees whose rebase or bisect a forced delete looks at; past them it is
/// refused, as oso cannot tell.
const MAX_WORKTREES: usize = 1024;

/// What `read` reports, with `found`, the plain git, or why there is none.
pub(super) fn read(found: Result<Git, String>, read: BranchRead) -> RunReport {
    match read {
        BranchRead::List => RunReport::Branches(found.and_then(|git| list(&git))),
        BranchRead::PlanDelete { name } => RunReport::DeletePlanned {
            plan: found.and_then(|git| plan_delete(&git, &name)),
            name,
        },
        BranchRead::PlanMerge {
            name,
            remote,
            squash,
        } => RunReport::MergePlanned(
            found.and_then(|git| super::merge::plan(&git, name, remote, squash)),
        ),
    }
}

/// Runs `run` with the names `pass` passes on to the hooks, to its end.
pub(super) fn run(
    git: &Git,
    run: &BranchRun,
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    if let BranchRun::Merge(plan) = run {
        return super::merge::run(git, plan, pass, watch, send);
    }
    let words = match words(git, run) {
        Ok(words) => words,
        Err(why) => return RunEnd::Refused(why),
    };
    let title = run.title();
    let streamed = match stream(&git.with_own_hooks(pass), &words, None, watch, send, false) {
        Ok(streamed) => streamed,
        Err(why) => return RunEnd::Refused(why),
    };
    match run {
        BranchRun::Delete { name, tip: Some(_) } => {
            let end = ended_as(streamed, &title, |tail| {
                branch::delete_failed(name, &title, tail)
            });
            if matches!(end, RunEnd::Done) {
                drop_section(git, name);
            }
            end
        }
        _ => ended_as(streamed, &title, |tail| branch::failed(&title, tail)),
    }
}

/// Drops `name`'s section of the configuration, as `git branch -D` does; a branch with none
/// is left as it is, and a failure is not the delete's.
fn drop_section(git: &Git, name: &str) {
    let words = branch::section_args(name);
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let _ = git.output(&words, &[], MAX_SHORT);
}

/// git's arguments for `run`, once its names pass and a forced delete's branch is where its
/// question saw it.
fn words(git: &Git, run: &BranchRun) -> Result<Vec<String>, String> {
    if run.checks_out() {
        refused_while_stopped(git)?;
    }
    match run {
        BranchRun::Checkout { name, remote } => {
            check_branch(name)?;
            Ok(branch::checkout_args(name, *remote))
        }
        BranchRun::Create {
            name,
            start,
            checkout,
        } => {
            check_branch(name)?;
            branch::check_start(start)?;
            Ok(branch::create_args(name, start, *checkout))
        }
        BranchRun::Rename { old, new } => {
            check_branch(old)?;
            check_branch(new)?;
            Ok(branch::rename_args(old, new))
        }
        BranchRun::Detach { id } => {
            check_id(id)?;
            Ok(branch::detach_args(id))
        }
        // Run by `merge::run`, above.
        BranchRun::Merge(_) => Err("A merge runs on its own".to_owned()),
        BranchRun::Delete { name, tip } => {
            check_branch(name)?;
            if let Some(tip) = tip {
                check_id(tip)?;
                refuse_in_use(git, name)?;
            }
            Ok(branch::delete_args(name, tip.as_deref()))
        }
    }
}

/// Refuses an id that is not a whole commit id, as a graph's line gives one.
pub(super) fn check_id(id: &str) -> Result<(), String> {
    let hex = matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then_some(())
        .ok_or_else(|| "Not a commit's id".to_owned())
}

/// The local and remote branches, at most [`MAX_LISTED`] each, and the one checked out. git
/// stops a little past what is kept, and a read cut at [`MAX_LIST`] keeps its whole lines.
fn list(git: &Git) -> Result<Branches, String> {
    let read = |refs: &str| -> Result<Vec<String>, String> {
        let count = format!("--count={}", MAX_LISTED + 64);
        let words = ["for-each-ref", &count, "--format=%(refname:lstrip=2)", refs];
        let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
        let out = git
            .output(&words, &[], MAX_LIST)
            .map_err(|e| e.to_string())?;
        if !out.cut && !out.status.success() {
            return Err(out.stderr);
        }
        let whole = if out.cut {
            (out.stdout.iter())
                .rposition(|&byte| byte == b'\n')
                .map_or(0, |at| at + 1)
        } else {
            out.stdout.len()
        };
        Ok(branch::names(&out.stdout[..whole], MAX_LISTED))
    };
    Ok(Branches {
        local: read("refs/heads")?,
        remote: read("refs/remotes")?,
        current: current_branch(git).ok(),
    })
}

/// Whether `name` may be deleted with `-d`, or what a forced delete would drop; refused while
/// a worktree has it checked out.
fn plan_delete(git: &Git, name: &str) -> Result<DeletePlan, String> {
    check_branch(name)?;
    refuse_checked_out(git, name)?;
    let full = format!("refs/heads/{name}");
    let tip = tip_of(git, &full).ok_or_else(|| format!("No branch {name}"))?;
    let upstream = format!("{full}@{{upstream}}");
    let target = tip_of(git, &upstream).map_or_else(|| "HEAD".to_owned(), |_| upstream);
    if git.is_ancestor(&tip, &target).unwrap_or(false) {
        return Ok(DeletePlan::Merged);
    }
    // Before `--branches`, a pattern names a branch without `refs/heads/`.
    let exclude = format!("--exclude={name}");
    let only = [tip.as_str(), "--not", &exclude, "--branches", "--remotes"];
    Ok(DeletePlan::Unmerged {
        dropped: dropped(git, &only),
        tip,
    })
}

/// Refuses `name` while a worktree has it checked out.
fn refuse_checked_out(git: &Git, name: &str) -> Result<(), String> {
    let words = ["worktree", "list", "--porcelain", "-z"].map(OsStr::new);
    let listed = git
        .run(&words, &[], branch::MAX_WORKTREE_LIST)
        .map_err(|e| e.to_string())?;
    if let Some(path) = branch::checked_out_in(&listed, name) {
        let here = (Path::new(&path).canonicalize().ok())
            .zip(git.top().canonicalize().ok())
            .is_some_and(|(a, b)| for_git(&a) == for_git(&b));
        return Err(branch::checked_out(name, &path, here));
    }
    Ok(())
}

/// Refuses `name`, as `git branch -D` would, while a worktree has it checked out or a
/// worktree's rebase or bisect started from it: what `update-ref` does not look at.
fn refuse_in_use(git: &Git, name: &str) -> Result<(), String> {
    refuse_checked_out(git, name)?;
    let words = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let common = PathBuf::from(
        git.line(&words)
            .ok_or("git did not say where the repository is")?,
    );
    let mut dirs = vec![common.clone()];
    if let Ok(linked) = std::fs::read_dir(common.join("worktrees")) {
        for entry in linked {
            if dirs.len() > MAX_WORKTREES {
                return Err("This repository has too many worktrees to look at".to_owned());
            }
            dirs.push(entry.map_err(|e| e.to_string())?.path());
        }
    }
    let read = |path: PathBuf| read_short(&path);
    let held = dirs.into_iter().any(|dir| {
        let bisect = read(dir.join("BISECT_START"));
        ["rebase-merge", "rebase-apply"]
            .iter()
            .any(|rebase| branch::held_by(name, &read(dir.join(rebase).join("head-name")), &bisect))
    });
    if held {
        return Err(branch::held(name));
    }
    Ok(())
}

/// The first [`MAX_SHORT`] bytes of a file git keeps, or none if it is not there.
fn read_short(path: &Path) -> Vec<u8> {
    use std::io::Read as _;
    let mut out = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(MAX_SHORT as u64).read_to_end(&mut out);
    }
    out
}
