//! Tags on the repository's run thread (ADR 0127, step 3c, part 3): the tags and remotes a
//! prompt lists and each act's plan, which are reads, and deleting a tag here, pushing one and
//! deleting one from a remote.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; these run on `oso-vcs-run`
//! and wait for git.
//!
//! - Reads use the plain git, but a remote's delete's plan, which asks the remote what it has
//!   (`ls-remote`) with the proxies and no controlling terminal, as a fetch a review makes.
//! - A local delete runs with the repository's own hooks (the reference transaction's); a push
//!   and a remote's delete with them, the proxies and no controlling terminal, as a push.
//! - A push is refused once the local tag moved since its question; a delete's and a remote
//!   delete's own old value makes git refuse it then.

use std::ffi::OsStr;
use std::sync::atomic::Ordering;

use super::super::remote::check_branch;
use super::super::tag::{self, TagAct, TagPlan, TagRead, TagReport};
use super::branch::check_id;
use super::remotes::{MAX_LISTED, remotes};
use super::stream::{ended_as, stream};
use super::{RunEnd, RunReport, Watch};
use crate::git::{Git, MAX_SHORT, trim_line};

/// The most bytes of a list of tags, or of `ls-remote`'s answer, read.
const MAX_LIST: usize = 1024 * 1024;

/// What `read` reports, with `found`, the plain git, or why there is none; `watch` stops a
/// remote's answer that does not come.
pub(super) fn read(found: Result<Git, String>, read: TagRead, watch: &Watch<'_>) -> RunReport {
    RunReport::Tag(match read {
        TagRead::List => TagReport::Listed(found.and_then(|git| list(&git))),
        TagRead::Remotes => TagReport::Remotes(found.and_then(|git| remotes(&git))),
        TagRead::Plan { name, act, remote } => {
            TagReport::Planned(found.and_then(|git| plan(&git, (name, act, remote), watch)))
        }
    })
}

/// Runs `plan` with the names `pass` passes on to the hooks, to its end.
pub(super) fn run(
    git: &Git,
    plan: &TagPlan,
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    if let Err(why) = check(git, plan) {
        return RunEnd::Refused(why);
    }
    let (git, progress) = match plan.act {
        TagAct::Delete => (git.with_own_hooks(pass), false),
        TagAct::Push | TagAct::DeleteRemote => (git.for_remote(pass), true),
    };
    let streamed = match stream(&git, &plan.args(), None, watch, send, progress) {
        Ok(streamed) => streamed,
        Err(why) => return RunEnd::Refused(why),
    };
    ended_as(streamed, &plan.title(), |tail| plan.failed(tail))
}

/// Why `plan` may not go to git now, if it may not: its names, its id, its remote, and for a
/// push the local tag, which must be where the question saw it.
fn check(git: &Git, plan: &TagPlan) -> Result<(), String> {
    check_branch(&plan.name)?;
    check_id(&plan.id)?;
    if let Some(remote) = &plan.remote
        && !remotes(git)?.contains(remote)
    {
        return Err("That remote is gone: t asks again".to_owned());
    }
    if plan.act == TagAct::Push && local_id(git, &plan.name).as_deref() != Some(&plan.id) {
        return Err(format!(
            "The tag {} moved since the question: t p asks again",
            oso_core::editor::row_text(&plan.name)
        ));
    }
    Ok(())
}

/// The local tags, at most [`MAX_LISTED`], newest first. git stops a little past what is kept.
fn list(git: &Git) -> Result<Vec<String>, String> {
    let count = format!("--count={}", MAX_LISTED + 64);
    let words = [
        "for-each-ref",
        &count,
        "--sort=-creatordate",
        "--format=%(refname:lstrip=2)",
        "refs/tags",
    ];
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
    Ok(super::super::branch::names(
        &out.stdout[..whole],
        MAX_LISTED,
    ))
}

/// What `act` on the tag `name`, at `remote` if it needs one, comes to for its question.
fn plan(
    git: &Git,
    (name, act, remote): (String, TagAct, Option<String>),
    watch: &Watch<'_>,
) -> Result<TagPlan, String> {
    check_branch(&name)?;
    let shown = oso_core::editor::row_text(&name);
    if act.remote() {
        let Some(remote) = &remote else {
            return Err("No remote was named".to_owned());
        };
        if !remotes(git)?.contains(remote) {
            return Err(format!(
                "No remote here is named {}",
                oso_core::editor::row_text(remote)
            ));
        }
    }
    let id = match act {
        TagAct::Delete | TagAct::Push => {
            local_id(git, &name).ok_or_else(|| format!("No tag here is named {shown}"))?
        }
        TagAct::DeleteRemote => {
            let remote = remote.as_deref().unwrap_or_default();
            remote_id(git, remote, &name, watch)?.ok_or_else(|| {
                format!("{} has no tag {shown}", oso_core::editor::row_text(remote))
            })?
        }
    };
    Ok(TagPlan {
        name,
        act,
        id,
        remote: remote.filter(|_| act.remote()),
    })
}

/// The id the local tag `name` holds, a tag object's or a commit's, if there is one.
fn local_id(git: &Git, name: &str) -> Option<String> {
    let full = TagPlan::full(name);
    let words = ["rev-parse", "--verify", "--quiet", &full];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let out = git.run(&words, &[], MAX_SHORT).ok()?;
    let id = std::str::from_utf8(trim_line(&out)).ok()?;
    (matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| id.to_owned())
}

/// The id `remote` holds for the tag `name`, asked of it, `None` if it has none. It runs as a
/// fetch's long run, in a session of its own with no controlling terminal, so that no `ssh` or
/// credential helper asks on the terminal oso was started from; the runner's stop ends it.
fn remote_id(
    git: &Git,
    remote: &str,
    name: &str,
    watch: &Watch<'_>,
) -> Result<Option<String>, String> {
    let full = TagPlan::full(name);
    let words = ["ls-remote", "--tags", "--refs", "--", remote, &full];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let mut out: Vec<u8> = Vec::new();
    let stop = || watch.stop.load(Ordering::SeqCst) || watch.root.revoked();
    let status = (git.for_fetch())
        .run_long_with(&words, &[], None, &stop, &mut |piece| {
            if let Some(piece) = piece
                && out.len() < MAX_LIST
            {
                out.extend_from_slice(piece);
            }
        })
        .map_err(|e| e.to_string())?;
    if !status.success() {
        let said = String::from_utf8_lossy(&out);
        return Err(super::super::remote::failed(
            &format!("git ls-remote {}", oso_core::editor::row_text(remote)),
            &said,
        ));
    }
    Ok(tag::remote_id(&out, name))
}
