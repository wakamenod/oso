//! The session tools that only read (ADR 0121, step 6): `session_list` and `session_state`
//! from the hosted table, and `worktree_list` from a listing job whose rows it gathers.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A space's orchestrator is listed, under `request`, what each native worker of its space
//!   asks the person now (ADR 0186), as `stand_in::listing` gives it. No other caller is.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::App;
use super::super::hosting::now_ms;
use super::super::hosting::reports::Last;
use super::super::worktrees::hosted_state;
use super::{Caller, Job, Lister, Pending, shown};
use crate::channel::Reply;
use crate::channel::protocol::sessions::JOB_ANSWER_WITHIN;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::{Hosted, Run};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::jobs::{Report, Trust};

mod rows;
mod worktree_row;
use rows::{page, short_row};
use worktree_row::{ListedRow, worktree_row_json};

/// The most sessions one reply of `session_list` or `space_status` gives.
const PAGE: usize = 256;
/// The most bytes of session rows, as JSON, one reply of `session_list` or `space_status` gives,
/// past its first row: an agent reads the whole reply.
const PAGE_BYTES: usize = 32 * 1024;
/// The most worktree listings one caller runs a minute, and at once.
const LISTINGS_A_MINUTE: usize = 6;
/// How long a listing gathers before its reply goes with the rows so far, or a removal runs
/// before its reply says it goes on: within the server's wait for the reply.
pub(in crate::app) const JOB_WITHIN: Duration = JOB_ANSWER_WITHIN;

/// A worktree listing an agent waits for.
#[derive(Debug)]
pub(in crate::app) struct Listing {
    pub(super) pending: Pending,
    started: Instant,
    /// How many rows the job found, once it says.
    expected: Option<usize>,
    /// Each row with what the UI held of it when it came, so that the reply costs little.
    rows: Vec<ListedRow>,
    /// The space an orchestrator's listing names the sessions of; others it only counts.
    scope: Option<SpaceId>,
    /// The caller's own space, whatever its part there: the only sessions a merged row of this
    /// listing makes idle (ADR 0121, "Merged work is not ready for review, as amended").
    own_space: Option<SpaceId>,
    /// The hosted session that asks, if one does: its `worktree_remove` asks the person about a
    /// worktree that holds another session outside its own space (ADR 0221).
    asker: Option<SessionKey>,
    /// The space whose worktrees the caller removes with no question, if the person's setting
    /// lets it (ADR 0331).
    saving: Option<SpaceId>,
}

impl App {
    /// The selected window's project's root, for a connection that is no hosted session.
    fn outside_root(&self) -> Result<PathBuf, String> {
        let project = self.editor.current().1.project();
        project
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf())
            .ok_or_else(|| "the selected window shows no project".to_owned())
    }

    /// `session_list`: every hosted session for a session's agent (the author's choice), only
    /// its space's for a space's orchestrator (ADR 0136, Q7), only the selected window's
    /// project's for another, from `offset`, a page at most; with `next_offset` where the next
    /// page starts, if one is left.
    pub(super) fn session_list(&self, caller: Option<&Caller>, offset: usize) -> Reply {
        let within = match caller {
            Some(_) => None,
            None => Some(self.outside_root()?),
        };
        let now = (Instant::now(), now_ms());
        let you = caller.map(|caller| &caller.id);
        let seen = self
            .hosting
            .table
            .all()
            .iter()
            .filter(|s| {
                within
                    .as_deref()
                    .is_none_or(|root| s.directory.starts_with(root))
            })
            .filter(|s| self.caller_sees(caller, s))
            .enumerate()
            .skip(offset)
            .map(|(at, session)| (at, self.session_json(session, caller, now)));
        let (sessions, next) = page(seen, PAGE, PAGE_BYTES);
        let mut reply = json!({
            "you": you.map(SessionId::as_str),
            "sessions": sessions,
            "more": next.is_some(),
        });
        if let Some(next) = next {
            reply["next_offset"] = json!(next);
        }
        Ok(reply)
    }

    /// `session_state`: one session, by its id or its name.
    pub(super) fn session_state(&self, caller: Option<&Caller>, session: &str) -> Reply {
        let found = self.find_session(caller, session)?;
        let now = (Instant::now(), now_ms());
        let mut state = self.session_json(found, caller, now);
        if let Some(message) = caller.and_then(|caller| self.message_of(caller, found.key)) {
            state["message"] = message;
        }
        // A review keyed to a session comes with ADR 0122's later steps.
        state["review"] = Value::Null;
        Ok(state)
    }

    /// `space_status`: the caller's issue space, its repositories with their trust, where its
    /// instructions are kept (ADR 0136, step 4), and a page of its sessions that are not
    /// archived, each in a short row, with how many are archived ("Session rows in
    /// `space_status`, as amended"). The instructions are named by their path: the UI thread
    /// reads no file.
    pub(super) fn space_status(&self, caller: Option<&Caller>) -> Reply {
        let caller = caller.ok_or("space_status is only for a session oso started")?;
        let spaces = self.watch.spaces();
        let space = caller
            .space
            .as_ref()
            .ok_or("your session is in no issue space")?;
        let at = spaces
            .find(&space.id)
            .ok_or("your session is in no issue space")?;
        let stored = spaces
            .stored(at)
            .ok_or("your session is in no issue space")?;
        let repositories: Vec<Value> = spaces
            .member_names(at)
            .iter()
            .map(|(name, root)| {
                let trusted = stored.member(root).is_some_and(|m| self.trusts(m));
                json!({ "name": name, "path": shown(root), "trusted": trusted })
            })
            .collect();
        let table = self.hosting.table.all();
        let orchestrator = (stored.orchestrator.as_ref())
            .map(|id| table.iter().find(|s| &s.id == id).map(|s| s.name.clone()));
        let now = (Instant::now(), now_ms());
        // Counted in `session_list`'s order, which for a scoped caller holds the same sessions,
        // archived ones too: its `next_offset` continues there.
        let theirs = || {
            (table.iter())
                .filter(|s| self.session_in_space(s, &space.id))
                .enumerate()
        };
        let archived = theirs().filter(|(_, s)| s.archived).count();
        let shown_rows = (theirs().filter(|(_, s)| !s.archived))
            .map(|(at, session)| (at, short_row(self.session_json(session, Some(caller), now))));
        let (sessions, next) = page(shown_rows, PAGE, PAGE_BYTES);
        // Its pull requests, as `*pulls*` orders them, with no title: anyone's words (ADR 0275,
        // Q3).
        let mut pulls: Vec<_> = self.watch.pulls().of_space(&stored.id).collect();
        pulls.sort_by_key(|pull| crate::sessions::spaces::pulls::shown_order(pull));
        let pull_requests: Vec<Value> = (pulls.into_iter())
            .map(crate::sessions::spaces::pulls::for_agent)
            .collect();
        let instructions = self.hosting.state_directory().map(|state| {
            let file =
                crate::sessions::spaces::probe::instructions_path(&state, stored.id.as_str());
            shown(&file)
        });
        Ok(json!({
            "space": stored.name,
            // What the person sees it called, and what it is for: the person's words, in a
            // record agents in oso can write too, with no invisible character (ADR 0159).
            "display_name": crate::sessions::spaces::orchestrator::plain(stored.label()),
            "description": stored.description,
            // Its issue, as the space keeps it: `HOST/OWNER/REPO#N`, `#N`, a tracker's key or
            // empty; never fetched (ADR 0275).
            "issue": crate::sessions::spaces::orchestrator::plain(&stored.issue),
            // The session whose `space_new` made it, whose words the description then is
            // (ADR 0265).
            "made_by": stored.made_by.as_ref().map(|by| by.name.clone()),
            // The workers' address: SendMessage (to: this name).
            "orchestrator": orchestrator.map(|name| name.unwrap_or_else(|| stored.name.clone())),
            "you_orchestrate": caller.orchestrator(),
            // Your part, and why a former orchestrator is one (ADR 0223).
            "your_role": space.role.word(),
            "former_because": space.former,
            "repositories": repositories,
            "instructions_file": instructions,
            "sessions": sessions,
            "archived": archived,
            "more_sessions": next.is_some(),
            "pull_requests": pull_requests,
            // A worker's `session_list` holds more than its space: no offset of it continues.
            "next_offset": next.filter(|_| caller.scoped()),
        }))
    }

    /// The session `session` names, by its id or else its name, `name@space` where names are
    /// shared (ADR 0275), among those `caller` sees:
    /// within the selected window's project for a connection that is no hosted session.
    ///
    /// # Errors
    ///
    /// Why none is found, for the agent: none, or several of that name.
    pub(super) fn find_session(
        &self,
        caller: Option<&Caller>,
        session: &str,
    ) -> Result<&crate::sessions::hosted::Hosted, String> {
        let within = match caller {
            Some(_) => None,
            None => Some(self.outside_root()?),
        };
        let all = self.hosting.table.all();
        let seen = |s: &&crate::sessions::hosted::Hosted| {
            within
                .as_deref()
                .is_none_or(|root| s.directory.starts_with(root))
                && self.caller_sees(caller, s)
        };
        if let Some(found) = all.iter().filter(seen).find(|s| s.id.as_str() == session) {
            return Ok(found);
        }
        // `name@space` names the one of its space where sessions share a name (ADR 0275).
        let named: Vec<_> = (all.iter().filter(seen))
            .map(|s| (s.name.as_str(), self.watch.space_slug(s.key), s))
            .collect();
        crate::sessions::identity::find_named(session, &named).map_err(str::to_owned)
    }

    /// The name Claude Code knows hosted `session` by (ADR 0155): while it runs, its
    /// registry's, as the poll last saw it from its own `claude`, else the name it was started
    /// with; else the `--name` its next start or resume passes, the record's.
    pub(in crate::app) fn messaging_name(&self, session: &Hosted) -> String {
        let running = session.runs().then(|| {
            (self.hosting.naming.messaging_name(session.key)).or(session.launched_as.as_deref())
        });
        running.flatten().unwrap_or(&session.name).to_owned()
    }

    /// A reply for a session, as `session_list` and `session_state` give it, with its state as
    /// `*Spaces*` and `*Worktrees*` have it: the taxonomy's, or `starting` or `running` while
    /// its live state is not known. `now` is the time as an instant and in ms since the epoch.
    /// The current orchestrator of the session's space is listed its request too; a worker its
    /// wake rule, and a current orchestrator `wakes: false` while its wakes are off (ADR 0302).
    fn session_json(
        &self,
        session: &Hosted,
        caller: Option<&Caller>,
        now: (Instant, u64),
    ) -> Value {
        let known = hosted_state(session, &self.watch);
        let state = known.map_or_else(|| session.run.label().to_owned(), |state| state.to_string());
        // The time in its state, while the worker's word on it holds; else since it last
        // changed in the table.
        let since = matches!(session.run, Run::Running { .. })
            .then(|| known.and(self.watch.since(session.key)))
            .flatten();
        let age_s = match since {
            Some(since) => now.0.saturating_duration_since(since).as_secs(),
            None => now.1.saturating_sub(session.changed) / 1000,
        };
        let mut listed = json!({
            "id": session.id.as_str(),
            "name": session.name,
            // What Claude Code's SendMessage and ListAgents know its claude by: the registry's
            // name while it runs, else the `--name` its next start or resume gives it, which a
            // rename changes at once (ADR 0155); the CLI may suffix a duplicate.
            // No `SendMessage` reaches a session on opencode.
            "messaging_name": (session.driver == Driver::Claude).then(|| self.messaging_name(session)),
            "directory": shown(&session.directory),
            "project": session.root.as_deref().map(shown),
            "space": self.watch.space_slug(session.key),
            "state": state,
            "age_s": age_s,
            "pinned": session.pinned,
            "archived": session.archived,
            "parent": session.parent.as_ref().map(SessionId::as_str),
            "driver": session.driver.name(),
            "external": false,
            "you": caller.map(|caller| &caller.id) == Some(&session.id),
        });
        // What it asks the person while it needs input: a recognised dialog's question, or a
        // start's fixed text; never other screen text ("A start that shows no prompt, as
        // amended"). A native session's is its `request`.
        if matches!(known, Some(crate::sessions::state::State::NeedsInput(_)))
            && let Some(question) = self.watch.question(session.key)
        {
            listed["question"] = json!(question);
        }
        // A worker's wake rule; a current orchestrator's wakes, only while off (ADR 0302).
        if self.workers_space(session).is_some() {
            listed["wake"] = json!(self.wake_rule_of(session).name());
        } else if self.watch.spaces().orchestrated_by(&session.id).is_some()
            && self.wakes_off_for(session).is_some()
        {
            listed["wakes"] = json!(false);
        }
        // A worker's last report, by its number alone (ADR 0352).
        if let Last::Filed(filed) = self.hosting.last_report(&session.id) {
            listed["report"] = json!({ "number": filed.report.number, "read": filed.report.read });
        }
        // Its state may be old: its terminal is scrolled back and its live screen could not be
        // read (ADR 0121, Q6 as amended).
        if self.stale_screen(session) {
            listed["stale"] = json!("scrolled back");
        }
        let orchestrator = (caller.filter(|caller| caller.orchestrator()))
            .and_then(|caller| Some((caller.key, &caller.space.as_ref()?.id)));
        let in_space = |space: &SpaceId| self.session_in_space(session, space);
        if lists_request(orchestrator, session.key, session.native, in_space) {
            listed["request"] =
                (self.native_request_listed(session.key, &session.directory, now.0))
                    .unwrap_or(Value::Null);
        }
        listed
    }

    /// `worktree_list`: the linked worktrees of the caller's repository, or of the selected
    /// window's project for another agent, gathered from a listing job.
    pub(super) fn tool_worktree_list(&mut self, pending: Pending, caller: Option<Caller>) {
        let own_space = (caller.as_ref())
            .and_then(|caller| caller.space.as_ref())
            .map(|space| space.id.clone());
        let scope = (caller.as_ref())
            .filter(|caller| caller.scoped())
            .and(own_space.clone());
        let (lister, trust) = match &caller {
            Some(caller) => (
                Lister::Session(caller.id.clone()),
                self.caller_trust(caller),
            ),
            None => (
                Lister::Outside(pending.connection),
                self.project_here().and_then(|id| self.trust_for(id)),
            ),
        };
        let trust: Trust = match trust {
            Ok(trust) => trust,
            Err(why) => return pending.answer(Err(why)),
        };
        // One agent listing runs at a time, whoever asks, so that agents never fill the
        // threads the person's worktree commands use.
        if self.hosting.tools.listing.is_some() {
            return pending.answer(Err(
                "another agent's worktree listing is running; try again in a moment".into(),
            ));
        }
        let now = Instant::now();
        let recent = self.hosting.tools.listings.entry(lister).or_default();
        recent.retain(|&at| now.saturating_duration_since(at) < Duration::from_secs(60));
        if recent.len() >= LISTINGS_A_MINUTE {
            return pending.answer(Err(format!(
                "at most {LISTINGS_A_MINUTE} worktree listings a minute; try again later"
            )));
        }
        recent.push(now);
        let token = self.worktree_token();
        let snapshot = self.worktree_snapshot();
        let stop = Arc::new(AtomicBool::new(false));
        self.worktree_jobs()
            .list_for_agent(token, trust, snapshot, Arc::clone(&stop));
        self.hosting.tools.listing = Some((token, stop));
        self.wake_after(JOB_WITHIN);
        self.hosting.tools.jobs.insert(
            token,
            Job::Listing(Listing {
                pending,
                started: now,
                expected: None,
                rows: Vec::new(),
                scope,
                asker: caller.as_ref().map(|caller| caller.key),
                saving: (caller.as_ref()).and_then(|caller| self.saving_space(caller).cloned()),
                own_space,
            }),
        );
    }

    /// The hosted sessions in the worktree at `path` that agent listing `token` may find
    /// merged: those of its caller's own space only (the author's choice), so none for a
    /// caller in no space, or once the listing has ended.
    pub(in crate::app) fn agent_listing_sessions(
        &self,
        token: u64,
        path: &Path,
    ) -> Vec<SessionKey> {
        let Some(Job::Listing(listing)) = self.hosting.tools.jobs.get(&token) else {
            return Vec::new();
        };
        let spaces = self.watch.spaces();
        let at = (self.hosting.table.all().iter())
            .filter(|session| session.directory.starts_with(path))
            .map(|session| {
                let space = (self.space_of_session(session))
                    .and_then(|at| spaces.stored(at))
                    .map(|stored| &stored.id);
                (session.key, space)
            });
        reached(listing.own_space.as_ref(), at)
    }

    /// A listing job reported for `listing`.
    pub(super) fn tool_listing(&mut self, token: u64, mut listing: Listing, report: Report) {
        match report {
            Report::Listed { result: Ok(n), .. } => listing.expected = Some(n),
            Report::Listed {
                result: Err(why), ..
            } => return listing.pending.answer(Err(why)),
            Report::Row { looked, .. } => {
                let path = &looked.listed.path;
                let held = self.held_at(path);
                let sessions = match &listing.scope {
                    Some(space) => self.space_sessions_in(path, space),
                    None => self.sessions_in(path),
                };
                let (others, drafted) = if let Some(asker) = listing.asker {
                    let others = self.others_in(listing.own_space.as_ref(), path);
                    (
                        others.iter().filter(|s| s.key != asker).count(),
                        self.drafts_at(path).map_or(0, |drafts| drafts.len()),
                    )
                } else {
                    (0, 0)
                };
                let saves =
                    (listing.saving.as_ref()).is_some_and(|space| self.space_holds(space, path));
                listing.rows.push(ListedRow {
                    looked: *looked,
                    held,
                    sessions,
                    others,
                    in_none: listing.own_space.is_none(),
                    drafted,
                    saves,
                });
            }
            Report::Merged { path, merged, .. } => {
                if let Some(row) = listing
                    .rows
                    .iter_mut()
                    .find(|r| r.looked.listed.path == path)
                {
                    row.looked.merged = Some(merged);
                    row.looked.gh_pending = None;
                }
            }
            Report::Forecast { path, forecast, .. } => {
                if let Some(row) = (listing.rows.iter_mut()).find(|r| r.looked.listed.path == path)
                {
                    row.looked.forecast = Some(forecast);
                }
            }
            Report::ListEnded { .. } => {
                let reply = self.listing_reply(&listing, false);
                return listing.pending.answer(Ok(reply));
            }
            _ => {}
        }
        self.hosting.tools.jobs.insert(token, Job::Listing(listing));
    }

    /// Replies to listings past [`JOB_WITHIN`] with the rows they have, and to removals past it
    /// that they go on. A removal still ends as its job says, and the echo area tells the
    /// person.
    pub(super) fn end_slow_jobs(&mut self) {
        let slow: Vec<u64> = self
            .hosting
            .tools
            .jobs
            .iter()
            .filter(|(_, job)| match job {
                Job::Listing(listing) => listing.started.elapsed() >= JOB_WITHIN,
                Job::Removing(removing) => {
                    removing.pending.is_some() && removing.started.elapsed() >= JOB_WITHIN
                }
                Job::Report(asked) => asked.slow(),
                Job::Prepared(_) | Job::Creating(_) => false,
            })
            .map(|(&token, _)| token)
            .collect();
        for token in slow {
            match self.hosting.tools.jobs.get_mut(&token) {
                Some(Job::Removing(removing)) => {
                    if let Some(pending) = removing.pending.take() {
                        pending.answer(Err(
                            "the removal still runs: worktree_list shows whether it went; do not remove the worktree another way".into(),
                        ));
                    }
                }
                Some(Job::Listing(_)) => {
                    if let Some(Job::Listing(listing)) = self.hosting.tools.jobs.remove(&token) {
                        self.stop_agent_listing(token);
                        let reply = self.listing_reply(&listing, true);
                        listing.pending.answer(Ok(reply));
                    }
                }
                Some(Job::Report(_)) => self.end_slow_report(token),
                _ => {}
            }
        }
    }

    /// The reply for `listing`'s rows; `cut` when it ran out of time.
    fn listing_reply(&self, listing: &Listing, cut: bool) -> Value {
        let rows: Vec<Value> = listing
            .rows
            .iter()
            .map(|row| worktree_row_json(row, cut, listing.scope.is_some()))
            .collect();
        json!({
            "worktrees": rows,
            "complete": !cut && listing.expected == Some(listing.rows.len()),
        })
    }

    /// Stops the agent listing `token`, if it runs, between its rows.
    pub(super) fn stop_agent_listing(&mut self, token: u64) {
        if let Some((running, stop)) = &self.hosting.tools.listing
            && *running == token
        {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

/// Whether a caller that is the current orchestrator `orchestrator` of a space, by its key and
/// its space, is listed the request of the session of `key`, native if `native`, which
/// `in_space` says is in a space or not: only of a native session of its own space, never its
/// own (ADR 0186).
fn lists_request(
    orchestrator: Option<(SessionKey, &SpaceId)>,
    key: SessionKey,
    native: bool,
    in_space: impl FnOnce(&SpaceId) -> bool,
) -> bool {
    orchestrator.is_some_and(|(own, space)| native && own != key && in_space(space))
}

/// Of the sessions at a merged worktree, each with the space it is in, those an agent's
/// listing from `own_space` makes idle: only its own space's, and none for an agent in no space
/// (the author's choice, ADR 0121, "Merged work is not ready for review, as amended").
fn reached<'a>(
    own_space: Option<&SpaceId>,
    at: impl IntoIterator<Item = (SessionKey, Option<&'a SpaceId>)>,
) -> Vec<SessionKey> {
    let Some(own) = own_space else {
        return Vec::new();
    };
    at.into_iter()
        .filter(|(_, space)| *space == Some(own))
        .map(|(key, _)| key)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{lists_request, reached};
    use crate::sessions::spaces::SpaceId;

    #[test]
    fn only_the_orchestrator_of_a_native_workers_space_is_listed_its_request() {
        let ours = SpaceId::from_random([1; 16]);
        let theirs = SpaceId::from_random([2; 16]);
        let in_ours = |space: &SpaceId| *space == ours;
        // The orchestrator of the worker's space, of a native worker.
        assert!(lists_request(Some((1, &ours)), 2, true, in_ours));
        // A worker, or any caller that is no current orchestrator, is not.
        assert!(!lists_request(None, 2, true, in_ours));
        // Another space's orchestrator is not.
        assert!(!lists_request(Some((3, &theirs)), 2, true, in_ours));
        // Nor of a terminal session, nor of its own requests.
        assert!(!lists_request(Some((1, &ours)), 2, false, in_ours));
        assert!(!lists_request(Some((1, &ours)), 1, true, in_ours));
    }

    #[test]
    fn an_agents_listing_reaches_only_its_own_spaces_sessions() {
        let ours = SpaceId::from_random([1; 16]);
        let theirs = SpaceId::from_random([2; 16]);
        let at = || [(1, Some(&ours)), (2, Some(&theirs)), (3, None)];
        assert_eq!(reached(Some(&ours), at()), [1]);
        assert_eq!(reached(Some(&theirs), at()), [2]);
        assert!(
            reached(None, at()).is_empty(),
            "an agent in no space reaches none"
        );
    }
}
