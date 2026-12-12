//! A local merge on the repository's run thread (ADR 0127, step 3c, part 2): its plan, read
//! with the plain git for the question, and the merge, with the repository's own hooks.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; these run on `oso-vcs-run`
//! and wait for git.
//!
//! - The plan reads `HEAD`, the branch's tip and how many commits it brings; a branch already
//!   in `HEAD`, or a `HEAD` with no commit, is refused there, before any question.
//! - Just before git runs, the merge is refused while something is stopped, or once `HEAD` or
//!   the branch moved since the question; the moment between that check and git's start is
//!   left open, as a commit's is.
//! - A `--no-ff` merge that fails once `HEAD` moved while its hooks ran says so in place of
//!   the hooks' failure; one that stops on a conflict says what to do, as a pull's does.

use std::ffi::OsStr;

use super::super::merge::MergePlan;
use super::super::remote::check_branch;
use super::branch::check_id;
use super::head;
use super::remotes::tip_of;
use super::sequence::{refused_while_stopped, stopped_now};
use super::stream::{ended_as, stream};
use super::{RunEnd, RunReport, Watch};
use crate::git::{Git, MAX_SHORT, trim_line};

/// What merging `name`, a remote's branch if `remote`, into `HEAD` comes to, with the plain
/// git, or why it is refused.
pub(super) fn plan(
    git: &Git,
    name: String,
    remote: bool,
    squash: bool,
) -> Result<MergePlan, String> {
    check_branch(&name)?;
    refused_while_stopped(git)?;
    let head = head::read(git)?;
    let Some(at) = head.id.clone() else {
        return Err("HEAD has no commit yet: there is nothing to merge into".to_owned());
    };
    let shown = oso_core::editor::row_text(&name);
    let tip = tip_of(git, &MergePlan::full(&name, remote)).ok_or(format!("No branch {shown}"))?;
    if git.is_ancestor(&tip, &at).unwrap_or(false) {
        return Err(format!(
            "HEAD has every commit of {shown}: there is nothing to merge"
        ));
    }
    let not = format!("^{at}");
    let words: Vec<&OsStr> = ["rev-list", "--count", &tip, &not, "--"]
        .into_iter()
        .map(OsStr::new)
        .collect();
    let commits = (git.run(&words, &[], MAX_SHORT).ok())
        .and_then(|out| std::str::from_utf8(trim_line(&out)).ok()?.parse().ok())
        .unwrap_or(1);
    Ok(MergePlan {
        name,
        remote,
        tip,
        head,
        commits,
        squash,
    })
}

/// Runs the merge `plan` with the names `pass` passes on to the hooks, to its end.
pub(super) fn run(
    git: &Git,
    plan: &MergePlan,
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    if let Err(why) = check(git, plan) {
        return RunEnd::Refused(why);
    }
    let title = plan.title();
    let streamed = match stream(
        &git.with_own_hooks(pass),
        &plan.args(),
        None,
        watch,
        send,
        false,
    ) {
        Ok(streamed) => streamed,
        Err(why) => return RunEnd::Refused(why),
    };
    let end = ended_as(streamed, &title, |tail| {
        plan.failed(tail, stopped_now(git).is_some())
    });
    match end {
        RunEnd::Failed { .. } if !plan.squash && stopped_now(git).is_none() => {
            match head::read(git) {
                Ok(now) if now != plan.head => {
                    RunEnd::Moved(MergePlan::moved_while_hooks_ran(&plan.head, &now))
                }
                _ => end,
            }
        }
        end => end,
    }
}

/// Why `plan` may not go to git now, if it may not.
fn check(git: &Git, plan: &MergePlan) -> Result<(), String> {
    check_branch(&plan.name)?;
    check_id(&plan.tip)?;
    refused_while_stopped(git)?;
    let now = head::read(git)?;
    let tip = tip_of(git, &MergePlan::full(&plan.name, plan.remote));
    match plan.moved(&now, tip.as_deref()) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}
