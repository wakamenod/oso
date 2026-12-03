//! `worktree_remove` for an agent (ADR 0121, Q14, the author's choice): no question once every
//! check holds, run in the job that removes the worktree, never with `--force`, and the branch
//! kept. The reply names what git ignored there, which went with it, and the person's echo area
//! says which session removed what.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! A branch not merged asks the person each time, whatever their configuration (ADR 0220): the
//! job removes nothing and says so, and the question opens once the person is free. Their `y`
//! starts a removal that runs every check again and refuses a branch or tip other than the one
//! asked about; `n` or `C-g` refuses the same call for a minute. Only the person answers it.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::json;

use super::super::super::App;
use super::asks::Plan;
use super::question::details;
use super::reads::JOB_WITHIN;
use super::{Caller, Job, Pending, QUESTION_WAITS, shown};
use crate::channel::{Connection, Reply};
use crate::git::printable;
use crate::sessions::tools::{self as rules, Tool};
use crate::sessions::worktree::checks::{self, Check};
use crate::sessions::worktree::jobs::{self, Asked, Checked, Go, Report};

/// The most names of what git ignored a reply gives.
const NAMES: usize = 20;

/// A removal an agent asked for.
#[derive(Debug)]
pub(in crate::app) struct Removing {
    pub(super) connection: Connection,
    /// The call that waits, until it is answered that the removal goes on.
    pub(super) pending: Option<Pending>,
    pub(super) started: Instant,
    path: PathBuf,
    /// The branch not merged that the person's `y` let it take (ADR 0220): no session ready
    /// for review that the question did not name is stopped.
    unmerged: Option<checks::Unmerged>,
}

/// A removal of a worktree whose branch is not merged, which waits for the person's `y`.
#[derive(Debug)]
pub(in crate::app) struct AskedRemoval {
    path: PathBuf,
    /// What the job's checks found, which the question names.
    checked: Checked,
}

impl App {
    /// `worktree_remove` of the worktree at `path`, from `caller`.
    pub(super) fn tool_worktree_remove(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        path: PathBuf,
    ) {
        if let Err(why) = self.admit_tool(tool, caller, &target(&path)) {
            return pending.answer(Err(why));
        }
        let trust = match self.caller_trust(caller) {
            Ok(trust) => trust,
            Err(why) => return pending.answer(Err(why)),
        };
        if let Err(why) = self.may_remove(caller, &path) {
            return pending.answer(Err(why));
        }
        self.start_tool_removal(pending, trust, path, Asked::Unasked);
    }

    /// What refuses `caller`'s removal of the worktree at `path` before its job, if anything:
    /// its own session's, sessions not all known yet, another space's session in it, or what
    /// the UI holds.
    fn may_remove(&self, caller: &Caller, path: &Path) -> Result<(), String> {
        if caller.runs_in.starts_with(path) {
            return Err("that worktree is your own session's".into());
        }
        // An orchestrator's removal would stop, or archive, no session of another space (Q7):
        // so not before the sessions an earlier oso remembered are known.
        if caller.scoped() && !self.hosting.adopting.recalled {
            return Err("oso is still reading its sessions: try again".into());
        }
        if self.others_in(caller, path) {
            return Err("a session outside your space is in that worktree".into());
        }
        // What the UI holds is looked at first, and the job looks at the rest.
        if let Some(check) = checks::held_refusal(&self.held_at(path)) {
            return Err(format!("kept: {}", check.why()));
        }
        Ok(())
    }

    /// Starts the removal job of the worktree at `path`, as `asked`, whose end answers `pending`.
    fn start_tool_removal(
        &mut self,
        pending: Pending,
        trust: jobs::Trust,
        path: PathBuf,
        asked: Asked,
    ) {
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        let unmerged = match &asked {
            Asked::Named { unmerged, .. } => unmerged.clone(),
            Asked::Unasked => None,
        };
        self.worktree_jobs()
            .remove(token, trust, path.clone(), snapshot, asked);
        self.wake_after(JOB_WITHIN);
        self.hosting.tools.jobs.insert(
            token,
            Job::Removing(Removing {
                connection: pending.connection,
                pending: Some(pending),
                started: Instant::now(),
                path,
                unmerged,
            }),
        );
    }

    /// The agent's removal of the worktree at `path` found its branch not merged, and removed
    /// nothing: the person is asked, each time and whatever their configuration (ADR 0220).
    fn ask_to_remove_unmerged(
        &mut self,
        connection: Connection,
        pending: Option<Pending>,
        path: PathBuf,
        result: Result<Checked, Check>,
    ) {
        let place = printable(&shown(&path), 200);
        let Some(pending) = pending else {
            // Its call went, or ran out of time: no one is asked.
            self.agent_log("worktree_remove: kept");
            return self.editor.message(format!(
                "Worktree {place} kept: its branch is not merged, and the agent's call ended \
                 before you were asked"
            ));
        };
        let checked = match result {
            Ok(checked) if checked.unmerged.is_some() => checked,
            Ok(_) => return pending.answer(Err("the removal ended unexpectedly".into())),
            Err(check) => return pending.answer(Err(format!("kept: {}", check.why()))),
        };
        let caller = match self.removal_caller(connection, &path) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        if let Err(why) = self.may_remove(&caller, &path) {
            return pending.answer(Err(why));
        }
        if self.agent_question_waits() {
            return pending.answer(Err(QUESTION_WAITS.into()));
        }
        let said = checked.unmerged.as_ref().map(checks::Unmerged::said);
        let label = rules::remove_question(&caller.name, &shown(&path), &said.unwrap_or_default());
        let more = deleted_details(&checked.ignored);
        let details = details(
            &caller.name,
            &label,
            &format!("{}{more}", rules::REMOVE_DETAILS),
        );
        self.agent_log("worktree_remove: asking, its branch is not merged");
        self.queue_question(
            pending,
            (caller.id.clone(), target(&path)),
            (label, details),
            Plan::Remove(Box::new(AskedRemoval { path, checked })),
        );
    }

    /// The person's `y` to an agent's removal of a worktree whose branch is not merged: a
    /// removal that runs every check again, as the question named it (ADR 0220).
    pub(super) fn carry_out_remove(&mut self, pending: Pending, asked: AskedRemoval) {
        let AskedRemoval { path, checked } = asked;
        let caller = match self.removal_caller(pending.connection, &path) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        let trust = match self.caller_trust(&caller) {
            Ok(trust) => trust,
            Err(why) => return pending.answer(Err(why)),
        };
        if let Err(why) = self.may_remove(&caller, &path) {
            return pending.answer(Err(why));
        }
        let asked = Asked::Named {
            ignored: checked.ignored.len(),
            unmerged: checked.unmerged,
        };
        self.editor.message(format!(
            "Removing worktree {}…",
            printable(&shown(&path), 200)
        ));
        self.start_tool_removal(pending, trust, path, asked);
    }

    /// The session of `connection` as it calls on the worktree at `path` now: an orchestrator's
    /// call acts in its space's repository that holds it, as when it was made.
    fn removal_caller(&self, connection: Connection, path: &Path) -> Result<Caller, String> {
        let session = (self.hosting.table)
            .by_connection(connection)
            .ok_or("your session is gone")?;
        self.scoped_to_path(self.caller_of(session), path)
    }

    /// The checks of the agent's removal `token` held again in its job: what the UI holds is
    /// looked at once more, then the worktree's idle sessions are stopped before the job goes
    /// on, as for the person's removal; its space forgets it once git removed it. Not saying
    /// [`Go`] calls the removal off, which its
    /// [`Report::Removed`] then says.
    pub(super) fn tool_clear(&mut self, token: u64, path: &Path, go: Go) {
        // A removal the person stopped meanwhile clears nothing: its job ends saying so.
        if self.removal_was_stopped(token) {
            return;
        }
        let asked = match self.hosting.tools.jobs.get(&token) {
            Some(Job::Removing(removing)) => removing.unmerged.as_ref(),
            _ => None,
        };
        if let Err(why) = held_still(&self.held_at(path), asked) {
            // Its call hears why now; the job's end then says only that it was called off.
            if let Some(Job::Removing(removing)) = self.hosting.tools.jobs.get_mut(&token)
                && let Some(pending) = removing.pending.take()
            {
                pending.answer(Err(format!("kept: {why}")));
            }
            return;
        }
        // Another space's session may have come in since the call: an orchestrator's removal
        // archives none of them.
        let caller = (self.hosting.tools.jobs.get(&token))
            .and_then(|job| match job {
                Job::Removing(removing) => self.hosting.table.by_connection(removing.connection),
                _ => None,
            })
            .map(|session| self.caller_of(session));
        if caller.is_some_and(|caller| self.others_in(&caller, path)) {
            if let Some(Job::Removing(removing)) = self.hosting.tools.jobs.get_mut(&token)
                && let Some(pending) = removing.pending.take()
            {
                pending.answer(Err(
                    "a session outside your space is in that worktree".into()
                ));
            }
            return;
        }
        self.stop_idle_sessions_in(path);
        go.proceed();
    }

    /// The removal `removing` ended. Its call is answered, unless it was answered already that
    /// the removal goes on; the echo area says how it went either way.
    pub(super) fn tool_removed(&mut self, removing: Removing, report: Report) {
        let Removing {
            connection,
            pending,
            path,
            unmerged,
            ..
        } = removing;
        let asked = unmerged.is_some();
        let report = match report {
            Report::Checked { result, .. } => {
                return self.ask_to_remove_unmerged(connection, pending, path, result);
            }
            report => report,
        };
        let path: &Path = &path;
        let answer = |reply: Reply| {
            if let Some(pending) = pending {
                pending.answer(reply);
            }
        };
        let Report::Removed { result, .. } = report else {
            return answer(Err("the removal ended unexpectedly".into()));
        };
        // The echo area says how it went.
        self.request_redraw();
        let place = printable(&shown(path), 200);
        let who = self
            .hosting
            .table
            .by_connection(connection)
            .map_or_else(|| "an agent".to_owned(), |s| printable(&s.name, 40));
        match result {
            Ok(ignored) => {
                let archived = self.forget_removed_worktree(path);
                self.editor.message(format!(
                    "Session {who} removed worktree {place}; its branch is kept{}",
                    super::super::worktrees::archived_note(archived)
                ));
                self.agent_log("worktree_remove: removed");
                let names: Vec<String> = ignored
                    .iter()
                    .take(NAMES)
                    .map(|name| name.display().to_string())
                    .collect();
                answer(Ok(json!({
                    "removed": shown(path),
                    "branch_kept": true,
                    "deleted_ignored": names,
                    "deleted_ignored_count": ignored.len(),
                    "archived": archived,
                    "asked": asked,
                })));
            }
            Err(why) => {
                self.agent_log("worktree_remove: kept");
                self.editor.message(format!("Worktree {place} kept: {why}"));
                // A stop's words for the person are not the agent's to act on.
                answer(Err(format!("kept: {}", jobs::for_agent(&why))));
            }
        }
        self.relist_if_shown();
    }
}

/// The agent's call on the worktree at `path`, by the path's parts, so that `/r/w/` and `/r/w`
/// are one call and the person's `n` holds both.
fn target(path: &Path) -> String {
    shown(&path.components().collect::<PathBuf>())
}

/// Whether what the UI holds of a worktree still lets its removal go on as it clears it: no
/// check refuses, and for a branch not merged, `asked`, no session is ready for review that the
/// question did not name (ADR 0220).
///
/// # Errors
///
/// Why not.
pub(in crate::app) fn held_still(
    held: &checks::Held,
    asked: Option<&checks::Unmerged>,
) -> Result<(), String> {
    if let Some(check) = checks::held_refusal(held) {
        return Err(check.why());
    }
    if let Some(asked) = asked
        && held.review.iter().any(|name| !asked.review.contains(name))
    {
        return Err(
            "a session in it became ready for review since the question: run worktree-remove \
             again"
                .into(),
        );
    }
    Ok(())
}

/// What `?` adds of what git ignores in the worktree, which goes with it.
fn deleted_details(ignored: &[PathBuf]) -> String {
    if ignored.is_empty() {
        return String::new();
    }
    let names: Vec<String> = (ignored.iter())
        .take(NAMES)
        .map(|name| printable(&name.display().to_string(), 80))
        .collect();
    let more = ignored.len().saturating_sub(NAMES);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!(
        "\n\nWhat git ignores there is deleted with it: {}{more}.",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::{held_still, target};
    use crate::sessions::worktree::checks::{Held, Unmerged};
    use std::path::Path;

    #[test]
    fn a_call_is_one_target_however_its_path_is_spelled() {
        let one = target(Path::new("/r/.claude/worktrees/a"));
        assert_eq!(target(Path::new("/r/.claude/worktrees/a/")), one);
        assert_eq!(target(Path::new("/r//.claude/./worktrees/a")), one);
    }

    #[test]
    fn a_session_ready_for_review_the_question_did_not_name_calls_the_removal_off() {
        let asked = Unmerged {
            branch: "a".into(),
            tip: "a".repeat(40),
            words: "has no commits of its own".into(),
            review: vec!["one".into()],
        };
        let held = |review: &[&str]| Held {
            review: review.iter().map(|name| (*name).to_owned()).collect(),
            ..Held::default()
        };
        assert_eq!(held_still(&held(&["one"]), Some(&asked)), Ok(()));
        assert_eq!(held_still(&held(&[]), Some(&asked)), Ok(()));
        assert!(held_still(&held(&["one", "two"]), Some(&asked)).is_err());
        // A merged branch's removal stops what is settled, as before.
        assert_eq!(held_still(&held(&["two"]), None), Ok(()));
        let busy = Held {
            busy: vec!["b".into()],
            ..Held::default()
        };
        assert!(held_still(&busy, None).is_err());
    }
}
