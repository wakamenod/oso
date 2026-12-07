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
//!
//! A removal of a worktree that holds a session of a space other than the caller's (of any
//! space, for a caller in none) asks the same way, merged or not, naming each such session, its space and what the removal does to it
//! (ADR 0221). One that starts, works or needs input refuses instead; after `y`, one the
//! question did not name as it is now calls the removal off.
//!
//! A terminal session in the worktree, of any space, whose input box holds text asks the same
//! way, its text quoted in a label agents cannot read (ADR 0248); after `y`, a box that holds
//! other text than the question showed calls the removal off. The agent hears only that the
//! person was asked, how many drafts they were shown, and their answer.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::json;

use super::super::super::App;
use super::asks::Plan;
use super::question::details;
use super::reads::JOB_WITHIN;
use super::{Caller, Job, Pending, QUESTION_WAITS, shown};
use crate::channel::{Connection, Reply};
use crate::git::{TrustedRoot, printable};
use crate::sessions::hosted::Run;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::close::{SCROLLED_BACK, Standing};
use crate::sessions::tools::remove::{
    Drafted, Fate, OTHER_UNNAMED, OTHERS_DETAILS, Other, drafts_details, drafts_said, other_refuses,
};
use crate::sessions::tools::{self as rules, Tool};
use crate::sessions::worktree::checks::{self, Check};
use crate::sessions::worktree::jobs::{self, Asked, Checked, Go, Report};

mod drafts;

use drafts::{Shown, shown as drafts_shown, still_drafted};

/// The most names of what git ignored a reply gives.
const NAMES: usize = 20;

/// The sessions of other spaces in a worktree, and its sessions whose input box holds text.
type Found = (Vec<(SessionId, Other)>, Vec<(SessionId, Drafted)>);

/// The sessions of other spaces in a worktree, by id, with what its removal does to each.
type Named = Vec<(SessionId, Fate)>;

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
    /// The sessions of other spaces in it that the person's `y` let it stop or archive: any
    /// other calls it off.
    others: Named,
    /// The drafts the person's `y` let it lose (ADR 0248): a box that holds other text calls
    /// it off.
    drafts: Shown,
    /// The caller's own space, as it was when the removal started, whose sessions alone it may
    /// stop unasked (none: in no space, so only those in no space): judged again from it, not
    /// from the caller's connection, which may be gone by then.
    scope: Option<SpaceId>,
    /// The repository a call by path acts in, from the trust list (ADR 0222): asked again just
    /// before git runs, as the person may have stopped trusting it meanwhile.
    acting: Option<Box<TrustedRoot>>,
}

/// A removal of a worktree whose branch is not merged, or that holds sessions of other spaces,
/// which waits for the person's `y`.
#[derive(Debug)]
pub(in crate::app) struct AskedRemoval {
    path: PathBuf,
    /// What the job's checks found, which the question names.
    checked: Checked,
    /// The sessions of other spaces the question named.
    others: Named,
    /// The drafts the question showed.
    drafts: Shown,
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
        let (others, drafts) = match self.may_remove(caller, &path) {
            Ok(found) => found,
            Err(why) => return pending.answer(Err(why)),
        };
        // A session of a space other than the caller's in it, or text in a session's input
        // box: the person is asked, merged or not.
        let asked = if others.is_empty() && drafts.is_empty() {
            Asked::Unasked
        } else {
            Asked::Asking
        };
        let scope = caller.own_space().cloned();
        let acting = caller.acting_at.clone();
        let carried = (Vec::new(), Vec::new(), scope, acting);
        self.start_tool_removal(pending, trust, path, asked, carried);
    }

    /// What refuses `caller`'s removal of the worktree at `path` before its job, if anything:
    /// its own session's, sessions not all known yet, a session of another space in it that
    /// is not settled, or what the UI holds. Else the sessions of other spaces in it and the
    /// text in its sessions' input boxes, which the person is asked about.
    fn may_remove(&self, caller: &Caller, path: &Path) -> Result<Found, String> {
        if caller.runs_in.starts_with(path) {
            return Err("that worktree is your own session's".into());
        }
        // A removal stops, or archives, no session of another space unasked: so not before the
        // sessions an earlier oso remembered are known.
        if !self.hosting.adopting.recalled {
            return Err("oso is still reading its sessions: try again".into());
        }
        let others = self.others_at(caller.own_space(), path)?;
        // What the UI holds is looked at before the job, which looks at the rest.
        if let Some(check) = checks::held_refusal(&self.held_at(path)) {
            return Err(format!("kept: {}", check.why()));
        }
        Ok((others, self.drafts_at(path)?))
    }

    /// The sessions in the worktree at `path` outside space `scope`, the caller's own (for
    /// `None`, those in any space), each with what its removal does to it.
    ///
    /// # Errors
    ///
    /// Why the removal is refused: one is starting, works or needs input, judged as
    /// `space_close` judges it (ADR 0219). Text in its input box asks the person instead
    /// (`drafts_at`, ADR 0248). A background shell is the job's to read (check 4).
    fn others_at(
        &self,
        scope: Option<&SpaceId>,
        path: &Path,
    ) -> Result<Vec<(SessionId, Other)>, String> {
        let spaces = self.watch.spaces();
        let mut others = Vec::new();
        for session in self.others_in(scope, path) {
            let space = (self.space_of_session(session))
                .and_then(|at| spaces.get(at))
                .map(|space| space.label().to_owned());
            let refused = |why: &str| other_refuses(&session.name, space.as_deref(), why);
            let fate = match session.run {
                _ if session.archived && !session.runs() => Fate::Archived,
                Run::Stopped | Run::Failed => Fate::Stopped,
                Run::Starting | Run::Running { .. } => match self.close_standing(session.key) {
                    Standing::Starting => return Err(refused("is starting")),
                    Standing::Busy => return Err(refused("is working or needs input")),
                    // Asked about with the rest of the worktree's drafts (ADR 0248).
                    Standing::Drafting => Fate::Runs,
                    Standing::ScrolledBack => return Err(refused(SCROLLED_BACK)),
                    // As `space_close` judges them, failing closed.
                    Standing::Stopping => return Err(refused("is being stopped")),
                    Standing::NoProcess => {
                        return Err(refused("runs a process oso does not know"));
                    }
                    Standing::Settled { .. } => Fate::Runs,
                },
            };
            let other = Other {
                name: session.name.clone(),
                space,
                fate,
            };
            others.push((session.id.clone(), other));
        }
        Ok(others)
    }

    /// Starts the removal job of the worktree at `path`, as `asked`, whose end answers `pending`.
    fn start_tool_removal(
        &mut self,
        pending: Pending,
        trust: jobs::Trust,
        path: PathBuf,
        asked: Asked,
        (others, drafts, scope, acting): (Named, Shown, Option<SpaceId>, Option<TrustedRoot>),
    ) {
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        let unmerged = match &asked {
            Asked::Named { unmerged, .. } => unmerged.clone(),
            Asked::Unasked | Asked::Asking => None,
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
                others,
                drafts,
                scope,
                acting: acting.map(Box::new),
            }),
        );
    }

    /// The agent's removal of the worktree at `path` found its branch not merged, or was one
    /// that asks as sessions of other spaces are in it, and removed nothing: the person is
    /// asked, each time and whatever their configuration (ADR 0220).
    fn ask_to_remove(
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
                "Worktree {place} kept: the agent's call ended before you were asked"
            ));
        };
        let checked = match result {
            Ok(checked) => checked,
            Err(check) => return pending.answer(Err(format!("kept: {}", check.why()))),
        };
        let caller = match self.removal_caller(connection, &path) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        let (others, drafts) = match self.may_remove(&caller, &path) {
            Ok(found) => found,
            Err(why) => return pending.answer(Err(why)),
        };
        if others.is_empty() && drafts.is_empty() && checked.unmerged.is_none() {
            // The sessions of other spaces and the drafts went meanwhile, and its branch is
            // merged: it goes with no question (Q14), its checks run again.
            let trust = match self.caller_trust(&caller) {
                Ok(trust) => trust,
                Err(why) => return pending.answer(Err(why)),
            };
            let scope = caller.own_space().cloned();
            return self.start_tool_removal(
                pending,
                trust,
                path,
                Asked::Unasked,
                (Vec::new(), Vec::new(), scope, caller.acting_at.clone()),
            );
        }
        if self.agent_question_waits() {
            return pending.answer(Err(QUESTION_WAITS.into()));
        }
        let (named, shown_others): (Named, Vec<Other>) = (others.into_iter())
            .map(|(id, other)| ((id, other.fate), other))
            .unzip();
        let drafted: Vec<Drafted> = drafts.iter().map(|(_, drafted)| drafted.clone()).collect();
        let (label, short, details) =
            asked_words(&caller.name, &path, (&shown_others, &drafted), &checked);
        // No word of a draft: the log is no place for the person's text.
        self.agent_log(match (named.is_empty(), drafted.is_empty()) {
            (true, true) => "worktree_remove: asking, its branch is not merged",
            (false, true) => "worktree_remove: asking, sessions of other spaces are in it",
            (_, false) => "worktree_remove: asking, a session's input box holds text",
        });
        let ids = (caller.id.clone(), target(&path));
        // A label that quotes a draft is withheld from agents (ADR 0248).
        let withheld = !drafted.is_empty();
        let plan = Plan::Remove(Box::new(AskedRemoval {
            path,
            checked,
            others: named,
            drafts: drafts_shown(&drafts),
        }));
        match short {
            Some(short) => self.queue_question_or_short(
                pending,
                ids,
                (label, short, details),
                (plan, withheld),
            ),
            None => self.queue_question(pending, ids, (label, details), plan),
        }
    }

    /// The person's `y` to an agent's removal of a worktree whose branch is not merged, or
    /// that holds sessions of other spaces: a removal that runs every check again, as the
    /// question named it (ADR 0220).
    pub(super) fn carry_out_remove(&mut self, pending: Pending, asked: AskedRemoval) {
        let AskedRemoval {
            path,
            checked,
            others,
            drafts,
        } = asked;
        let caller = match self.removal_caller(pending.connection, &path) {
            Ok(caller) => caller,
            Err(why) => return pending.answer(Err(why)),
        };
        let trust = match self.caller_trust(&caller) {
            Ok(trust) => trust,
            Err(why) => return pending.answer(Err(why)),
        };
        let now = self.may_remove(&caller, &path);
        let still = now.and_then(|(now, drafted)| {
            still_named(&others, &now)?;
            still_drafted(&drafts, &drafted)
        });
        if let Err(why) = still {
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
        let scope = caller.own_space().cloned();
        let acting = caller.acting_at.clone();
        let carried = (others, drafts, scope, acting);
        self.start_tool_removal(pending, trust, path, asked, carried);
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
        let Some(Job::Removing(removing)) = self.hosting.tools.jobs.get(&token) else {
            return;
        };
        let (asked, named, scope) = (
            removing.unmerged.as_ref(),
            &removing.others[..],
            removing.scope.as_ref(),
        );
        let untrusted = (removing.acting.as_ref()).filter(|root| !self.still_trusted(root));
        let held = match untrusted {
            Some(_) => Err("its repository is no longer trusted".to_owned()),
            None => held_still(&self.held_at(path), asked),
        };
        if let Err(why) = held {
            // Its call hears why now; the job's end then says only that it was called off.
            if let Some(Job::Removing(removing)) = self.hosting.tools.jobs.get_mut(&token)
                && let Some(pending) = removing.pending.take()
            {
                pending.answer(Err(format!("kept: {why}")));
            }
            return;
        }
        // Another space's session may have come in, or started, since the call or the
        // question: a removal stops or archives only those the person's `y` let it, judged by
        // the caller's space when it started, whether its call is still there or not. So with
        // a draft: one typed since, or typed on, calls it off (ADR 0248).
        let others = (self.others_at(scope, path))
            .and_then(|now| still_named(named, &now))
            .and_then(|()| still_drafted(&removing.drafts, &self.drafts_at(path)?));
        if let Err(why) = others {
            if let Some(Job::Removing(removing)) = self.hosting.tools.jobs.get_mut(&token)
                && let Some(pending) = removing.pending.take()
            {
                pending.answer(Err(why));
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
            others,
            drafts,
            ..
        } = removing;
        // The person was asked about its branch, the sessions of other spaces in it, or its
        // drafts; the agent hears how many drafts, never their text.
        let asked = unmerged.is_some() || !others.is_empty() || !drafts.is_empty();
        let drafts = drafts.len();
        let report = match report {
            Report::Checked { result, .. } => {
                return self.ask_to_remove(connection, pending, path, result);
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
                    "drafts": drafts,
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

/// The question of `caller`'s removal of the worktree at `path`, which `checked` found, with
/// the sessions of other spaces in it and its sessions' drafts: its label; what the frame
/// shows if it would cut a label that names sessions of other spaces or drafts, what goes
/// first and the names last, so that a cut loses names, never a consequence (ADR 0221; ADR
/// 0220's question alone already puts what `y` does before its names); and what `?` shows.
fn asked_words(
    caller: &str,
    path: &Path,
    (others, drafted): (&[Other], &[Drafted]),
    checked: &Checked,
) -> (String, Option<String>, String) {
    let place = shown(path);
    let said = [
        rules::remove::others_said(others),
        drafts_said(drafted),
        (checked.unmerged.as_ref()).map_or_else(String::new, checks::Unmerged::said),
    ];
    let label = rules::remove_question(caller, &place, &said);
    let of_others = if others.is_empty() {
        ""
    } else {
        OTHERS_DETAILS
    };
    let of_drafts = drafts_details(drafted);
    let more = deleted_details(&checked.ignored);
    let details = details(
        caller,
        &label,
        &format!("{}{of_others}{of_drafts}{more}", rules::REMOVE_DETAILS),
    );
    let short = (!others.is_empty() || !drafted.is_empty()).then(|| {
        rules::remove::remove_question_short(
            caller,
            &place,
            (others, drafted.len()),
            (checked.unmerged.as_ref()).map(|u| (&*u.words, u.review.len())),
        )
    });
    (label, short, details)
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

/// Whether the sessions of other spaces in a worktree `now` are all among those the person's
/// question `named`, each as far along as it was then: one that runs now, named as stopped,
/// would be stopped unasked.
///
/// # Errors
///
/// Why the removal is called off.
fn still_named(named: &[(SessionId, Fate)], now: &[(SessionId, Other)]) -> Result<(), String> {
    let asked = |(id, other): &(SessionId, Other)| {
        (named.iter()).any(|(was, fate)| was == id && fate.covers(other.fate))
    };
    if now.iter().all(asked) {
        Ok(())
    } else {
        Err(OTHER_UNNAMED.into())
    }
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
    use super::{held_still, still_named, target};
    use crate::sessions::identity::SessionId;
    use crate::sessions::tools::remove::{Fate, Other};
    use crate::sessions::worktree::checks::{Held, Unmerged};
    use std::path::Path;

    #[test]
    fn a_session_of_another_space_the_question_did_not_name_as_it_is_calls_the_removal_off() {
        let (one, two) = (
            SessionId::from_random([1; 16]),
            SessionId::from_random([2; 16]),
        );
        let now = |id: &SessionId, fate| {
            let other = Other {
                name: "x".into(),
                space: Some("s".into()),
                fate,
            };
            (id.clone(), other)
        };
        let named = [(one.clone(), Fate::Stopped)];
        assert_eq!(still_named(&named, &[now(&one, Fate::Stopped)]), Ok(()));
        // Archived since, or gone: nothing more is done to it than asked.
        assert_eq!(still_named(&named, &[now(&one, Fate::Archived)]), Ok(()));
        assert_eq!(still_named(&named, &[]), Ok(()));
        // Resumed since: `y` did not let the removal stop it.
        assert!(still_named(&named, &[now(&one, Fate::Runs)]).is_err());
        // Come in since.
        let both = [now(&one, Fate::Stopped), now(&two, Fate::Archived)];
        assert!(still_named(&named, &both).is_err());
        // A question about the branch alone named none.
        assert!(still_named(&[], &[now(&two, Fate::Archived)]).is_err());
    }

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
